use moka::sync::Cache;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use zibra_core::{
    apply_host_session_headers, build_image_referers, fetch_image_with_referers,
    is_html_or_challenge, is_transport_failure, AppSettingsStore, CacheKind, CacheLevel,
    ChapterArchive, LibraryStore, MangaPage, CACHE_REVALIDATE_AFTER_MS, DEFAULT_USER_AGENT,
    MAX_SAFE_IMAGE_BYTES,
};

pub use zibra_core::MAX_SAFE_IMAGE_BYTES as MAX_MEDIA_BYTES;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn resolve_level_and_budget(
    library: Option<&LibraryStore>,
    settings: Option<&AppSettingsStore>,
    manga_id: Option<&str>,
    source_id: Option<&str>,
) -> (CacheLevel, u64) {
    let loaded = settings.map(|s| s.load());
    let pinned: HashSet<String> = loaded
        .as_ref()
        .map(|s| s.pinned_source_ids.iter().cloned().collect())
        .unwrap_or_default();
    let max_bytes = loaded
        .as_ref()
        .map(|s| s.cache_budget_bytes())
        .unwrap_or(500 * 1024 * 1024);

    let level = match (library, manga_id) {
        (Some(lib), Some(mid)) if !mid.trim().is_empty() => {
            lib.resolve_manga_cache_level(mid.trim(), source_id.unwrap_or_default(), &pinned)
        }
        _ => LibraryStore::resolve_browse_cache_level(source_id, &pinned),
    };
    (level, max_bytes)
}

#[derive(Clone)]
pub struct ReaderPagePipeline {
    client: reqwest::Client,
    ram_cache: Cache<String, Arc<Vec<u8>>>,
    disk_cache_dir: PathBuf,
    allowed_local_roots: Vec<PathBuf>,
    in_flight: Arc<Mutex<HashMap<String, Vec<tokio::sync::oneshot::Sender<()>>>>>,
    library: Option<Arc<LibraryStore>>,
    settings: Option<Arc<AppSettingsStore>>,
}

