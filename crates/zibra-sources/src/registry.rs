use crate::engines::{
    asura::AsuraSource,
    azora::AzoraSource,
    dilar::DilarSource,
    flame::FlameComicsSource,
    hijala::HijalaSource,
    local::LocalFolderSource,
    madara::MadaraEngine,
    mangadex::MangaDexSource,
    mangaswat::MangaSwatSource,
    servers::SelfHostedServerSource,
    teamx::TeamXSource,
};
use crate::{MangaPageResult, Source};
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zibra_core::{CatalogSortMode, SourceTag};

pub struct LiveSourceRegistry {
    sources: Vec<Arc<dyn Source>>,
    source_map: HashMap<String, Arc<dyn Source>>,
    latency_ms: Arc<RwLock<HashMap<String, u64>>>,
}

impl Default for LiveSourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveSourceRegistry {
    pub fn new() -> Self {
        let b = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(6))
            .tcp_nodelay(true)
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(10)
            .cookie_store(true)
            .user_agent(zibra_core::DEFAULT_USER_AGENT);
        let client = b.build().unwrap_or_default();
        Self::new_with_client(client)
    }

    pub fn new_with_client(client: reqwest::Client) -> Self {
        Self::new_with_client_and_settings(client, &zibra_core::AppSettings::default())
    }

    pub fn new_with_client_and_settings(
        client: reqwest::Client,
        settings: &zibra_core::AppSettings,
    ) -> Self {
        Self::new_with_client_settings_and_library(client, settings, None)
    }

    pub fn new_with_client_settings_and_library(
        client: reqwest::Client,
        settings: &zibra_core::AppSettings,
        library: Option<Arc<zibra_core::LibraryStore>>,
    ) -> Self {
        let domain_or = |id: &str, default_url: &str| -> String {
            settings
                .custom_source_domains
                .get(id)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| {
                    if s.starts_with("http://") || s.starts_with("https://") {
                        s.to_string()
                    } else {
                        format!("https://{}", s)
                    }
                })
                .unwrap_or_else(|| default_url.to_string())
        };
        let mut sources: Vec<Arc<dyn Source>> = vec![
            Arc::new(
                MangaDexSource::new(client.clone())
                    .with_language(settings.preferred_source_language.clone()),
            ),
            Arc::new(MangaSwatSource::new(client.clone())),
            Arc::new(AzoraSource::new(client.clone())),
            Arc::new(TeamXSource::new(client.clone())),
            Arc::new(DilarSource::new(client.clone())),
            Arc::new(MadaraEngine::new(
                "MANGALEK",
                "Mangalek",
                domain_or("MANGALEK", "https://mangalik.net"),
                "ar",
                5,
                vec![SourceTag::Arabic, SourceTag::Manhwa, SourceTag::Popular, SourceTag::CloudflareProtected],
                client.clone(),
            )),
            Arc::new(MadaraEngine::new(
                "MANGASPARK",
                "MangaSpark",
                domain_or("MANGASPARK", "https://sparkmanga.net"),
                "ar",
                6,
                vec![SourceTag::Arabic, SourceTag::Manhwa, SourceTag::CloudflareProtected],
                client.clone(),
            )),
            Arc::new(HijalaSource::new(client.clone())),
            Arc::new(AsuraSource::new(
                domain_or("ASURASCANS", "https://asurascans.com"),
                client.clone(),
            )),
            Arc::new({
                let mut src = FlameComicsSource::new(
                    domain_or("FLAMESCANS", "https://flamecomics.xyz"),
                    client.clone(),
                );
                if let Some(ref lib) = library {
                    src = src.with_library(
                        lib.clone(),
                        settings.pinned_source_ids.contains("FLAMESCANS"),
                    );
                }
                src
            }),
            Arc::new(
                MadaraEngine::new(
                    "TOONILY",
                    "Toonily",
                    domain_or("TOONILY", "https://toonily.com"),
                    "en",
                    10,
                    vec![SourceTag::English, SourceTag::Manhwa, SourceTag::Webtoon, SourceTag::FastCdn, SourceTag::Nsfw],
                    client.clone(),
                )
                .with_list_path("webtoon"),
            ),
            Arc::new(MadaraEngine::new(
                "LEKMANGA",
                "LekManga",
                domain_or("LEKMANGA", "https://lekmanga.net"),
                "ar",
                12,
                vec![SourceTag::Arabic, SourceTag::Manhwa, SourceTag::Popular],
                client.clone(),
            )),
            Arc::new(MadaraEngine::new(
                "ARABTOONS",
                "ArabToons",
                domain_or("ARABTOONS", "https://arabtoons.net"),
                "ar",
                13,
                vec![SourceTag::Arabic, SourceTag::Manhwa, SourceTag::Webtoon, SourceTag::Nsfw],
                client.clone(),
            )),
            Arc::new(MadaraEngine::new(
                "MANHWACLAN",
                "ManhwaClan",
                domain_or("MANHWACLAN", "https://manhwaclan.com"),
                "en",
                14,
                vec![SourceTag::English, SourceTag::Manhwa, SourceTag::Webtoon],
                client.clone(),
            )),
            Arc::new(MadaraEngine::new(
                "KUNMANGA",
                "KunManga",
                domain_or("KUNMANGA", "https://kunmanga.com"),
                "en",
                15,
                vec![SourceTag::English, SourceTag::Manhwa, SourceTag::Manhua],
                client.clone(),
            )),
            Arc::new(LocalFolderSource::new(PathBuf::from("./downloads"))),
            Arc::new(SelfHostedServerSource::new_komga_with_config(
                &settings.komga_server_url,
                &settings.komga_api_key,
                client.clone(),
            )),
            Arc::new(SelfHostedServerSource::new_kavita_with_config(
                &settings.kavita_server_url,
                &settings.kavita_api_key,
                client.clone(),
            )),
        ];

        // Catalog sources never replace hand-written ones that share a host.
        let taken: HashSet<String> = sources.iter().map(|s| crate::catalog::host_key(s.base_url())).collect();
        match crate::catalog::parse(crate::catalog::BUNDLED) {
            Ok(mut records) => {
                if !settings.custom_source_domains.is_empty() {
                    for r in &mut records {
                        let rec_id = r
                            .id
                            .clone()
                            .unwrap_or_else(|| format!("zibra:{}", r.name.to_lowercase()));
                        if let Some(ov) = settings.custom_source_domains.get(&rec_id) {
                            if !ov.trim().is_empty() {
                                r.domain = ov.trim().to_string();
                            }
                        }
                    }
                }
                sources.extend(crate::catalog::build(&records, &client, &taken, 100).0);
            }
            Err(e) => eprintln!("zibra: bundled source catalog is invalid: {e}"),
        }

        let mut source_map = HashMap::new();
        for s in &sources {
            source_map.insert(s.id().to_string(), s.clone());
        }

        Self {
            sources,
            source_map,
            latency_ms: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn total_count(&self) -> usize {
        self.sources.len()
    }

    pub fn visible_count(&self, nsfw_enabled: bool) -> usize {
        if nsfw_enabled {
            self.sources.len()
        } else {
            self.sources.iter().filter(|s| !s.is_nsfw()).count()
        }
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Source>> {
        self.source_map.get(id).cloned()
    }

    pub fn all_sources(&self) -> &[Arc<dyn Source>] {
        &self.sources
    }

    pub fn latency_for(&self, id: &str) -> Option<u64> {
        self.latency_ms.read().get(id).copied()
    }

    pub fn record_latency(&self, id: &str, ms: u64) {
        self.latency_ms.write().insert(id.to_string(), ms);
    }

    pub fn ordered_catalog(
        &self,
        sort_mode: CatalogSortMode,
        pinned_ids: &HashSet<String>,
        required_tags: &HashSet<SourceTag>,
        lang_filter: &str,
        search_query: &str,
        nsfw_enabled: bool,
    ) -> Vec<Arc<dyn Source>> {
        let q = search_query.trim().to_lowercase();
        let mut filtered: Vec<Arc<dyn Source>> = self
            .sources
            .iter()
            .filter(|s| {
                if !nsfw_enabled && s.is_nsfw() {
                    return false;
                }
                let match_lang = lang_filter == "ALL" || s.language().eq_ignore_ascii_case(lang_filter);
                let match_query = q.is_empty()
                    || s.name().to_lowercase().contains(&q)
                    || s.id().to_lowercase().contains(&q)
                    || s.tags().iter().any(|t| t.label().to_lowercase().contains(&q));
                let match_tags = required_tags.is_empty()
                    || required_tags.iter().all(|req| {
                        if *req == SourceTag::Nsfw {
                            s.is_nsfw()
                        } else {
                            s.tags().contains(req)
                        }
                    });
                match_lang && match_query && match_tags
            })
            .cloned()
            .collect();

        let latencies = self.latency_ms.read().clone();
        if sort_mode == CatalogSortMode::Alphabetical {
            filtered.sort_by_cached_key(|s| s.name().to_lowercase());
            return filtered;
        }
        filtered.sort_by(|a, b| match sort_mode {
            CatalogSortMode::RecommendedOrder => a.priority_rank().cmp(&b.priority_rank()),
            CatalogSortMode::PinnedFirst => {
                let a_pin = pinned_ids.contains(a.id());
                let b_pin = pinned_ids.contains(b.id());
                b_pin
                    .cmp(&a_pin)
                    .then_with(|| a.priority_rank().cmp(&b.priority_rank()))
            }
            CatalogSortMode::FastestLatency => {
                let a_lat = latencies.get(a.id()).copied().unwrap_or(9999);
                let b_lat = latencies.get(b.id()).copied().unwrap_or(9999);
                a_lat
                    .cmp(&b_lat)
                    .then_with(|| a.priority_rank().cmp(&b.priority_rank()))
            }
            CatalogSortMode::Alphabetical => unreachable!(),
            CatalogSortMode::LanguageGroup => a
                .language()
                .cmp(b.language())
                .then_with(|| a.priority_rank().cmp(&b.priority_rank())),
        });

        filtered
    }

    pub async fn fetch_from_source(
        &self,
        source_id: &str,
        page: u32,
        latest: bool,
        query: Option<&str>,
        nsfw_enabled: bool,
    ) -> anyhow::Result<MangaPageResult> {
        let src = self
            .get(source_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown source {}", source_id))?;
        if !nsfw_enabled && src.is_nsfw() {
            anyhow::bail!("18+ NSFW source '{}' is hidden while Disable 18+ / NSFW is active.", src.name());
        }
        let start = Instant::now();
        let mut res = if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
            src.search(page, q).await
        } else if latest {
            src.latest(page).await
        } else {
            src.popular(page).await
        }?;
        self.record_latency(source_id, start.elapsed().as_millis() as u64);
        if !nsfw_enabled {
            res.items.retain(|m| !m.is_nsfw());
        }
        Ok(res)
    }

    pub async fn search_global(
        &self,
        query: &str,
        pinned_ids: &HashSet<String>,
        nsfw_enabled: bool,
    ) -> Vec<zibra_core::Manga> {
        let q = query.trim().to_string();
        if q.is_empty() {
            return Vec::new();
        }
        let targets: Vec<Arc<dyn Source>> = if !pinned_ids.is_empty() {
            self.sources
                .iter()
                .filter(|s| (nsfw_enabled || !s.is_nsfw()) && pinned_ids.contains(s.id()))
                .take(24)
                .cloned()
                .collect()
        } else {
            self.sources
                .iter()
                .filter(|s| (nsfw_enabled || !s.is_nsfw()) && s.priority_rank() <= 12)
                .take(16)
                .cloned()
                .collect()
        };

        let mut handles = Vec::new();
        for src in targets {
            let q_clone = q.clone();
            handles.push(tokio::spawn(async move {
                match tokio::time::timeout(Duration::from_secs(7), src.search(1, &q_clone)).await {
                    Ok(Ok(res)) => res.items,
                    _ => Vec::new(),
                }
            }));
        }

        let mut combined = Vec::new();
        let mut seen = HashSet::new();
        for h in handles {
            if let Ok(items) = h.await {
                for m in items {
                    if !nsfw_enabled && m.is_nsfw() {
                        continue;
                    }
                    if seen.insert(m.id.clone()) {
                        combined.push(m);
                    }
                }
            }
        }
        combined
    }
}
