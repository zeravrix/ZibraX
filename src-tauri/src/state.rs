use parking_lot::RwLock;
use reqwest::cookie::Jar;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use zibra_core::{
    set_default_user_agent, set_domain_cookie, set_domain_user_agent, AppSettings,
    AppSettingsStore, DesktopDownloader, LibraryStore, DEFAULT_USER_AGENT,
};
use zibra_reader::{CoverImageCache, ReaderPagePipeline};
use zibra_sources::LiveSourceRegistry;

#[derive(Default)]
pub struct ClearableCookieJar {
    inner: RwLock<Jar>,
}

impl ClearableCookieJar {
    pub fn add_cookie_str(&self, cookie: &str, url: &url::Url) {
        self.inner.read().add_cookie_str(cookie, url);
    }

    pub fn replace_with(&self, fresh: Jar) {
        *self.inner.write() = fresh;
    }
}

impl reqwest::cookie::CookieStore for ClearableCookieJar {
    fn set_cookies(
        &self,
        cookie_headers: &mut dyn Iterator<Item = &reqwest::header::HeaderValue>,
        url: &url::Url,
    ) {
        self.inner.read().set_cookies(cookie_headers, url);
    }

    fn cookies(&self, url: &url::Url) -> Option<reqwest::header::HeaderValue> {
        self.inner.read().cookies(url)
    }
}

#[derive(Clone, Debug)]
pub struct ActiveCfTarget {
    pub source_id: String,
    pub base_url: String,
    pub initial_clearance: Option<String>,
    pub generation: u64,
}

#[derive(Clone)]
pub struct AppState {
    pub app_dir: PathBuf,
    pub settings_store: Arc<AppSettingsStore>,
    pub library: Arc<LibraryStore>,
    pub registry: Arc<RwLock<Arc<LiveSourceRegistry>>>,
    pub downloader: Arc<DesktopDownloader>,
    pub reader_pipeline: Arc<ReaderPagePipeline>,
    pub cover_cache: Arc<CoverImageCache>,
    pub http_client: reqwest::Client,
    pub cookie_jar: Arc<ClearableCookieJar>,
    pub active_cf_target: Arc<RwLock<Option<ActiveCfTarget>>>,
    pub solver_generation: Arc<AtomicU64>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let app_dir = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".zibra");
        let _ = std::fs::create_dir_all(&app_dir);

        let settings_store = Arc::new(AppSettingsStore::new(&app_dir));
        let settings = settings_store.load();

        let library =
            Arc::new(LibraryStore::new(&app_dir).expect("Failed to initialize SQLite library"));
        let cookie_jar = Arc::new(ClearableCookieJar::default());

        let ua = if settings.custom_user_agent.trim().is_empty() {
            DEFAULT_USER_AGENT
        } else {
            settings.custom_user_agent.trim()
        };
        set_default_user_agent(ua);

        let http_client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .connect_timeout(std::time::Duration::from_secs(8))
            .tcp_nodelay(true)
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .pool_max_idle_per_host(10)
            .cookie_provider(cookie_jar.clone())
            .user_agent(ua)
            .build()
            .unwrap_or_default();

        let reg = Arc::new(LiveSourceRegistry::new_with_client_settings_and_library(
            http_client.clone(),
            &settings,
            Some(library.clone()),
        ));
        let downloader = Arc::new(DesktopDownloader::new_with_client(
            &app_dir,
            settings.max_concurrent_downloads,
            http_client.clone(),
        ));
        let reader_pipeline = Arc::new(
            ReaderPagePipeline::new_with_client(
                &app_dir,
                settings.ram_cache_budget_mb,
                http_client.clone(),
            )
            .with_stores(library.clone(), settings_store.clone()),
        );
        let cover_cache = Arc::new(
            CoverImageCache::new_with_client(&app_dir, http_client.clone())
                .with_stores(library.clone(), settings_store.clone()),
        );

        for (source_id_or_url, cookie_str) in &settings.custom_source_cookies {
            let target_url = source_id_or_url
                .parse::<url::Url>()
                .ok()
                .or_else(|| {
                    reg.get(source_id_or_url)
                        .and_then(|s| s.base_url().parse::<url::Url>().ok())
                });

            if let Some(url) = target_url {
                crate::commands::inject_cookie_into_jar(&cookie_jar, cookie_str, &url);
                set_domain_cookie(url.as_str(), cookie_str);
            }
        }

        for (source_id_or_url, ua_str) in &settings.custom_source_user_agents {
            let target_url = source_id_or_url
                .parse::<url::Url>()
                .ok()
                .or_else(|| {
                    reg.get(source_id_or_url)
                        .and_then(|s| s.base_url().parse::<url::Url>().ok())
                });

            if let Some(url) = target_url {
                set_domain_user_agent(url.as_str(), ua_str);
            }
        }

        Self {
            app_dir,
            settings_store,
            library,
            registry: Arc::new(RwLock::new(reg)),
            downloader,
            reader_pipeline,
            cover_cache,
            http_client,
            cookie_jar,
            active_cf_target: Arc::new(RwLock::new(None)),
            solver_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn next_solver_generation(&self) -> u64 {
        self.solver_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn reload_cookie_jar(&self, settings: &AppSettings) {
        let fresh = Jar::default();
        let reg = self.registry();
        for (source_id_or_url, cookie_str) in &settings.custom_source_cookies {
            let target_url = source_id_or_url
                .parse::<url::Url>()
                .ok()
                .or_else(|| {
                    reg.get(source_id_or_url)
                        .and_then(|s| s.base_url().parse::<url::Url>().ok())
                });
            if let Some(url) = target_url {
                crate::commands::inject_cookie_into_jar_raw(&fresh, cookie_str, &url);
            }
        }
        self.cookie_jar.replace_with(fresh);
    }

    pub fn registry(&self) -> Arc<LiveSourceRegistry> {
        self.registry.read().clone()
    }

    pub fn reload_registry(&self, settings: &AppSettings) {
        set_default_user_agent(&settings.custom_user_agent);
        let updated = Arc::new(LiveSourceRegistry::new_with_client_settings_and_library(
            self.http_client.clone(),
            settings,
            Some(self.library.clone()),
        ));
        *self.registry.write() = updated;
    }

    pub fn self_hosted_match(&self, target_url: &str) -> Option<(String, String)> {
        let parsed = url::Url::parse(target_url).ok()?;
        let settings = self.settings_store.load();
        for (kind, base, key) in [
            (
                "KOMGA",
                settings.komga_server_url.as_str(),
                settings.komga_api_key.as_str(),
            ),
            (
                "KAVITA",
                settings.kavita_server_url.as_str(),
                settings.kavita_api_key.as_str(),
            ),
        ] {
            if let Ok(sb) = url::Url::parse(base.trim()) {
                if sb.scheme() == parsed.scheme()
                    && sb.host_str() == parsed.host_str()
                    && sb.port_or_known_default() == parsed.port_or_known_default()
                {
                    return Some((kind.to_string(), key.trim().to_string()));
                }
            }
        }
        None
    }
}