impl ReaderPagePipeline {
    pub fn new(app_dir: &Path, ram_budget_mb: usize) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(12))
            .cookie_store(true)
            .user_agent(DEFAULT_USER_AGENT)
            .build()
            .unwrap_or_default();
        Self::new_with_client(app_dir, ram_budget_mb, client)
    }

    pub fn new_with_client(app_dir: &Path, ram_budget_mb: usize, client: reqwest::Client) -> Self {
        let disk_cache_dir = app_dir.join("cache").join("pages");
        let _ = fs::create_dir_all(&disk_cache_dir);

        let max_bytes = (ram_budget_mb.max(64) as u64) * 1024 * 1024;
        let ram_cache = Cache::builder()
            .max_capacity(max_bytes)
            .weigher(|_k: &String, v: &Arc<Vec<u8>>| -> u32 { (v.len() as u32).max(1) })
            .time_to_idle(Duration::from_secs(900))
            .build();

        Self {
            client,
            ram_cache,
            disk_cache_dir,
            allowed_local_roots: default_allowed_roots(app_dir),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            library: None,
            settings: None,
        }
    }

    pub fn with_stores(
        mut self,
        library: Arc<LibraryStore>,
        settings: Arc<AppSettingsStore>,
    ) -> Self {
        self.library = Some(library);
        self.settings = Some(settings);
        self
    }

    pub fn clear_caches(&self) {
        self.ram_cache.invalidate_all();
        if let Some(ref lib) = self.library {
            lib.clear_all_cache();
        } else if self.disk_cache_dir.is_dir() {
            let _ = fs::remove_dir_all(&self.disk_cache_dir);
            let _ = fs::create_dir_all(&self.disk_cache_dir);
        }
    }

    pub async fn fetch_raw_bytes(&self, page: &MangaPage) -> anyhow::Result<Vec<u8>> {
        self.fetch_raw_bytes_with_policy(page, false).await
    }

    pub async fn fetch_raw_bytes_with_policy(
        &self,
        page: &MangaPage,
        allow_private: bool,
    ) -> anyhow::Result<Vec<u8>> {
        self.fetch_raw_bytes_with_context(page, allow_private, None, None)
            .await
    }

    pub async fn fetch_raw_bytes_with_context(
        &self,
        page: &MangaPage,
        allow_private: bool,
        manga_id: Option<&str>,
        source_id: Option<&str>,
    ) -> anyhow::Result<Vec<u8>> {
        let url_trimmed = page.image_url.trim();
        if url_trimmed.is_empty() {
            anyhow::bail!("Empty page image URL");
        }
        if let Some(bytes) = try_read_local_or_cbz(url_trimmed, &self.allowed_local_roots).await? {
            return Ok(bytes);
        }

        validate_remote_media_url(url_trimmed, allow_private)?;

        if let Some(cached) = self.ram_cache.get(url_trimmed) {
            if let Some(ref lib) = self.library {
                lib.touch_cache_entry(CacheKind::Page, url_trimmed, now_ms());
            }
            return Ok((*cached).clone());
        }

        let key_hash = hex::encode(Sha256::digest(url_trimmed.as_bytes()));
        let disk_file = self.disk_cache_dir.join(format!("{}.bin", key_hash));
        let disk_path = if let Some(ref lib) = self.library {
            lib.get_cached_file_entry(CacheKind::Page, url_trimmed, now_ms())
                .map(|(p, _)| p)
        } else {
            Some(disk_file.clone())
        };
        if let Some(path) = disk_path {
            if let Some(bytes) = try_read_disk_cache(&path, 64) {
                let arc = Arc::new(bytes.clone());
                self.ram_cache.insert(url_trimmed.to_string(), arc);
                return Ok(bytes);
            }
        }

        let _wait = acquire_single_flight(&self.in_flight, url_trimmed).await;
        if let Some(cached) = self.ram_cache.get(url_trimmed) {
            if let Some(ref lib) = self.library {
                lib.touch_cache_entry(CacheKind::Page, url_trimmed, now_ms());
            }
            return Ok((*cached).clone());
        }

        let referers = build_image_referers(url_trimmed, page.referer.as_deref());
        let bytes = fetch_image_with_referers(
            &self.client,
            url_trimmed,
            &referers,
            &page.headers,
            64,
        )
        .await?;

        self.ram_cache
            .insert(url_trimmed.to_string(), Arc::new(bytes.clone()));
        let written = write_cache_file_synced(
            self.disk_cache_dir.join(format!("{}.bin.part", key_hash)),
            disk_file,
            bytes.clone(),
        )
        .await;
        if written {
            if let Some(ref lib) = self.library {
                let (level, max_bytes) = resolve_level_and_budget(
                    Some(lib),
                    self.settings.as_deref(),
                    manga_id,
                    source_id,
                );
                let rel = format!("pages/{}.bin", key_hash);
                lib.put_cached_file_entry(
                    CacheKind::Page,
                    url_trimmed,
                    &rel,
                    bytes.len() as u64,
                    manga_id,
                    source_id,
                    level,
                    now_ms(),
                );
                lib.enforce_cache_budget(max_bytes);
            }
        }
        Ok(bytes)
    }
}

#[derive(Clone)]
pub struct CoverImageCache {
    client: reqwest::Client,
    ram_cache: Cache<String, (Arc<Vec<u8>>, i64)>,
    disk_cache_dir: PathBuf,
    icon_cache_dir: PathBuf,
    allowed_local_roots: Vec<PathBuf>,
    failed_urls: Arc<Mutex<HashMap<String, Instant>>>,
    failed_icons: Arc<Mutex<HashMap<String, Instant>>>,
    failed_hosts: Arc<Mutex<HashMap<String, Instant>>>,
    fetch_semaphore: Arc<Semaphore>,
    icon_semaphore: Arc<Semaphore>,
    library: Option<Arc<LibraryStore>>,
    settings: Option<Arc<AppSettingsStore>>,
    revalidating: Arc<Mutex<HashSet<String>>>,
}

