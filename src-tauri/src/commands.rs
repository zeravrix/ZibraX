use crate::state::{ActiveCfTarget, AppState, ClearableCookieJar};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tauri::State;
use zibra_core::{
    detect_image_ext, AppSettings, BackupManager, CacheLevel, CacheStats, Chapter, DownloadStatus,
    DownloadedChapter, HistoryEntry, Manga, MangaPage, MigrationReport, ReadingProgress,
    CACHE_REVALIDATE_AFTER_MS,
};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub language: String,
    pub base_url: String,
    pub icon_url: String,
    pub priority_rank: u32,
    pub tags: Vec<String>,
    pub is_nsfw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaPageResultDto {
    pub items: Vec<Manga>,
    pub has_next_page: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadItemDto {
    pub chapter_id: String,
    pub manga_id: String,
    pub source_id: String,
    pub manga_title: String,
    pub chapter_title: String,
    pub chapter_number: Option<f32>,
    pub cover_url: Option<String>,
    pub archive_path: Option<String>,
    pub status: String,
    pub progress: f32,
    pub total_pages: usize,
    pub downloaded_pages: usize,
    pub downloaded_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupExportDto {
    pub path: String,
    pub file_name: String,
    pub base64: String,
}

#[tauri::command]
pub async fn get_history(state: State<'_, AppState>) -> Result<Vec<HistoryEntry>, String> {
    Ok(state.library.list_history_entries())
}

#[tauri::command]
pub async fn get_favorites(state: State<'_, AppState>) -> Result<Vec<Manga>, String> {
    Ok(state.library.list_favorites())
}

#[tauri::command]
pub async fn toggle_favorite(state: State<'_, AppState>, manga: Manga) -> Result<bool, String> {
    state
        .library
        .toggle_favorite_result(&manga)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn is_favorite(state: State<'_, AppState>, manga_id: String) -> Result<bool, String> {
    Ok(state.library.is_favorite(&manga_id))
}

#[tauri::command]
pub async fn remove_history(state: State<'_, AppState>, manga_id: String) -> Result<(), String> {
    state.library.remove_history(&manga_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_manga_status(
    state: State<'_, AppState>,
    manga_id: String,
    status: String,
    manga: Option<Manga>,
) -> Result<(), String> {
    state
        .library
        .set_manga_status_with_manga(manga.as_ref(), &manga_id, &status)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn migrate_manga_source(
    state: State<'_, AppState>,
    old_manga_id: String,
    new_manga: Manga,
    new_chapters: Vec<Chapter>,
) -> Result<MigrationReport, String> {
    #[cfg(feature = "sfw-only")]
    if new_manga.is_nsfw()
        || zibra_core::is_nsfw_source_text(&new_manga.source_id, &new_manga.source_id, &new_manga.id)
    {
        return Err("Source is unavailable in this build".to_string());
    }
    state
        .library
        .migrate_manga_source(&old_manga_id, &new_manga, &new_chapters)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn record_history(state: State<'_, AppState>, manga: Manga) -> Result<(), String> {
    state.library.record_history(&manga);
    Ok(())
}

#[tauri::command]
pub async fn get_reading_progress(state: State<'_, AppState>, manga_id: String) -> Result<Option<ReadingProgress>, String> {
    Ok(state.library.latest_progress(&manga_id))
}

#[tauri::command]
pub async fn save_reading_progress(state: State<'_, AppState>, progress: ReadingProgress) -> Result<(), String> {
    state.library.save_progress(&progress);
    Ok(())
}

#[tauri::command]
pub async fn mark_chapter_read(
    state: State<'_, AppState>,
    manga: Manga,
    chapter: Chapter,
    total_pages: Option<usize>,
) -> Result<(), String> {
    state.library.record_history(&manga);
    let total = total_pages.filter(|&n| n > 0);
    let idx = total.map(|n| n.saturating_sub(1)).unwrap_or(0);
    let updated_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    state.library.save_progress(&ReadingProgress {
        manga_id: manga.id,
        chapter_id: chapter.id,
        page_index: idx,
        total_pages: total,
        scroll_offset_y: 0.0,
        chapter_number: chapter.number,
        updated_at,
    });
    Ok(())
}

#[tauri::command]
pub fn is_sfw_only() -> bool {
    cfg!(feature = "sfw-only")
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    Ok(state.settings_store.load())
}

pub fn save_settings_inner(state: &AppState, settings: AppSettings) -> Result<AppSettings, String> {
    let merged = state
        .settings_store
        .update(|existing| {
            let cookies = std::mem::take(&mut existing.custom_source_cookies);
            let user_agents = std::mem::take(&mut existing.custom_source_user_agents);
            *existing = settings;
            existing.custom_source_cookies = cookies;
            existing.custom_source_user_agents = user_agents;
        })
        .map_err(|e| e.to_string())?;
    state.reload_registry(&merged);
    state.library.enforce_cache_budget(merged.cache_budget_bytes());
    Ok(merged)
}

#[tauri::command]
pub async fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<AppSettings, String> {
    save_settings_inner(&state, settings)
}

pub fn toggle_source_pin_inner(store: &zibra_core::AppSettingsStore, source_id: &str) -> Result<Vec<String>, String> {
    let settings = store
        .update(|s| {
            if !s.pinned_source_ids.remove(source_id) {
                s.pinned_source_ids.insert(source_id.to_string());
            }
        })
        .map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = settings.pinned_source_ids.into_iter().collect();
    ids.sort();
    Ok(ids)
}

#[tauri::command]
pub async fn toggle_source_pin(state: State<'_, AppState>, source_id: String) -> Result<Vec<String>, String> {
    let ids = toggle_source_pin_inner(&state.settings_store, &source_id)?;
    let updated = state.settings_store.load();
    state.reload_registry(&updated);
    Ok(ids)
}

#[tauri::command]
pub async fn get_sources(
    state: State<'_, AppState>,
    lang_filter: Option<String>,
    query: Option<String>,
    nsfw_enabled: Option<bool>,
) -> Result<Vec<SourceInfo>, String> {
    let settings = state.settings_store.load();
    let nsfw = if cfg!(feature = "sfw-only") {
        false
    } else {
        nsfw_enabled.unwrap_or(settings.nsfw_enabled)
    };
    let lang = lang_filter.unwrap_or_else(|| "ALL".to_string());
    let q = query.unwrap_or_default();

    let registry = state.registry();
    let sources = registry.ordered_catalog(&lang, &q, nsfw);

    let list = sources
        .into_iter()
        .map(|s| SourceInfo {
            id: s.id().to_string(),
            name: s.name().to_string(),
            language: s.language().to_string(),
            base_url: s.base_url().to_string(),
            icon_url: s.icon_url(),
            priority_rank: s.priority_rank(),
            tags: s.tags().iter().map(|t| t.label().to_string()).collect(),
            is_nsfw: s.is_nsfw(),
        })
        .collect();

    Ok(list)
}

#[tauri::command]
pub async fn fetch_source_page(
    state: State<'_, AppState>,
    source_id: String,
    page: u32,
    latest: bool,
    query: Option<String>,
    nsfw_enabled: Option<bool>,
) -> Result<MangaPageResultDto, String> {
    let settings = state.settings_store.load();
    let nsfw = if cfg!(feature = "sfw-only") {
        false
    } else {
        nsfw_enabled.unwrap_or(settings.nsfw_enabled)
    };

    let result = state
        .registry()
        .fetch_from_source(&source_id, page, latest, query.as_deref(), nsfw)
        .await
        .map_err(|e| e.to_string())?;

    Ok(MangaPageResultDto {
        items: result.items,
        has_next_page: result.has_next_page,
    })
}

#[tauri::command]
pub async fn search_global(
    state: State<'_, AppState>,
    query: String,
    pinned_ids: Option<Vec<String>>,
    nsfw_enabled: Option<bool>,
) -> Result<Vec<Manga>, String> {
    let settings = state.settings_store.load();
    let nsfw = if cfg!(feature = "sfw-only") {
        false
    } else {
        nsfw_enabled.unwrap_or(settings.nsfw_enabled)
    };
    let pinned: HashSet<String> = if let Some(p) = pinned_ids {
        p.into_iter().collect()
    } else {
        settings.pinned_source_ids.into_iter().collect()
    };

    let results = state.registry().search_global(&query, &pinned, nsfw).await;
    Ok(results)
}

fn finalize_manga_details(
    library: &zibra_core::LibraryStore,
    orig: &Manga,
    mut details: Manga,
) -> Manga {
    // Preserve original cover if details returns empty or a generic site logo/icon
    if let Some(ref orig_cov) = orig.cover_url {
        if !orig_cov.is_empty() {
            let is_valid_new_cover = details.cover_url.as_ref().is_some_and(|c| {
                !c.is_empty()
                    && !c.to_lowercase().contains("logo")
                    && !c.to_lowercase().contains("favicon")
                    && !c.to_lowercase().contains("header")
            });
            if !is_valid_new_cover {
                details.cover_url = Some(orig_cov.clone());
            }
        }
    }
    details.user_status = library
        .get_user_status(&details.id)
        .or(orig.user_status.clone());
    details.enrich_manhwa_tags();
    details
}

fn manga_details_changed(a: &Manga, b: &Manga) -> bool {
    a.title != b.title
        || a.description != b.description
        || a.cover_url != b.cover_url
        || a.status != b.status
        || a.genres != b.genres
        || a.author != b.author
        || a.artist != b.artist
}

#[tauri::command]
pub async fn get_manga_details(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source_id: String,
    manga: Manga,
) -> Result<Manga, String> {
    use tauri::Emitter;
    let settings = state.settings_store.load();
    let nsfw_enabled = if cfg!(feature = "sfw-only") { false } else { settings.nsfw_enabled };
    let src = state
        .registry()
        .get(&source_id)
        .ok_or_else(|| format!("Source '{}' not found", source_id))?;

    if !nsfw_enabled && (src.is_nsfw() || manga.is_nsfw()) {
        return Err("NSFW content is disabled in Settings".to_string());
    }

    let pinned: HashSet<String> = settings.pinned_source_ids.iter().cloned().collect();
    let budget = settings.cache_budget_bytes();
    let now = now_ms();

    if let Some((mut cached, fetched_at)) = state.library.get_cached_details(&manga.id, now) {
        if !nsfw_enabled && cached.is_nsfw() {
            return Err("NSFW content is disabled in Settings".to_string());
        }
        cached.user_status = state
            .library
            .get_user_status(&cached.id)
            .or(manga.user_status.clone());

        if now.saturating_sub(fetched_at) >= CACHE_REVALIDATE_AFTER_MS {
            let lib = state.library.clone();
            let orig = manga.clone();
            let sid = source_id.clone();
            let cached_cmp = cached.clone();
            let app_bg = app.clone();
            tokio::spawn(async move {
                if let Ok(raw) = src.details(&orig).await {
                    let fresh = finalize_manga_details(&lib, &orig, raw);
                    if !nsfw_enabled && fresh.is_nsfw() {
                        return;
                    }
                    let lvl = lib.resolve_manga_cache_level(&fresh.id, &sid, &pinned);
                    let changed = manga_details_changed(&cached_cmp, &fresh);
                    lib.put_cached_details(&fresh, lvl, now_ms());
                    lib.enforce_cache_budget(budget);
                    if changed {
                        let _ = app_bg.emit("manga-details-updated", &fresh);
                    }
                }
            });
        }
        return Ok(cached);
    }

    let raw = src.details(&manga).await.map_err(|e| e.to_string())?;
    if !nsfw_enabled && raw.is_nsfw() {
        return Err("NSFW content is disabled in Settings".to_string());
    }
    let details = finalize_manga_details(&state.library, &manga, raw);
    let lvl = state
        .library
        .resolve_manga_cache_level(&details.id, &source_id, &pinned);
    state.library.put_cached_details(&details, lvl, now);
    state.library.enforce_cache_budget(budget);
    Ok(details)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterListDto {
    pub chapters: Vec<Chapter>,
    pub incomplete: bool,
}

fn chapter_lists_differ(a: &[Chapter], b: &[Chapter]) -> bool {
    a.len() != b.len()
        || a.iter()
            .zip(b.iter())
            .any(|(x, y)| x.id != y.id || x.title != y.title || x.number != y.number)
}

#[tauri::command]
pub async fn get_chapters(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    source_id: String,
    manga: Manga,
    request_id: Option<String>,
    force_refresh: Option<bool>,
) -> Result<ChapterListDto, String> {
    use tauri::Emitter;
    let settings = state.settings_store.load();
    let nsfw_enabled = if cfg!(feature = "sfw-only") { false } else { settings.nsfw_enabled };
    let src = state
        .registry()
        .get(&source_id)
        .ok_or_else(|| format!("Source '{}' not found", source_id))?;

    if !nsfw_enabled && (src.is_nsfw() || manga.is_nsfw()) {
        return Err("NSFW content is disabled in Settings".to_string());
    }

    let pinned: HashSet<String> = settings.pinned_source_ids.iter().cloned().collect();
    let budget = settings.cache_budget_bytes();
    let now = now_ms();
    let bypass_cache = force_refresh.unwrap_or(false);

    if !bypass_cache {
        if let Some((cached, fetched_at)) = state.library.get_cached_chapters(&manga.id, now) {
            if now.saturating_sub(fetched_at) >= CACHE_REVALIDATE_AFTER_MS {
                let lib = state.library.clone();
                let manga_bg = manga.clone();
                let sid = source_id.clone();
                let cached_cmp = cached.clone();
                let app_bg = app.clone();
                tokio::spawn(async move {
                    if let Ok(batch) = src.chapters_streamed(&manga_bg, &|_| {}).await {
                        if !batch.chapters.is_empty() && !batch.incomplete {
                            let changed = chapter_lists_differ(&cached_cmp, &batch.chapters);
                            let lvl = lib.resolve_manga_cache_level(&manga_bg.id, &sid, &pinned);
                            lib.put_cached_chapters(&manga_bg.id, &sid, &batch.chapters, lvl, now_ms());
                            lib.update_cached_chapter_count(&manga_bg.id, batch.chapters.len() as u32);
                            lib.enforce_cache_budget(budget);
                            if changed {
                                let _ = app_bg.emit(
                                    "chapters-updated",
                                    serde_json::json!({
                                        "manga_id": manga_bg.id,
                                        "chapters": batch.chapters,
                                        "incomplete": batch.incomplete,
                                    }),
                                );
                            }
                        }
                    }
                });
            }
            return Ok(ChapterListDto {
                chapters: cached,
                incomplete: false,
            });
        }
    }

    let req_id = request_id.clone();
    let manga_id = manga.id.clone();
    let batch = src
        .chapters_streamed(&manga, &|chunk| {
            if let Some(ref rid) = req_id {
                if !chunk.is_empty() {
                    let _ = app.emit(
                        "chapters-chunk",
                        serde_json::json!({
                            "request_id": rid,
                            "manga_id": manga_id,
                            "chapters": chunk,
                        }),
                    );
                }
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    if !batch.chapters.is_empty() {
        state
            .library
            .update_cached_chapter_count(&manga.id, batch.chapters.len() as u32);
        if !batch.incomplete {
            let lvl: CacheLevel = state
                .library
                .resolve_manga_cache_level(&manga.id, &source_id, &pinned);
            state
                .library
                .put_cached_chapters(&manga.id, &source_id, &batch.chapters, lvl, now_ms());
            state.library.enforce_cache_budget(budget);
        }
    }
    Ok(ChapterListDto {
        chapters: batch.chapters,
        incomplete: batch.incomplete,
    })
}

#[tauri::command]
pub async fn get_progress_summaries(
    state: State<'_, AppState>,
) -> Result<HashMap<String, zibra_core::MangaProgressSummary>, String> {
    Ok(state.library.progress_summaries())
}

#[tauri::command]
pub async fn get_pages(
    state: State<'_, AppState>,
    source_id: String,
    chapter: Chapter,
) -> Result<Vec<MangaPage>, String> {
    if let Some(dl) = state.downloader.find_downloaded_chapter(&chapter.id) {
        let local = state.downloader.local_pages(&dl);
        if !local.is_empty() {
            return Ok(local);
        }
    }

    let nsfw_enabled = if cfg!(feature = "sfw-only") { false } else { state.settings_store.load().nsfw_enabled };
    let src = state
        .registry()
        .get(&source_id)
        .ok_or_else(|| format!("Source '{}' not found", source_id))?;

    if !nsfw_enabled && src.is_nsfw() {
        return Err("NSFW content is disabled in Settings".to_string());
    }

    src.pages(&chapter).await.map_err(|e| e.to_string())
}

pub fn sniff_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        return "image/svg+xml";
    }
    match detect_image_ext(bytes) {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        _ => "image/jpeg",
    }
}

#[tauri::command]
pub async fn get_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadItemDto>, String> {
    let jobs = state.downloader.jobs();
    let disk = state.downloader.list_downloaded();

    let mut seen: HashSet<String> = HashSet::new();
    let mut dtos: Vec<DownloadItemDto> = Vec::with_capacity(jobs.len() + disk.len());

    // Emit active / failed in-memory jobs first; let on-disk archives serve Completed entries.
    for item in jobs {
        let (status_str, progress, total_pages, downloaded_pages, archive_path) = match &item.status {
            DownloadStatus::Queued => ("Queued".to_string(), 0.0, 0, 0, None),
            DownloadStatus::Downloading { completed_pages, total_pages } => {
                let prog = if *total_pages > 0 {
                    *completed_pages as f32 / *total_pages as f32
                } else {
                    0.0
                };
                ("Downloading".to_string(), prog, *total_pages, *completed_pages, None)
            }
            DownloadStatus::Completed { .. } => continue,
            DownloadStatus::Failed { error } => (format!("Failed: {}", error), 0.0, 0, 0, None),
        };
        seen.insert(item.chapter.id.clone());
        dtos.push(DownloadItemDto {
            chapter_id: item.chapter.id.clone(),
            manga_id: item.manga.id.clone(),
            source_id: item.manga.source_id.clone(),
            manga_title: item.manga.title.clone(),
            chapter_title: item.chapter.title.clone(),
            chapter_number: item.chapter.number,
            cover_url: item.manga.cover_url.clone(),
            archive_path,
            status: status_str,
            progress,
            total_pages,
            downloaded_pages,
            downloaded_at: 0,
        });
    }

    for dl in disk {
        if !seen.insert(dl.chapter_id.clone()) {
            continue;
        }
        dtos.push(DownloadItemDto {
            chapter_id: dl.chapter_id,
            manga_id: dl.manga_id,
            source_id: dl.source_id,
            manga_title: dl.manga_title,
            chapter_title: dl.chapter_title,
            chapter_number: dl.number,
            cover_url: dl.manga_cover_url,
            archive_path: dl.archive_path.map(|p| p.to_string_lossy().to_string()),
            status: "Completed".to_string(),
            progress: 1.0,
            total_pages: dl.page_count,
            downloaded_pages: dl.page_count,
            downloaded_at: dl.downloaded_at,
        });
    }

    Ok(dtos)
}

#[tauri::command]
pub async fn queue_download(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    manga: Manga,
    chapter: Chapter,
) -> Result<(), String> {
    use tauri::Emitter;
    let src = state
        .registry()
        .get(&chapter.source_id)
        .ok_or_else(|| format!("Source '{}' not found", chapter.source_id))?;

    let pages = src.pages(&chapter).await.map_err(|e| e.to_string())?;
    let dl = state.downloader.clone();
    let _ = app.emit("downloads-updated", ());
    tokio::spawn(async move {
        let _ = dl.download_chapter(manga, chapter, pages).await;
        let _ = app.emit("downloads-updated", ());
    });
    Ok(())
}

#[tauri::command]
pub async fn cancel_download(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    chapter_id: String,
) -> Result<bool, String> {
    use tauri::Emitter;
    let cancelled = state.downloader.cancel_download(&chapter_id);
    let _ = app.emit("downloads-updated", ());
    Ok(cancelled)
}

#[tauri::command]
pub async fn get_downloaded_chapters(state: State<'_, AppState>) -> Result<Vec<DownloadedChapter>, String> {
    Ok(state.downloader.list_downloaded())
}

#[tauri::command]
pub async fn delete_downloaded_chapter(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    archive_path: String,
) -> Result<(), String> {
    use tauri::Emitter;
    state
        .downloader
        .delete_downloaded(Path::new(&archive_path))
        .map_err(|e| e.to_string())?;
    let _ = app.emit("downloads-updated", ());
    Ok(())
}

#[tauri::command]
pub async fn clear_caches(state: State<'_, AppState>) -> Result<(), String> {
    state.reader_pipeline.clear_caches();
    state.cover_cache.clear_caches();
    state.library.clear_all_cache();
    Ok(())
}

#[tauri::command]
pub async fn get_cache_stats(state: State<'_, AppState>) -> Result<CacheStats, String> {
    let max_bytes = state.settings_store.load().cache_budget_bytes();
    Ok(state.library.cache_stats(max_bytes))
}

#[tauri::command]
pub async fn get_read_chapters(
    state: State<'_, AppState>,
    manga_id: String,
) -> Result<Vec<String>, String> {
    Ok(state.library.read_chapter_ids(&manga_id).into_iter().collect())
}

#[tauri::command]
pub async fn export_backup(state: State<'_, AppState>) -> Result<BackupExportDto, String> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file_name = format!("zibra-backup-{}.zip", ts);
    let dest = state.app_dir.join("backups").join(&file_name);
    let manager = BackupManager::new(&state.app_dir);
    manager.export_backup(&state.library, &dest).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&dest).map_err(|e| e.to_string())?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(BackupExportDto {
        path: dest.to_string_lossy().to_string(),
        file_name,
        base64: encoded,
    })
}

#[tauri::command]
pub async fn import_backup_bytes(
    state: State<'_, AppState>,
    bytes: Vec<u8>,
) -> Result<usize, String> {
    if bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 {
        return Err("Backup file is empty or exceeds 64 MB limit".to_string());
    }
    let backups_dir = state.app_dir.join("backups");
    let _ = std::fs::create_dir_all(&backups_dir);
    let tmp = backups_dir.join(format!("import_{}.zip.tmp", std::process::id()));
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    let res = BackupManager::new(&state.app_dir).import_backup(&state.library, &tmp);
    let _ = std::fs::remove_file(&tmp);
    let restored = res.map_err(|e| e.to_string())?;
    let settings = state.settings_store.load();
    state.reload_registry(&settings);
    Ok(restored)
}

#[tauri::command]
pub async fn open_external_url(url: String) -> Result<(), String> {
    let parsed = url::Url::parse(url.trim()).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http/https external URLs are permitted".to_string());
    }
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(parsed.as_str());
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(parsed.as_str());
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", parsed.as_str()]);
        c
    };
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn extract_cookies_for_domain(target: &str) -> Option<String> {
    let parsed_host = if let Ok(u) = target.parse::<url::Url>() {
        u.host_str().unwrap_or(target).to_lowercase()
    } else {
        target.split('/').next().unwrap_or(target).to_lowercase()
    };
    let clean_domain = parsed_host.trim_start_matches("www.").trim_start_matches("api.");
    if clean_domain.is_empty() {
        return None;
    }

    let home = dirs::home_dir()?;
    let candidate_paths = [
        home.join(".local/share/org.zeravrix.zibra/cookies"),
        home.join(".local/share/com.zeravrix.zibra/cookies"),
        home.join(".local/share/zibrax/cookies"),
        home.join(".local/share/zibra/cookies"),
    ];

    let mut found_cookies = std::collections::HashMap::new();

    for path in &candidate_paths {
        if let Ok(content) = std::fs::read_to_string(path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("#HttpOnly_")) {
                    continue;
                }
                let effective_line = if let Some(stripped) = trimmed.strip_prefix("#HttpOnly_") {
                    stripped
                } else {
                    trimmed
                };
                let parts: Vec<&str> = effective_line.split('\t').collect();
                if parts.len() >= 7 {
                    let cookie_domain = parts[0].trim().trim_start_matches('.').to_lowercase();
                    if cookie_domain == clean_domain
                        || cookie_domain.ends_with(&format!(".{}", clean_domain))
                        || clean_domain.ends_with(&format!(".{}", cookie_domain))
                    {
                        let name = parts[5].trim();
                        let value = parts[6].trim();
                        if !name.is_empty() && !value.is_empty() {
                            found_cookies.insert(name.to_string(), value.to_string());
                        }
                    }
                }
            }
        }
    }

    if found_cookies.is_empty() {
        None
    } else {
        let cookie_str = found_cookies
            .into_iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join("; ");
        Some(cookie_str)
    }
}

pub fn inject_cookie_into_jar_raw(jar: &reqwest::cookie::Jar, cookie: &str, target_url: &url::Url) {
    let host = target_url.host_str().unwrap_or_default();
    let parent_domain = if let Some(stripped) = host.strip_prefix("www.") {
        format!(".{}", stripped)
    } else if let Some(stripped) = host.strip_prefix("api.") {
        format!(".{}", stripped)
    } else {
        format!(".{}", host)
    };

    for part in cookie.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.to_lowercase().contains("path=") {
            jar.add_cookie_str(trimmed, target_url);
        } else {
            let with_domain_and_path = format!("{}; Path=/; Domain={}", trimmed, parent_domain);
            jar.add_cookie_str(&with_domain_and_path, target_url);
            let with_path_only = format!("{}; Path=/", trimmed);
            jar.add_cookie_str(&with_path_only, target_url);
        }
    }
}

pub fn inject_cookie_into_jar(jar: &ClearableCookieJar, cookie: &str, target_url: &url::Url) {
    let host = target_url.host_str().unwrap_or_default();
    let parent_domain = if let Some(stripped) = host.strip_prefix("www.") {
        format!(".{}", stripped)
    } else if let Some(stripped) = host.strip_prefix("api.") {
        format!(".{}", stripped)
    } else {
        format!(".{}", host)
    };

    for part in cookie.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.to_lowercase().contains("path=") {
            jar.add_cookie_str(trimmed, target_url);
        } else {
            let with_domain_and_path = format!("{}; Path=/; Domain={}", trimmed, parent_domain);
            jar.add_cookie_str(&with_domain_and_path, target_url);
            let with_path_only = format!("{}; Path=/", trimmed);
            jar.add_cookie_str(&with_path_only, target_url);
        }
    }
}

fn cookie_domain_matches(cookie_domain: &str, base_host: &str) -> bool {
    let cd = cookie_domain.trim().trim_start_matches('.').to_ascii_lowercase();
    let bh = base_host.trim().trim_start_matches('.').trim_start_matches("www.").trim_start_matches("api.").to_ascii_lowercase();
    if cd.is_empty() || bh.is_empty() {
        return false;
    }
    cd == bh || bh.ends_with(&format!(".{}", cd)) || cd.ends_with(&format!(".{}", bh))
}

pub fn save_source_cookies_inner(
    state: &AppState,
    source_id: &str,
    cookie: &str,
    base_url: Option<&str>,
) -> Result<String, String> {
    let mut trimmed_cookie = cookie.trim().to_string();

    let target_url = base_url
        .and_then(|u| u.parse::<url::Url>().ok())
        .or_else(|| {
            state
                .registry()
                .get(source_id)
                .and_then(|s| s.base_url().parse::<url::Url>().ok())
        });

    // If cookie is empty, automatically attempt extraction from webview cookie storage!
    if trimmed_cookie.is_empty() {
        let lookup_domain = target_url.as_ref()
            .and_then(|u| u.host_str())
            .unwrap_or(source_id);
        if let Some(extracted) = extract_cookies_for_domain(lookup_domain) {
            trimmed_cookie = extracted;
        }
    }

    if trimmed_cookie.is_empty() {
        return Ok(String::new());
    }

    state
        .settings_store
        .update(|s| {
            s.custom_source_cookies
                .insert(source_id.to_string(), trimmed_cookie.clone());
        })
        .map_err(|e| e.to_string())?;

    if let Some(parsed) = target_url {
        inject_cookie_into_jar(&state.cookie_jar, &trimmed_cookie, &parsed);
        zibra_sources::extractor::set_domain_cookie(parsed.as_str(), &trimmed_cookie);
    } else {
        zibra_sources::extractor::set_domain_cookie(source_id, &trimmed_cookie);
    }
    Ok(trimmed_cookie)
}

fn save_source_user_agent(
    state: &AppState,
    source_id: &str,
    user_agent: &str,
    base_url: Option<&str>,
) {
    let trimmed_ua = user_agent.trim();
    if trimmed_ua.is_empty() {
        return;
    }
    let _ = state.settings_store.update(|s| {
        s.custom_source_user_agents
            .insert(source_id.to_string(), trimmed_ua.to_string());
    });
    if let Some(url_or_host) = base_url {
        zibra_sources::extractor::set_domain_user_agent(url_or_host, trimmed_ua);
    } else if let Some(src) = state.registry().get(source_id) {
        zibra_sources::extractor::set_domain_user_agent(src.base_url(), trimmed_ua);
    } else {
        zibra_sources::extractor::set_domain_user_agent(source_id, trimmed_ua);
    }
}

pub fn extract_cf_clearance(cookie_header: &str) -> Option<String> {
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim().eq_ignore_ascii_case("cf_clearance") {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

pub fn is_new_cf_clearance(initial_clearance: Option<&str>, current_clearance: Option<&str>) -> bool {
    match current_clearance.map(str::trim).filter(|s| !s.is_empty()) {
        Some(curr) => initial_clearance.map(str::trim) != Some(curr),
        None => false,
    }
}

pub fn is_cf_cookie_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "cf_clearance"
        || lower == "__cf_bm"
        || lower.starts_with("cf_")
        || lower.starts_with("__cf")
}

pub fn parse_sync_cf_ua(nav_url: &url::Url) -> String {
    let raw_ua = nav_url
        .query_pairs()
        .find(|(k, _)| k == "ua")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let cleaned: String = raw_ua
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect();
    cleaned.trim().to_string()
}

fn collect_webview_cookies(
    win: &tauri::WebviewWindow,
    base_url: &url::Url,
) -> (String, Option<String>) {
    let mut merged: HashMap<String, String> = HashMap::new();
    let base_host = base_url.host_str().unwrap_or_default();

    if let Ok(url_cookies) = win.cookies_for_url(base_url.clone()) {
        for c in url_cookies {
            if !c.name().is_empty() && !c.value().is_empty() {
                merged.insert(c.name().to_string(), c.value().to_string());
            }
        }
    }
    if let Ok(all_cookies) = win.cookies() {
        for c in all_cookies {
            let dom = c.domain().unwrap_or("");
            if (dom.is_empty() || cookie_domain_matches(dom, base_host))
                && !c.name().is_empty()
                && !c.value().is_empty()
            {
                merged.insert(c.name().to_string(), c.value().to_string());
            }
        }
    }

    let clearance = merged.get("cf_clearance").cloned();
    let header = merged
        .into_iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join("; ");
    (header, clearance)
}

fn clear_webview_cf_cookies(win: &tauri::WebviewWindow, base_url: &url::Url) {
    let base_host = base_url.host_str().unwrap_or_default();
    if let Ok(url_cookies) = win.cookies_for_url(base_url.clone()) {
        for c in url_cookies {
            if is_cf_cookie_name(c.name()) {
                let _ = win.delete_cookie(c);
            }
        }
    }
    if let Ok(all_cookies) = win.cookies() {
        for c in all_cookies {
            let dom = c.domain().unwrap_or("");
            if (dom.is_empty() || cookie_domain_matches(dom, base_host)) && is_cf_cookie_name(c.name()) {
                let _ = win.delete_cookie(c);
            }
        }
    }
}

fn clear_source_cookies_inner(state: &AppState, source_id: &str) -> Result<(), String> {
    let updated = state
        .settings_store
        .update(|s| {
            s.custom_source_cookies.remove(source_id);
            s.custom_source_user_agents.remove(source_id);
        })
        .map_err(|e| e.to_string())?;
    if let Some(src) = state.registry().get(source_id) {
        zibra_core::clear_domain_cookie(src.base_url());
    } else {
        zibra_core::clear_domain_cookie(source_id);
    }
    state.reload_cookie_jar(&updated);
    Ok(())
}

fn finalize_solver_session(app_h: &tauri::AppHandle, user_agent: &str) {
    use tauri::{Emitter, Manager};
    let state = app_h.state::<AppState>();
    let Some(target) = state.active_cf_target.write().take() else {
        if let Some(win) = app_h.get_webview_window("cloudflare-solver") {
            let _ = win.close();
        }
        return;
    };
    let s_id = target.source_id;
    let b_url = target.base_url;

    let _ = app_h.emit("cloudflare-status", serde_json::json!({
        "source_id": s_id,
        "status": "verifying",
        "message": "Extracting session cookies...",
    }));

    let combined_cookie = if let (Some(win), Ok(parsed_base)) = (
        app_h.get_webview_window("cloudflare-solver"),
        b_url.parse::<url::Url>(),
    ) {
        collect_webview_cookies(&win, &parsed_base).0
    } else {
        String::new()
    };

    save_source_user_agent(&state, &s_id, user_agent, Some(&b_url));
    let saved = save_source_cookies_inner(&state, &s_id, &combined_cookie, Some(&b_url))
        .unwrap_or_default();

    if let Some(win) = app_h.get_webview_window("cloudflare-solver") {
        let _ = win.close();
    }

    let status = if saved.is_empty() { "failed" } else { "solved" };
    let msg = if saved.is_empty() {
        "No session cookie obtained. Try solving the check manually or paste cookie header."
    } else {
        "Session verified. Retrying source..."
    };
    let _ = app_h.emit("cloudflare-status", serde_json::json!({
        "source_id": s_id,
        "status": status,
        "cookies": saved,
        "message": msg,
    }));
    let _ = app_h.emit("cloudflare-solved", serde_json::json!({
        "source_id": s_id,
        "cookies": saved,
    }));
}

fn spawn_cf_cookie_poller(
    app_handle: tauri::AppHandle,
    parsed_url: url::Url,
    initial_clearance: Option<String>,
    generation: u64,
) {
    use tauri::Manager;
    tauri::async_runtime::spawn(async move {
        let mut clearance_ticks: u8 = 0;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(900)).await;
            {
                let state = app_handle.state::<AppState>();
                let still_active = state
                    .active_cf_target
                    .read()
                    .as_ref()
                    .is_some_and(|t| t.generation == generation);
                if !still_active {
                    break;
                }
            }
            let Some(win) = app_handle.get_webview_window("cloudflare-solver") else {
                break;
            };
            let (_, current_clearance) = collect_webview_cookies(&win, &parsed_url);
            if is_new_cf_clearance(initial_clearance.as_deref(), current_clearance.as_deref()) {
                clearance_ticks = clearance_ticks.saturating_add(1);
                if clearance_ticks >= 2 {
                    let _ = win.eval(
                        "window.location.href='https://zibra.local/sync-cf?ua='+encodeURIComponent(navigator.userAgent||'');",
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                    let still_active = app_handle
                        .state::<AppState>()
                        .active_cf_target
                        .read()
                        .as_ref()
                        .is_some_and(|t| t.generation == generation);
                    if still_active {
                        finalize_solver_session(&app_handle, "");
                    }
                    break;
                }
            } else {
                clearance_ticks = 0;
            }
        }
    });
}

#[tauri::command]
pub async fn open_cloudflare_solver(
    app: tauri::AppHandle,
    url: String,
    title: Option<String>,
    source_id: Option<String>,
) -> Result<(), String> {
    use tauri::{Emitter, Manager};
    let parsed_url: url::Url = url.parse().map_err(|e: url::ParseError| e.to_string())?;
    if !matches!(parsed_url.scheme(), "http" | "https") {
        return Err("Cloudflare solver only accepts http/https URLs".to_string());
    }

    let src_id = source_id.unwrap_or_else(|| {
        parsed_url.host_str().unwrap_or("unknown").to_string()
    });
    let base_url_str = parsed_url.to_string();
    let state = app.state::<AppState>();

    let mut initial_clearance = state
        .settings_store
        .load()
        .custom_source_cookies
        .get(&src_id)
        .and_then(|c| extract_cf_clearance(c));
    let _ = clear_source_cookies_inner(&state, &src_id);
    let generation = state.next_solver_generation();

    let _ = app.emit("cloudflare-status", serde_json::json!({
        "source_id": src_id,
        "status": "opening",
        "message": "Opening Z Browser verification window...",
    }));

    if let Some(window) = app.get_webview_window("cloudflare-solver") {
        if initial_clearance.is_none() {
            initial_clearance = collect_webview_cookies(&window, &parsed_url).1;
        }
        clear_webview_cf_cookies(&window, &parsed_url);
        *state.active_cf_target.write() = Some(ActiveCfTarget {
            source_id: src_id,
            base_url: base_url_str,
            initial_clearance: initial_clearance.clone(),
            generation,
        });
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.navigate(parsed_url.clone());
        spawn_cf_cookie_poller(app, parsed_url, initial_clearance, generation);
        return Ok(());
    }

    let win_title = title.unwrap_or_else(|| "Z Browser — Verification".to_string());
    let app_handle = app.clone();
    let app_handle_close = app.clone();

    let init_script = r#"
        (function() {
            if (window.location.href === 'about:blank') return;
            function isChallengePage() {
                const title = (document.title || '').toLowerCase();
                const text = (document.body ? document.body.innerText : '').slice(0, 1200).toLowerCase();
                return title.includes('just a moment')
                    || title.includes('attention required')
                    || !!document.querySelector('#challenge-running, #challenge-form, #cf-wrapper, .cf-browser-verification')
                    || text.includes('checking your browser')
                    || text.includes('enable javascript and cookies');
            }

            function initZibraPill() {
                if (document.getElementById('zibra-cf-pill')) return;
                const pill = document.createElement('div');
                pill.id = 'zibra-cf-pill';
                pill.style.cssText = 'position:fixed;bottom:18px;right:18px;z-index:2147483647;background:rgba(15,15,20,0.94);backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px);color:#f4f4f6;border:1px solid rgba(255,255,255,0.16);border-radius:9999px;display:flex;align-items:center;gap:10px;padding:8px 14px;box-shadow:0 12px 32px rgba(0,0,0,0.6);font-family:system-ui,-apple-system,sans-serif;user-select:none;font-size:12px;';

                const statusText = document.createElement('span');
                statusText.id = 'zibra-cf-status';
                statusText.innerText = isChallengePage() ? 'Waiting for Verification...' : 'Page Loaded';
                statusText.style.cssText = 'font-weight:600;color:#d4d4d8;letter-spacing:0.2px;';

                const reloadBtn = document.createElement('button');
                reloadBtn.innerText = '↻';
                reloadBtn.title = 'Reload page';
                reloadBtn.style.cssText = 'background:rgba(255,255,255,0.1);color:#f4f4f6;border:none;border-radius:50%;width:24px;height:24px;cursor:pointer;display:flex;align-items:center;justify-content:center;font-size:13px;';
                reloadBtn.onclick = () => window.location.reload();

                const syncBtn = document.createElement('button');
                syncBtn.id = 'zibra-sync-btn';
                syncBtn.innerText = 'Sync & Close';
                syncBtn.style.cssText = 'background:#3b82f6;color:#ffffff;border:none;border-radius:9999px;padding:5px 14px;font-size:11px;font-weight:700;cursor:pointer;';

                let synced = false;
                function doSync(auto) {
                    if (synced) return;
                    synced = true;
                    syncBtn.innerText = auto ? 'Verified — Syncing' : 'Syncing...';
                    syncBtn.style.background = '#10b981';
                    const ua = navigator.userAgent || '';
                    setTimeout(() => {
                        window.location.href = 'https://zibra.local/sync-cf?ua=' + encodeURIComponent(ua);
                    }, 200);
                }

                syncBtn.onclick = () => doSync(false);
                pill.appendChild(statusText);
                pill.appendChild(reloadBtn);
                pill.appendChild(syncBtn);

                const target = document.body || document.documentElement;
                if (target) target.appendChild(pill);

                const watcher = setInterval(() => {
                    if (synced) { clearInterval(watcher); return; }
                    statusText.innerText = isChallengePage()
                        ? 'Waiting for Verification...'
                        : 'Site Ready — Click Sync & Close';
                }, 900);
            }

            if (document.readyState === 'loading') {
                document.addEventListener('DOMContentLoaded', initZibraPill);
            } else {
                initZibraPill();
            }
            setTimeout(initZibraPill, 800);
        })();
    "#;

    let blank_url: url::Url = "about:blank".parse().expect("valid about:blank URL");
    let win = tauri::WebviewWindowBuilder::new(
        &app,
        "cloudflare-solver",
        tauri::WebviewUrl::External(blank_url),
    )
    .title(win_title)
    .inner_size(540.0, 720.0)
    .center()
    .resizable(true)
    .initialization_script(init_script)
    .on_navigation(move |nav_url| {
        if nav_url.host_str() == Some("zibra.local") && nav_url.path() == "/sync-cf" {
            let user_agent = parse_sync_cf_ua(nav_url);
            let app_h = app_handle.clone();

            tauri::async_runtime::spawn(async move {
                finalize_solver_session(&app_h, &user_agent);
            });
            return false;
        }
        true
    })
    .build()
    .map_err(|e| e.to_string())?;

    if initial_clearance.is_none() {
        initial_clearance = collect_webview_cookies(&win, &parsed_url).1;
    }
    clear_webview_cf_cookies(&win, &parsed_url);
    *state.active_cf_target.write() = Some(ActiveCfTarget {
        source_id: src_id,
        base_url: base_url_str,
        initial_clearance: initial_clearance.clone(),
        generation,
    });
    let _ = win.navigate(parsed_url.clone());

    win.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            let state = app_handle_close.state::<AppState>();
            let pending = {
                let mut guard = state.active_cf_target.write();
                guard.take()
            };
            if let Some(target) = pending {
                let _ = app_handle_close.emit("cloudflare-status", serde_json::json!({
                    "source_id": target.source_id,
                    "status": "cancelled",
                    "message": "Verification window closed before syncing.",
                }));
            }
        }
    });

    spawn_cf_cookie_poller(app, parsed_url, initial_clearance, generation);
    Ok(())
}