impl CoverImageCache {
    pub fn new(app_dir: &Path) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .cookie_store(true)
            .user_agent(DEFAULT_USER_AGENT)
            .build()
            .unwrap_or_default();
        Self::new_with_client(app_dir, client)
    }

    pub fn new_with_client(app_dir: &Path, client: reqwest::Client) -> Self {
        let disk_cache_dir = app_dir.join("cache").join("covers");
        let icon_cache_dir = app_dir.join("cache").join("icons");
        let _ = fs::create_dir_all(&disk_cache_dir);
        let _ = fs::create_dir_all(&icon_cache_dir);

        let ram_cache = Cache::builder()
            .max_capacity(48 * 1024 * 1024)
            .weigher(|_k: &String, v: &(Arc<Vec<u8>>, i64)| -> u32 { (v.0.len() as u32).max(1) })
            .time_to_idle(Duration::from_secs(1800))
            .build();

        Self {
            client,
            ram_cache,
            disk_cache_dir,
            icon_cache_dir,
            allowed_local_roots: default_allowed_roots(app_dir),
            failed_urls: Arc::new(Mutex::new(HashMap::new())),
            failed_icons: Arc::new(Mutex::new(HashMap::new())),
            failed_hosts: Arc::new(Mutex::new(HashMap::new())),
            fetch_semaphore: Arc::new(Semaphore::new(8)),
            icon_semaphore: Arc::new(Semaphore::new(3)),
            library: None,
            settings: None,
            revalidating: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn with_stores(
        mut self,
        library: Arc<LibraryStore>,
        settings: Arc<AppSettingsStore>,
    ) -> Self {
        self.library = Some(library);
        self.settings = Some(settings);
        self
    }

    pub fn clear_caches(&self) {
        self.ram_cache.invalidate_all();
        self.failed_urls.lock().clear();
        self.failed_icons.lock().clear();
        self.failed_hosts.lock().clear();
        self.revalidating.lock().clear();
        if let Some(ref lib) = self.library {
            lib.clear_all_cache();
        } else {
            if self.disk_cache_dir.is_dir() {
                let _ = fs::remove_dir_all(&self.disk_cache_dir);
                let _ = fs::create_dir_all(&self.disk_cache_dir);
            }
            if self.icon_cache_dir.is_dir() {
                let _ = fs::remove_dir_all(&self.icon_cache_dir);
                let _ = fs::create_dir_all(&self.icon_cache_dir);
            }
        }
    }

    fn is_host_recently_down(&self, host: &str) -> bool {
        if let Some(ts) = self.failed_hosts.lock().get(host) {
            if ts.elapsed() < Duration::from_secs(15) {
                return true;
            }
        }
        false
    }

    fn record_host_down(&self, host: &str) {
        if !host.is_empty() {
            self.failed_hosts.lock().insert(host.to_string(), Instant::now());
        }
    }

    async fn persist_cover_or_icon(
        &self,
        kind: CacheKind,
        url: &str,
        ram_key: &str,
        disk_dir: &Path,
        ext: &str,
        bytes: Vec<u8>,
        manga_id: Option<&str>,
        source_id: Option<&str>,
        bytes_changed: bool,
    ) {
        let now = now_ms();
        let size = bytes.len() as u64;
        self.ram_cache
            .insert(ram_key.to_string(), (Arc::new(bytes.clone()), now));

        let key_hash = hex::encode(Sha256::digest(url.as_bytes()));
        let folder = match kind {
            CacheKind::Icon => "icons",
            _ => "covers",
        };
        let disk_file = disk_dir.join(format!("{}.{}", key_hash, ext));
        let ok = if !bytes_changed && disk_file.is_file() {
            true
        } else {
            let tmp_file = disk_dir.join(format!("{}.{}.part", key_hash, ext));
            write_cache_file_synced(tmp_file, disk_file, bytes).await
        };
        if ok {
            if let Some(ref lib) = self.library {
                let (level, max_bytes) = resolve_level_and_budget(
                    Some(lib),
                    self.settings.as_deref(),
                    manga_id,
                    source_id,
                );
                let rel = format!("{}/{}.{}", folder, key_hash, ext);
                lib.put_cached_file_entry(
                    kind,
                    url,
                    &rel,
                    size,
                    manga_id,
                    source_id,
                    level,
                    now,
                );
                lib.enforce_cache_budget(max_bytes);
            }
        }
    }

    fn maybe_revalidate_cover(
        &self,
        url: &str,
        referer: Option<&str>,
        fetched_at: i64,
        existing: Arc<Vec<u8>>,
        manga_id: Option<&str>,
        source_id: Option<&str>,
    ) {
        if self.library.is_none() || now_ms().saturating_sub(fetched_at) < CACHE_REVALIDATE_AFTER_MS {
            return;
        }
        let key = format!("cover:{}", url);
        if !self.revalidating.lock().insert(key.clone()) {
            return;
        }
        let this = self.clone();
        let url_owned = url.to_string();
        let ref_owned = referer.map(str::to_string);
        let mid_owned = manga_id.map(str::to_string);
        let sid_owned = source_id.map(str::to_string);
        tokio::spawn(async move {
            if let Ok(new_bytes) = this
                .fetch_remote_cover(&url_owned, ref_owned.as_deref())
                .await
            {
                let changed = new_bytes.as_slice() != existing.as_slice();
                let to_save = if changed { new_bytes } else { (*existing).clone() };
                this.persist_cover_or_icon(
                    CacheKind::Cover,
                    &url_owned,
                    &url_owned,
                    &this.disk_cache_dir,
                    "cov",
                    to_save,
                    mid_owned.as_deref(),
                    sid_owned.as_deref(),
                    changed,
                )
                .await;
            }
            this.revalidating.lock().remove(&key);
        });
    }

    async fn fetch_remote_cover(&self, url: &str, referer: Option<&str>) -> anyhow::Result<Vec<u8>> {
        let host = reqwest::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_ascii_lowercase()))
            .unwrap_or_default();
        if let Some(ts) = self.failed_urls.lock().get(url) {
            if ts.elapsed() < Duration::from_secs(25) {
                anyhow::bail!("Recently failed cover image for {}", url);
            }
        }
        if self.is_host_recently_down(&host) {
            anyhow::bail!("Host {} recently unreachable for cover {}", host, url);
        }

        let _permit = self.fetch_semaphore.acquire().await?;
        let referers = build_image_referers(url, referer);
        let headers = HashMap::new();
        match fetch_image_with_referers(&self.client, url, &referers, &headers, 32).await {
            Ok(bytes) => {
                self.failed_urls.lock().remove(url);
                self.failed_hosts.lock().remove(&host);
                Ok(bytes)
            }
            Err(e) => {
                self.failed_urls.lock().insert(url.to_string(), Instant::now());
                if is_transport_failure(&e) {
                    self.record_host_down(&host);
                }
                Err(e)
            }
        }
    }

    pub async fn fetch_cover_bytes_with_policy(
        &self,
        url: &str,
        referer: Option<&str>,
        allow_private: bool,
    ) -> anyhow::Result<Vec<u8>> {
        self.fetch_cover_bytes_with_context(url, referer, allow_private, None, None)
            .await
    }

    pub async fn fetch_cover_bytes_with_context(
        &self,
        url: &str,
        referer: Option<&str>,
        allow_private: bool,
        manga_id: Option<&str>,
        source_id: Option<&str>,
    ) -> anyhow::Result<Vec<u8>> {
        let url = url.trim();
        if url.is_empty() {
            anyhow::bail!("Empty cover URL");
        }
        if let Some(bytes) = try_read_local_or_cbz(url, &self.allowed_local_roots).await? {
            return Ok(bytes);
        }

        validate_remote_media_url(url, allow_private)?;
        let now = now_ms();

        if let Some((cached, fetched_at)) = self.ram_cache.get(url) {
            if let Some(ref lib) = self.library {
                lib.touch_cache_entry(CacheKind::Cover, url, now);
            }
            self.maybe_revalidate_cover(
                url,
                referer,
                fetched_at,
                cached.clone(),
                manga_id,
                source_id,
            );
            return Ok((*cached).clone());
        }

        let key_hash = hex::encode(Sha256::digest(url.as_bytes()));
        let fallback_file = self.disk_cache_dir.join(format!("{}.cov", key_hash));
        let disk_hit = if let Some(ref lib) = self.library {
            lib.get_cached_file_entry(CacheKind::Cover, url, now)
        } else {
            Some((fallback_file, now))
        };
        if let Some((path, fetched_at)) = disk_hit {
            if let Some(bytes) = try_read_disk_cache(&path, 32) {
                let arc = Arc::new(bytes.clone());
                self.ram_cache.insert(url.to_string(), (arc.clone(), fetched_at));
                self.maybe_revalidate_cover(url, referer, fetched_at, arc, manga_id, source_id);
                return Ok(bytes);
            }
        }

        let bytes = self.fetch_remote_cover(url, referer).await?;
        self.persist_cover_or_icon(
            CacheKind::Cover,
            url,
            url,
            &self.disk_cache_dir,
            "cov",
            bytes.clone(),
            manga_id,
            source_id,
            true,
        )
        .await;
        Ok(bytes)
    }

    pub async fn fetch_icon_bytes_with_policy(
        &self,
        url: &str,
        site_url: Option<&str>,
        allow_private: bool,
    ) -> anyhow::Result<Vec<u8>> {
        self.fetch_icon_bytes_with_context(url, site_url, allow_private, None)
            .await
    }

    pub async fn fetch_icon_bytes_with_context(
        &self,
        url: &str,
        site_url: Option<&str>,
        allow_private: bool,
        source_id: Option<&str>,
    ) -> anyhow::Result<Vec<u8>> {
        let url = url.trim();
        if url.is_empty() {
            anyhow::bail!("Empty icon URL");
        }
        let parsed = validate_remote_media_url(url, allow_private)?;
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let ram_key = format!("icon:{}", url);
        let now = now_ms();

        if let Some((cached, fetched_at)) = self.ram_cache.get(&ram_key) {
            if let Some(ref lib) = self.library {
                lib.touch_cache_entry(CacheKind::Icon, url, now);
            }
            let _ = fetched_at;
            return Ok((*cached).clone());
        }

        let key_hash = hex::encode(Sha256::digest(url.as_bytes()));
        let fallback_file = self.icon_cache_dir.join(format!("{}.ico", key_hash));
        let disk_hit = if let Some(ref lib) = self.library {
            lib.get_cached_file_entry(CacheKind::Icon, url, now)
        } else {
            Some((fallback_file, now))
        };
        if let Some((path, fetched_at)) = disk_hit {
            if let Some(bytes) = try_read_disk_cache(&path, 16) {
                self.ram_cache
                    .insert(ram_key, (Arc::new(bytes.clone()), fetched_at));
                return Ok(bytes);
            }
        }

        if let Some(ts) = self.failed_icons.lock().get(url) {
            if ts.elapsed() < Duration::from_secs(120) {
                anyhow::bail!("Recently failed icon for {}", url);
            }
        }
        if self.is_host_recently_down(&host) {
            anyhow::bail!("Host {} recently unreachable for icon", host);
        }

        let _permit = self.icon_semaphore.acquire().await?;
        let headers = HashMap::new();
        let mut refs = Vec::new();
        if let Some(s) = site_url.map(str::trim).filter(|s| !s.is_empty()) {
            refs.push(Some(s.to_string()));
        }
        refs.push(None);

        let direct_res = fetch_image_with_referers(&self.client, url, &refs, &headers, 16).await;
        let bytes = match direct_res {
            Ok(b) => b,
            Err(first_err) => {
                if is_transport_failure(&first_err) {
                    self.record_host_down(&host);
                    self.failed_icons.lock().insert(url.to_string(), Instant::now());
                    return Err(first_err);
                }
                let discovered = match site_url.map(str::trim).filter(|s| !s.is_empty()) {
                    Some(base) if validate_remote_media_url(base, allow_private).is_ok() => {
                        self.discover_site_icon_url(base).await
                    }
                    _ => None,
                };
                if let Some(icon_href) = discovered.filter(|h| h != url) {
                    if validate_remote_media_url(&icon_href, allow_private).is_ok() {
                        match fetch_image_with_referers(&self.client, &icon_href, &refs, &headers, 16).await {
                            Ok(b) => b,
                            Err(e) => {
                                self.failed_icons.lock().insert(url.to_string(), Instant::now());
                                return Err(e);
                            }
                        }
                    } else {
                        self.failed_icons.lock().insert(url.to_string(), Instant::now());
                        return Err(first_err);
                    }
                } else {
                    self.failed_icons.lock().insert(url.to_string(), Instant::now());
                    return Err(first_err);
                }
            }
        };

        self.failed_icons.lock().remove(url);
        self.failed_hosts.lock().remove(&host);
        self.persist_cover_or_icon(
            CacheKind::Icon,
            url,
            &ram_key,
            &self.icon_cache_dir,
            "ico",
            bytes.clone(),
            None,
            source_id,
            true,
        )
        .await;
        Ok(bytes)
    }

    async fn discover_site_icon_url(&self, base_url: &str) -> Option<String> {
        let req = apply_host_session_headers(self.client.get(base_url), base_url, true, true, true);
        let resp = tokio::time::timeout(Duration::from_secs(5), req.send())
            .await
            .ok()?
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let html = tokio::time::timeout(Duration::from_secs(4), resp.text())
            .await
            .ok()?
            .ok()?;
        extract_html_icon_url(&html, base_url)
    }
}

pub fn extract_html_icon_url(html: &str, base_url: &str) -> Option<String> {
    let base = reqwest::Url::parse(base_url).ok()?;
    let head = &html[..html.len().min(32 * 1024)];
    let lower = head.to_ascii_lowercase();
    let mut best: Option<(u8, String)> = None;
    let mut pos = 0;

    while let Some(rel_start) = lower[pos..].find("<link") {
        let tag_start = pos + rel_start;
        let Some(tag_end_rel) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &head[tag_start..=tag_start + tag_end_rel];
        let tag_lower = &lower[tag_start..=tag_start + tag_end_rel];
        pos = tag_start + tag_end_rel + 1;

        let rel_val = extract_html_attr(tag, tag_lower, "rel").unwrap_or_default().to_ascii_lowercase();
        let rank = if rel_val.split_whitespace().any(|t| t == "icon") {
            2
        } else if rel_val.contains("apple-touch-icon") || rel_val.contains("shortcut") {
            1
        } else {
            0
        };
        if rank == 0 {
            continue;
        }
        let Some(href) = extract_html_attr(tag, tag_lower, "href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() || href.starts_with("data:") {
            continue;
        }
        if let Ok(resolved) = base.join(href) {
            if matches!(resolved.scheme(), "http" | "https")
                && best.as_ref().is_none_or(|(r, _)| rank > *r)
            {
                best = Some((rank, resolved.to_string()));
            }
        }
    }
    best.map(|(_, u)| u)
}