#[tauri::command]
pub async fn save_source_cookies(
    state: State<'_, AppState>,
    source_id: String,
    cookie: String,
    base_url: Option<String>,
) -> Result<String, String> {
    save_source_cookies_inner(&state, &source_id, &cookie, base_url.as_deref())
}

#[tauri::command]
pub async fn clear_source_cookies(
    state: State<'_, AppState>,
    source_id: String,
) -> Result<(), String> {
    clear_source_cookies_inner(&state, &source_id)
}

#[tauri::command]
pub async fn get_source_cookies(
    state: State<'_, AppState>,
    source_id: String,
) -> Result<String, String> {
    let settings = state.settings_store.load();
    Ok(settings.custom_source_cookies.get(&source_id).cloned().unwrap_or_default())
}

#[tauri::command]
pub async fn get_cached_feed(
    state: State<'_, AppState>,
) -> Result<Vec<zibra_core::FeedCacheEntry>, String> {
    Ok(state.library.list_feed_cache())
}

#[tauri::command]
pub async fn save_feed_cache(
    state: State<'_, AppState>,
    entries: Vec<zibra_core::FeedCacheEntry>,
) -> Result<(), String> {
    state.library.upsert_feed_cache(&entries).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_state(temp_dir: &Path) -> AppState {
        let _ = std::fs::create_dir_all(temp_dir);
        let settings_store = std::sync::Arc::new(zibra_core::AppSettingsStore::new(temp_dir));
        let library = std::sync::Arc::new(zibra_core::LibraryStore::new(temp_dir).unwrap());
        let cookie_jar = std::sync::Arc::new(ClearableCookieJar::default());
        let http_client = reqwest::Client::builder()
            .cookie_provider(cookie_jar.clone())
            .build()
            .unwrap();
        let registry = std::sync::Arc::new(parking_lot::RwLock::new(std::sync::Arc::new(
            zibra_sources::LiveSourceRegistry::new_with_client(http_client.clone()),
        )));
        let downloader = std::sync::Arc::new(zibra_core::DesktopDownloader::new_with_client(
            temp_dir,
            2,
            http_client.clone(),
        ));
        let reader_pipeline = std::sync::Arc::new(zibra_reader::ReaderPagePipeline::new_with_client(
            temp_dir,
            128,
            http_client.clone(),
        ));
        let cover_cache = std::sync::Arc::new(zibra_reader::CoverImageCache::new_with_client(
            temp_dir,
            http_client.clone(),
        ));

        AppState {
            app_dir: temp_dir.to_path_buf(),
            settings_store,
            library,
            registry,
            downloader,
            reader_pipeline,
            cover_cache,
            http_client,
            cookie_jar,
            active_cf_target: std::sync::Arc::new(parking_lot::RwLock::new(None)),
            solver_generation: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
        }
    }

    #[test]
    fn test_save_source_cookies_parsing_and_persistence() {
        let temp_dir = std::env::temp_dir().join(format!(
            "zibra_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state = make_test_state(&temp_dir);

        let cookie_str = "cf_clearance=mock_cf_token_12345; __cf_bm=mock_bm_67890; csrftoken=abc";
        let res = save_source_cookies_inner(&state, "MANGADEX", cookie_str, Some("https://api.mangadex.org"));
        assert!(res.is_ok());

        // Check settings persisted
        let loaded = state.settings_store.load();
        assert_eq!(loaded.custom_source_cookies.get("MANGADEX").unwrap(), cookie_str);

        // Check cookie jar holds the cookies
        use reqwest::cookie::CookieStore;
        let url = "https://api.mangadex.org/manga".parse::<url::Url>().unwrap();
        let header = state.cookie_jar.cookies(&url).unwrap();
        let header_str = header.to_str().unwrap();
        assert!(header_str.contains("cf_clearance=mock_cf_token_12345"));
        assert!(header_str.contains("__cf_bm=mock_bm_67890"));
        assert!(header_str.contains("csrftoken=abc"));

        // Clear cookies via clear_source_cookies_inner wipes both settings and jar
        clear_source_cookies_inner(&state, "MANGADEX").unwrap();
        let after_clear = state.settings_store.load();
        assert!(!after_clear.custom_source_cookies.contains_key("MANGADEX"));
        assert!(state.cookie_jar.cookies(&url).is_none());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_inject_cookie_into_jar_subdomain_matching() {
        let cookie_jar = std::sync::Arc::new(ClearableCookieJar::default());
        let target_url = "https://api.mangadex.org".parse::<url::Url>().unwrap();
        inject_cookie_into_jar(&cookie_jar, "cf_clearance=test_clearance_abc123", &target_url);

        use reqwest::cookie::CookieStore;
        // Verify both root/subdomains and child paths get the cookie
        let check_url = "https://api.mangadex.org/chapter/123".parse::<url::Url>().unwrap();
        let header = cookie_jar.cookies(&check_url).unwrap();
        let header_str = header.to_str().unwrap();
        assert!(header_str.contains("cf_clearance=test_clearance_abc123"));
    }

    #[tokio::test]
    async fn test_open_external_url_scheme_guard() {
        assert!(open_external_url("javascript:alert(1)".to_string()).await.is_err());
        assert!(open_external_url("file:///etc/passwd".to_string()).await.is_err());
    }

    #[test]
    fn test_pin_favorite_status_and_read_round_trip() {
        let temp_dir = std::env::temp_dir().join(format!(
            "zibra_cmd_persist_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();

        let settings_store = zibra_core::AppSettingsStore::new(&temp_dir);
        let default_ids: Vec<String> = settings_store.load().pinned_source_ids.into_iter().collect();
        assert!(!default_ids.is_empty());
        for sid in &default_ids {
            toggle_source_pin_inner(&settings_store, sid).unwrap();
        }
        assert!(settings_store.load().pinned_source_ids.is_empty());

        let library = zibra_core::LibraryStore::new(&temp_dir).unwrap();
        let manga = zibra_core::Manga::new("m1", "Solo Test", "MANGADEX");
        let chapter = zibra_core::Chapter::new("c1", "m1", "Ch 1", Some(1.0), "MANGADEX");

        assert!(library.toggle_favorite_result(&manga).unwrap());
        assert!(library.is_favorite("m1"));
        assert!(library.set_manga_status_with_manga(Some(&manga), "m1", "COMPLETED").is_ok());
        assert_eq!(library.list_history().first().unwrap().user_status.as_deref(), Some("COMPLETED"));
        library.record_history(&manga);
        library.save_progress(&zibra_core::ReadingProgress {
            manga_id: "m1".to_string(),
            chapter_id: chapter.id.clone(),
            page_index: 5,
            total_pages: Some(12),
            scroll_offset_y: 0.0,
            chapter_number: Some(1.0),
            updated_at: 1000,
        });
        assert!(library.read_chapter_ids("m1").contains("c1"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_save_settings_preserves_cloudflare_session_fields() {
        let temp_dir = std::env::temp_dir().join(format!(
            "zibra_cmd_cf_preserve_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let state = make_test_state(&temp_dir);

        // Take a stale snapshot before Cloudflare was solved
        let mut stale_settings = state.settings_store.load();
        assert!(stale_settings.custom_source_cookies.is_empty());

        // Solve Cloudflare on backend
        save_source_user_agent(&state, "TEAMX", "CustomSolverUA/1.0", Some("https://olympustaff.com"));
        save_source_cookies_inner(
            &state,
            "TEAMX",
            "cf_clearance=fresh_token_xyz",
            Some("https://olympustaff.com"),
        )
        .unwrap();

        // Frontend changes reader_mode using its stale copy
        stale_settings.reader_mode = zibra_core::ReaderModePreference::Single;
        let saved = save_settings_inner(&state, stale_settings).unwrap();

        assert_eq!(saved.reader_mode, zibra_core::ReaderModePreference::Single);
        assert_eq!(
            saved.custom_source_cookies.get("TEAMX").map(String::as_str),
            Some("cf_clearance=fresh_token_xyz")
        );
        assert_eq!(
            saved.custom_source_user_agents.get("TEAMX").map(String::as_str),
            Some("CustomSolverUA/1.0")
        );

        let reloaded = state.settings_store.load();
        assert_eq!(reloaded.reader_mode, zibra_core::ReaderModePreference::Single);
        assert_eq!(
            reloaded.custom_source_cookies.get("TEAMX").map(String::as_str),
            Some("cf_clearance=fresh_token_xyz")
        );
        assert_eq!(
            reloaded.custom_source_user_agents.get("TEAMX").map(String::as_str),
            Some("CustomSolverUA/1.0")
        );

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_cf_clearance_requires_new_value_and_sync_url_ignores_cookies() {
        assert!(!is_new_cf_clearance(Some("expired_tok"), Some("expired_tok")));
        assert!(!is_new_cf_clearance(Some("expired_tok"), None));
        assert!(!is_new_cf_clearance(None, None));
        assert!(!is_new_cf_clearance(None, Some("   ")));
        assert!(is_new_cf_clearance(Some("expired_tok"), Some("fresh_tok")));
        assert!(is_new_cf_clearance(None, Some("fresh_tok")));

        assert_eq!(
            extract_cf_clearance("foo=1; cf_clearance=abc_123; __cf_bm=xyz").as_deref(),
            Some("abc_123")
        );
        assert!(is_cf_cookie_name("cf_clearance"));
        assert!(is_cf_cookie_name("__cf_bm"));
        assert!(!is_cf_cookie_name("sessionid"));

        // #32b: sync-cf URL cannot inject cookies; only sanitized UA is read
        let malicious_url = "https://zibra.local/sync-cf?c=cf_clearance%3Dinjected&ua=Mozilla/5.0%0d%0aWebKit"
            .parse::<url::Url>()
            .unwrap();
        let ua = parse_sync_cf_ua(&malicious_url);
        assert_eq!(ua, "Mozilla/5.0WebKit");
        assert!(!ua.contains("cf_clearance"));
    }
}