fn extract_html_attr<'a>(tag: &'a str, tag_lower: &str, attr: &str) -> Option<&'a str> {
    let bytes = tag_lower.as_bytes();
    let mut idx = 0;
    while let Some(found) = tag_lower[idx..].find(attr) {
        let start = idx + found;
        let before_ok = start == 0 || bytes[start - 1].is_ascii_whitespace();
        let after_idx = start + attr.len();
        idx = after_idx;
        if !before_ok {
            continue;
        }
        let rest = tag_lower[after_idx..].trim_start();
        if !rest.starts_with('=') {
            continue;
        }
        let eq_offset = tag_lower.len() - rest.len() + 1;
        let after_eq = &tag[eq_offset..];
        let trimmed = after_eq.trim_start();
        if let Some(q) = trimmed.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let inner = &trimmed[1..];
            if let Some(end) = inner.find(q) {
                return Some(&inner[..end]);
            }
        } else {
            let end = trimmed
                .find(|c: char| c.is_ascii_whitespace() || c == '>')
                .unwrap_or(trimmed.len());
            return Some(&trimmed[..end]);
        }
    }
    None
}

struct FlightNotify {
    key: String,
    map: Arc<Mutex<HashMap<String, Vec<tokio::sync::oneshot::Sender<()>>>>>,
}

impl Drop for FlightNotify {
    fn drop(&mut self) {
        if let Some(waiters) = self.map.lock().remove(&self.key) {
            for tx in waiters {
                let _ = tx.send(());
            }
        }
    }
}

async fn acquire_single_flight(
    map: &Arc<Mutex<HashMap<String, Vec<tokio::sync::oneshot::Sender<()>>>>>,
    key: &str,
) -> FlightNotify {
    loop {
        let rx_opt = {
            let mut lock = map.lock();
            if let Some(waiters) = lock.get_mut(key) {
                let (tx, rx) = tokio::sync::oneshot::channel();
                waiters.push(tx);
                Some(rx)
            } else {
                lock.insert(key.to_string(), Vec::new());
                None
            }
        };
        if let Some(rx) = rx_opt {
            let _ = rx.await;
            continue;
        }
        return FlightNotify {
            key: key.to_string(),
            map: map.clone(),
        };
    }
}

async fn try_read_local_or_cbz(
    url_trimmed: &str,
    allowed_roots: &[PathBuf],
) -> anyhow::Result<Option<Vec<u8>>> {
    if let Some(rest) = url_trimmed.strip_prefix("cbz://") {
        let Some((arch_str, entry_name)) = rest.split_once('!') else {
            anyhow::bail!("Invalid cbz URI");
        };
        let canonical_archive = validate_local_media_path(Path::new(arch_str), allowed_roots)?;
        let entry = entry_name.to_string();
        let bytes =
            tokio::task::spawn_blocking(move || ChapterArchive::read_entry(&canonical_archive, &entry))
                .await??;
        return Ok(Some(bytes));
    }
    if let Some(path_str) = url_trimmed.strip_prefix("file://") {
        let p = validate_local_media_path(Path::new(path_str), allowed_roots)?;
        return Ok(Some(read_bounded_local_file(&p)?));
    }
    if !url_trimmed.starts_with("http://") && !url_trimmed.starts_with("https://") {
        if url_trimmed.contains("://") {
            anyhow::bail!("Unsupported URL scheme in media URL");
        }
        let p = validate_local_media_path(Path::new(url_trimmed), allowed_roots)?;
        return Ok(Some(read_bounded_local_file(&p)?));
    }
    Ok(None)
}

fn try_read_disk_cache(disk_file: &Path, min_bytes: usize) -> Option<Vec<u8>> {
    if disk_file.is_file() {
        if let Ok(bytes) = read_bounded_local_file(disk_file) {
            if bytes.len() > min_bytes && !is_html_or_challenge(&bytes) {
                return Some(bytes);
            }
        }
    }
    None
}

fn default_allowed_roots(app_dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![
        app_dir.join("downloads"),
        app_dir.join("local-library"),
        app_dir.join("cache"),
    ];
    for var in ["HOME", "USERPROFILE"] {
        if let Ok(home) = std::env::var(var) {
            let h = PathBuf::from(home);
            roots.push(h.join(".zibra").join("downloads"));
            roots.push(h.join(".zibra").join("local-library"));
            roots.push(h.join(".zeravrix").join("downloads"));
            roots.push(h.join(".zeravrix").join("local-library"));
        }
    }
    roots
}

fn validate_local_media_path(path: &Path, allowed_roots: &[PathBuf]) -> anyhow::Result<PathBuf> {
    let canon_path =
        fs::canonicalize(path).map_err(|_| anyhow::anyhow!("Local media path does not exist"))?;
    for root in allowed_roots {
        if let Ok(canon_root) = fs::canonicalize(root) {
            if canon_path.starts_with(&canon_root) {
                return Ok(canon_path);
            }
        }
    }
    anyhow::bail!("Access denied: local media path outside allowlisted directories")
}

fn read_bounded_local_file(path: &Path) -> anyhow::Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_SAFE_IMAGE_BYTES {
        anyhow::bail!("Local media file exceeds maximum allowed size");
    }
    Ok(fs::read(path)?)
}

async fn write_cache_file_synced(tmp: PathBuf, dst: PathBuf, bytes: Vec<u8>) -> bool {
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::write(&tmp, &bytes).is_ok() {
            fs::rename(&tmp, &dst).is_ok()
        } else {
            false
        }
    })
    .await
    .unwrap_or(false)
}

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_disallowed_ip(IpAddr::V4(mapped));
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_ipv6_ula_or_link_local(v6)
        }
    }
}

fn is_ipv6_ula_or_link_local(v6: Ipv6Addr) -> bool {
    let seg0 = v6.segments()[0];
    (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
}

pub fn validate_remote_media_url(raw_url: &str, allow_private: bool) -> anyhow::Result<reqwest::Url> {
    let parsed = reqwest::Url::parse(raw_url.trim())
        .map_err(|_| anyhow::anyhow!("Invalid media URL"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        anyhow::bail!("Unsupported media URL scheme: {}", parsed.scheme());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        anyhow::bail!("Embedded credentials are not allowed in media URLs");
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("Missing host in media URL"))?
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if !allow_private {
        if host == "localhost"
            || host.ends_with(".localhost")
            || host.ends_with(".local")
            || host.ends_with(".internal")
        {
            anyhow::bail!("Private/local host blocked: {}", host);
        }
        let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = host_unbracketed.parse::<IpAddr>() {
            if is_disallowed_ip(ip) {
                anyhow::bail!("Private/loopback IP blocked: {}", ip);
            }
        }
    }
    Ok(parsed)
}
