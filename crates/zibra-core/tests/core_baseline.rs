use zibra_core::{
    detect_image_ext, is_html_or_challenge, AnimationLevel, AppSettings, AppSettingsStore,
    ArchiveImage, Chapter, ChapterArchive, ColorTheme, DesktopDownloader, LibraryStore, Manga,
    ReadingProgress,
};
use std::io::Write;

#[test]
fn test_color_themes_exist_and_bounded() {
    assert_eq!(ColorTheme::ALL.len(), 13);
    for theme in ColorTheme::ALL {
        assert!(!theme.id().is_empty());
    }
    assert_eq!(ColorTheme::Totoro.id(), "totoro");
    assert_eq!(ColorTheme::AmoledVoid.id(), "amoled");

    let nsfw = Manga::new("id1", "Yaoi Romance Title", "MANGADEX");
    assert!(nsfw.is_nsfw());
    let mut smut = Manga::new("id2", "Normal Title", "HARIMANGA");
    smut.genres = vec!["Action".to_string(), "Smut".to_string()];
    assert!(smut.is_nsfw());
}

#[test]
fn test_manhwa_detection_keywords() {
    // English keywords
    assert!(Manga::detect_manhwa("Solo Leveling Manhwa", "https://example.com/sl", &[]));
    assert!(Manga::detect_manhwa("Tower of God", "https://example.com/webtoon/tog", &[]));
    
    // Arabic keywords
    assert!(Manga::detect_manhwa("سولو ليفلينغ مانهوا", "https://example.com/sl", &[]));
    assert!(Manga::detect_manhwa("برج الإله", "https://example.com/ويبتون/tog", &[]));

    // Non-manhwa manga
    assert!(!Manga::detect_manhwa("One Piece", "https://example.com/manga/op", &["Action".to_string()]));
}

#[test]
fn test_app_settings_serde_roundtrip() {
    let settings = AppSettings::default();
    let json = serde_json::to_string(&settings).expect("Serialization failed");
    let deserialized: AppSettings = serde_json::from_str(&json).expect("Deserialization failed");

    assert_eq!(settings.theme, deserialized.theme);
    assert_eq!(settings.color_theme, deserialized.color_theme);
    assert_eq!(settings.language, deserialized.language);

    // Legacy `is_amoled: true` JSON migrates to unified `AppTheme::Amoled`
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_amoled_migrate_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zibra_settings.json"),
        r#"{"theme":"Dark","is_amoled":true}"#,
    )
    .unwrap();
    let loaded = zibra_core::AppSettingsStore::new(&dir).load();
    assert_eq!(loaded.theme, zibra_core::AppTheme::Amoled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_reading_progress_computation() {
    let progress = ReadingProgress {
        manga_id: "manga-123".to_string(),
        chapter_id: "ch-1".to_string(),
        page_index: 5,
        total_pages: Some(20),
        scroll_offset_y: 120.0,
        chapter_number: Some(1.0),
        updated_at: 1700000000,
    };

    assert_eq!(progress.page_index, 5);
    assert_eq!(progress.scroll_offset_y, 120.0);
    assert_eq!(progress.chapter_number, Some(1.0));
}

#[test]
fn test_library_store_progress_total_pages_and_latest_global_read() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_lib_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();
    let manga = Manga::new("m1", "Solo Test", "MANGADEX");
    store.record_history(&manga);
    store.save_progress(&ReadingProgress {
        manga_id: "m1".to_string(),
        chapter_id: "c1".to_string(),
        page_index: 4,
        total_pages: Some(16),
        scroll_offset_y: 42.5,
        chapter_number: Some(1.0),
        updated_at: 1700000100,
    });

    let got = store.latest_progress("m1").unwrap();
    assert_eq!(got.total_pages, Some(16));
    assert_eq!(got.scroll_offset_y, 42.5);

    let (latest_m, latest_p) = store.latest_global_read().unwrap();
    assert_eq!(latest_m.id, "m1");
    assert_eq!(latest_p.total_pages, Some(16));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_downloader_rejects_path_traversal_on_delete_and_orange_alias() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_dl_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let outside = dir.join("outside.cbz");
    {
        let mut f = std::fs::File::create(&outside).unwrap();
        let _ = f.write_all(b"not a cbz");
    }
    let dl = DesktopDownloader::new(&dir, 2);
    assert!(dl.delete_downloaded(&outside).is_err());

    let parsed: ColorTheme = serde_json::from_str("\"Orange\"").unwrap();
    assert_eq!(parsed, ColorTheme::Itsuka);

    let _ = Chapter::new("c1", "m1", "Ch 1", Some(1.0), "MANGADEX");
    let _ = ChapterArchive::is_image_name("0001.webp");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_empty_pinned_sources_persist_and_animation_full_alias() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_settings_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = AppSettingsStore::new(&dir);
    let mut s = AppSettings::default();
    assert!(!s.pinned_source_ids.is_empty());
    s.pinned_source_ids.clear();
    store.save(&s).unwrap();

    let reloaded = store.load();
    assert!(
        reloaded.pinned_source_ids.is_empty(),
        "empty pinned_source_ids must persist instead of resetting to defaults"
    );

    let anim: AnimationLevel = serde_json::from_str("\"Full\"").unwrap();
    assert_eq!(anim, AnimationLevel::Smooth);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_image_magic_detection_and_favorite_result() {
    assert_eq!(detect_image_ext(&[0x00, 0x00, 0x01, 0x00, 1, 0]), "ico");
    assert_eq!(detect_image_ext(b"BM\x00\x00"), "bmp");
    assert_eq!(detect_image_ext(b"\x00\x00\x00\x1cftypavif"), "avif");

    let mut jpeg_with_cf_exif = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg_with_cf_exif.extend_from_slice(b"cloudflare-xmp-tag");
    assert!(!is_html_or_challenge(&jpeg_with_cf_exif));
    assert!(is_html_or_challenge(b"<!DOCTYPE html><html>Checking your browser"));

    let dir = std::env::temp_dir().join(format!(
        "zibra_core_fav_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let lib = LibraryStore::new(&dir).unwrap();
    let manga = Manga::new("m-fav-1", "Test Manhwa", "MANGADEX");
    assert!(lib.toggle_favorite_result(&manga).unwrap());
    assert!(lib.is_favorite("m-fav-1"));
    lib.set_manga_status_with_manga(Some(&manga), "m-fav-1", "COMPLETED")
        .unwrap();
    assert_eq!(lib.list_favorites()[0].user_status.as_deref(), Some("COMPLETED"));
    assert_eq!(lib.list_history()[0].user_status.as_deref(), Some("COMPLETED"));

    let mut ongoing = manga.clone();
    ongoing.status = Some("ONGOING".to_string());
    lib.record_history(&ongoing);
    assert_eq!(
        lib.list_history()[0].user_status.as_deref(),
        Some("COMPLETED"),
        "record_history must not overwrite user COMPLETED status"
    );

    lib.set_manga_status_with_manga(Some(&manga), "m-fav-1", "READING")
        .unwrap();
    assert_eq!(lib.list_history()[0].user_status.as_deref(), Some("READING"));

    assert!(!lib.toggle_favorite_result(&manga).unwrap());
    assert!(!lib.is_favorite("m-fav-1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_downloader_local_cover_and_delete_cleanup() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_dl_cleanup_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dl = DesktopDownloader::new(&dir, 2);
    let manga_dir = dl.downloads_dir().join("Solo Test");
    std::fs::create_dir_all(&manga_dir).unwrap();

    let cover_path = manga_dir.join("cover.png");
    std::fs::write(&cover_path, b"\x89PNG\r\n\x1a\ncover").unwrap();

    let img_path = dir.join("p1.png");
    std::fs::write(&img_path, b"\x89PNG\r\n\x1a\npage1").unwrap();

    let cbz1 = manga_dir.join("Chapter 1.cbz");
    let cbz2 = manga_dir.join("Chapter 2.cbz");
    let imgs = vec![ArchiveImage {
        entry_name: "0001.png".to_string(),
        file_path: img_path.clone(),
    }];
    let m1 = serde_json::json!({
        "mangaId": "m1",
        "sourceId": "MANGADEX",
        "mangaTitle": "Solo Test",
        "mangaCoverUrl": "https://example.com/cov.png",
        "chapterId": "c1",
        "chapterTitle": "Chapter 1",
        "chapterNumber": 1.0
    })
    .to_string();
    let m2 = serde_json::json!({
        "mangaId": "m1",
        "sourceId": "MANGADEX",
        "mangaTitle": "Solo Test",
        "mangaCoverUrl": "https://example.com/cov.png",
        "chapterId": "c2",
        "chapterTitle": "Chapter 2",
        "chapterNumber": 2.0
    })
    .to_string();
    ChapterArchive::write(&cbz1, &imgs, None, Some(&m1)).unwrap();
    ChapterArchive::write(&cbz2, &imgs, None, Some(&m2)).unwrap();

    let list = dl.list_downloaded();
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|d| d.manga_cover_url.as_deref() == Some(cover_path.to_string_lossy().as_ref())));
    assert!(list.iter().any(|d| d.number == Some(1.0)));
    assert!(list.iter().any(|d| d.number == Some(2.0)));

    // Deleting 1 chapter keeps cover & remaining chapter
    dl.delete_downloaded(&cbz1).unwrap();
    assert!(!cbz1.exists());
    assert!(cover_path.exists());
    assert_eq!(dl.list_downloaded().len(), 1);

    // Deleting last chapter removes cover & empty manga dir cleanly
    dl.delete_downloaded(&cbz2).unwrap();
    assert!(!cbz2.exists());
    assert!(!cover_path.exists());
    assert!(!manga_dir.exists());
    assert!(dl.list_downloaded().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_feed_cache_persists_and_prunes_after_30_days() {
    use zibra_core::FeedCacheEntry;
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_feed_cache_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let fresh_ms = now_ms - 2 * 86_400_000;
    let stale_ms = now_ms - 35 * 86_400_000;

    store
        .upsert_feed_cache(&[
            FeedCacheEntry {
                manga_id: "m-fresh".to_string(),
                source_id: "ASURASCANS".to_string(),
                manga_title: "Fresh Series".to_string(),
                cover_url: Some("https://img.test/fresh.jpg".to_string()),
                manga_url: Some("https://site.test/fresh".to_string()),
                chapter_id: "c-10".to_string(),
                chapter_title: "Chapter 10".to_string(),
                chapter_number: Some(10.0),
                upload_date: Some(fresh_ms),
                chapter_url: Some("https://site.test/fresh/10".to_string()),
                cached_at: now_ms,
            },
            FeedCacheEntry {
                manga_id: "m-stale".to_string(),
                source_id: "ASURASCANS".to_string(),
                manga_title: "Stale Series".to_string(),
                cover_url: None,
                manga_url: None,
                chapter_id: "c-1".to_string(),
                chapter_title: "Chapter 1".to_string(),
                chapter_number: Some(1.0),
                upload_date: Some(stale_ms),
                chapter_url: None,
                cached_at: stale_ms,
            },
        ])
        .unwrap();

    let got = store.list_feed_cache();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].manga_id, "m-fresh");
    assert_eq!(got[0].chapter_title, "Chapter 10");

    // Updating with a null upload_date clears the stale timestamp instead of freezing it.
    store
        .upsert_feed_cache(&[FeedCacheEntry {
            manga_id: "m-fresh".to_string(),
            source_id: "ASURASCANS".to_string(),
            manga_title: "Fresh Series".to_string(),
            cover_url: Some("https://img.test/fresh.jpg".to_string()),
            manga_url: Some("https://site.test/fresh".to_string()),
            chapter_id: "c-10".to_string(),
            chapter_title: "Chapter 10".to_string(),
            chapter_number: Some(10.0),
            upload_date: None,
            chapter_url: Some("https://site.test/fresh/10".to_string()),
            cached_at: now_ms,
        }])
        .unwrap();
    let cleared = store.list_feed_cache();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0].upload_date, None);

    // Unfavouriting cleans up feed_cache immediately.
    let fav = Manga::new("m-fresh", "Fresh Series", "ASURASCANS");
    assert!(store.toggle_favorite_result(&fav).unwrap());
    store.remove_favorite("m-fresh").unwrap();
    assert!(store.list_feed_cache().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_progress_summary_updates_when_new_chapters_arrive() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_prog_summary_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();
    let mut manga = Manga::new("m-prog", "Progress Test", "MANGADEX");
    manga.cached_chapter_count = Some(2);
    store.save_favorite(&manga).unwrap();

    for idx in 1..=2 {
        store.save_progress(&ReadingProgress {
            manga_id: "m-prog".to_string(),
            chapter_id: format!("c-{idx}"),
            page_index: 9,
            total_pages: Some(10),
            scroll_offset_y: 0.0,
            chapter_number: Some(idx as f32),
            updated_at: 1700000000 + idx,
        });
    }
    let before = store.progress_summaries();
    let s1 = before.get("m-prog").unwrap();
    assert_eq!(s1.read_chapters, 2);
    assert_eq!(s1.cached_chapter_count, Some(2));

    // New chapters arrive -> cached_chapter_count bumps from 2 to 3 while read stays 2.
    store.update_cached_chapter_count("m-prog", 3);
    let after = store.progress_summaries();
    let s2 = after.get("m-prog").unwrap();
    assert_eq!(s2.read_chapters, 2);
    assert_eq!(s2.cached_chapter_count, Some(3));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_old_settings_missing_field_preserves_values() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_old_settings_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    // Simulate an older zibra_settings.json missing newer/optional fields.
    std::fs::write(
        dir.join("zibra_settings.json"),
        r#"{
            "theme": "Light",
            "color_theme": "Miku",
            "language": "Arabic",
            "nsfw_enabled": true,
            "ram_cache_budget_mb": 512
        }"#,
    )
    .unwrap();

    let loaded = AppSettingsStore::new(&dir).load();
    assert_eq!(loaded.language, zibra_core::AppLanguage::Arabic);
    #[cfg(not(feature = "sfw-only"))]
    assert!(loaded.nsfw_enabled);
    #[cfg(feature = "sfw-only")]
    assert!(!loaded.nsfw_enabled);
    assert_eq!(loaded.ram_cache_budget_mb, 512);
    assert_eq!(loaded.theme, zibra_core::AppTheme::Light);

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "sfw-only")]
#[test]
fn test_sfw_only_forces_false_and_strips_nsfw_pins() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_sfw_only_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zibra_settings.json"),
        r#"{
            "nsfw_enabled": true,
            "pinned_source_ids": ["MANGADEX", "TOONILY", "ARABTOONS", "zibra:mihentai"]
        }"#,
    )
    .unwrap();

    let store = AppSettingsStore::new(&dir);
    let loaded = store.load();
    assert!(!loaded.nsfw_enabled);
    assert!(loaded.pinned_source_ids.contains("MANGADEX"));
    assert!(!loaded.pinned_source_ids.contains("TOONILY"));
    assert!(!loaded.pinned_source_ids.contains("ARABTOONS"));
    assert!(!loaded.pinned_source_ids.contains("zibra:mihentai"));

    let mut attempt = loaded.clone();
    attempt.nsfw_enabled = true;
    attempt.pinned_source_ids.insert("TOONILY".to_string());
    store.save(&attempt).unwrap();
    let reloaded = store.load();
    assert!(!reloaded.nsfw_enabled);
    assert!(!reloaded.pinned_source_ids.contains("TOONILY"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_onboarding_first_launch_and_upgrade_behavior() {
    let base = std::env::temp_dir().join(format!(
        "zibra_core_onboarding_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let fresh_dir = base.join("fresh");
    let legacy_dir = base.join("legacy");
    std::fs::create_dir_all(&fresh_dir).unwrap();
    std::fs::create_dir_all(&legacy_dir).unwrap();

    // 1. True first launch (no settings file) -> false, and stays false until completed.
    let fresh_store = AppSettingsStore::new(&fresh_dir);
    let mut first = fresh_store.load();
    assert!(!first.onboarding_completed);
    let reloaded_unfinished = fresh_store.load();
    assert!(!reloaded_unfinished.onboarding_completed);

    // 2. Completing onboarding persists true across reloads.
    first.onboarding_completed = true;
    fresh_store.save(&first).unwrap();
    let raw = std::fs::read_to_string(fresh_dir.join("zibra_settings.json")).unwrap();
    assert!(raw.contains("\"onboarding_completed\": true"));
    assert!(fresh_store.load().onboarding_completed);

    // 3. Pre-existing settings file missing onboarding_completed (upgrade / v2.3.1 / backup) -> true.
    std::fs::write(
        legacy_dir.join("zibra_settings.json"),
        r#"{ "theme": "Dark", "disk_cache_budget_mb": 1024 }"#,
    )
    .unwrap();
    let legacy_loaded = AppSettingsStore::new(&legacy_dir).load();
    assert!(legacy_loaded.onboarding_completed);
    assert_eq!(legacy_loaded.max_cache_size_mb, 1024);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_backup_wal_favorite_roundtrip() {
    let base = std::env::temp_dir().join(format!(
        "zibra_core_backup_wal_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let src_dir = base.join("src");
    let dst_dir = base.join("dst");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let src_store = LibraryStore::new(&src_dir).unwrap();
    let manga = Manga::new("m-wal-1", "WAL Favorite Test", "MANGADEX");
    src_store.save_favorite(&manga).unwrap();
    assert_eq!(src_store.list_favorites().len(), 1);

    let zip_path = base.join("backup.zip");
    zibra_core::BackupManager::new(&src_dir)
        .export_backup(&src_store, &zip_path)
        .unwrap();

    // Open dst_store first (live DB handle), then restore backup into it
    let dst_store = LibraryStore::new(&dst_dir).unwrap();
    zibra_core::BackupManager::new(&dst_dir)
        .import_backup(&dst_store, &zip_path)
        .unwrap();

    // Re-query dst_store (or a fresh handle on dst_dir) -> favorite must exist
    assert_eq!(dst_store.list_favorites().len(), 1);
    assert_eq!(dst_store.list_favorites()[0].id, "m-wal-1");

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn test_downloader_chapter_id_uniqueness_dot_rejection_and_legacy_open() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let base = std::env::temp_dir().join(format!(
        "zibra_core_dl_part1_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dl = DesktopDownloader::new(&base, 2);

    // 1. Reject '.' and '..' traversal in manga/chapter titles
    let dot_manga = Manga::new("m-dot", "..", "MANGADEX");
    let dot_ch = Chapter::new("c-dot", "m-dot", "..", Some(1.0), "MANGADEX");
    let (manga_dir, temp_dir, target_cbz) = dl.resolve_chapter_paths(&dot_manga, &dot_ch).unwrap();
    assert!(manga_dir.starts_with(dl.downloads_dir()));
    assert_eq!(manga_dir.parent(), Some(dl.downloads_dir()));
    assert_eq!(temp_dir.parent(), Some(manga_dir.as_path()));
    assert_eq!(target_cbz.parent(), Some(manga_dir.as_path()));
    assert!(
        !manga_dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir))
    );

    let single_dot_manga = Manga::new("m-sdot", ".", "MANGADEX");
    let single_dot_ch = Chapter::new("c-sdot", "m-sdot", ".", Some(1.0), "MANGADEX");
    let (s_dir, _, s_cbz) = dl
        .resolve_chapter_paths(&single_dot_manga, &single_dot_ch)
        .unwrap();
    assert_eq!(s_dir.parent(), Some(dl.downloads_dir()));
    assert_ne!(s_dir.file_name().and_then(|s| s.to_str()), Some("."));
    assert_ne!(s_cbz.file_name().and_then(|s| s.to_str()), Some("..cbz"));

    // 2. Local tiny HTTP server serving a valid PNG (68 bytes, > min_bytes=64)
    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
    png.resize(80, 0x42);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        for _ in 0..4 {
            if let Ok((mut sock, _)) = listener.accept().await {
                let png_clone = png.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = sock.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png_clone.len()
                    );
                    let _ = sock.write_all(header.as_bytes()).await;
                    let _ = sock.write_all(&png_clone).await;
                });
            }
        }
    });

    // Same title "Special", distinct chapter IDs must not overwrite each other
    let manga = Manga::new("m-dup", "Same Title Test", "MANGADEX");
    let ch1 = Chapter::new("ch-id-1", "m-dup", "Special", Some(1.0), "MANGADEX");
    let ch2 = Chapter::new("ch-id-2", "m-dup", "Special", Some(2.0), "MANGADEX");
    let page1 = vec![zibra_core::MangaPage::new(
        0,
        format!("http://{}/p1.png", addr),
        None,
    )];
    let page2 = vec![zibra_core::MangaPage::new(
        0,
        format!("http://{}/p2.png", addr),
        None,
    )];

    let p1 = dl.download_chapter(manga.clone(), ch1, page1).await.unwrap();
    let p2 = dl.download_chapter(manga.clone(), ch2, page2).await.unwrap();
    assert_ne!(p1, p2);
    assert!(p1.exists());
    assert!(p2.exists());

    // 3. Old download without chapter ID suffix still lists and opens
    let legacy_dir = dl.downloads_dir().join("Same Title Test");
    let legacy_cbz = legacy_dir.join("Legacy Chapter.cbz");
    let img_src = base.join("legacy.png");
    std::fs::write(&img_src, b"\x89PNG\r\n\x1a\nlegacy_page").unwrap();
    let legacy_manifest = serde_json::json!({
        "mangaId": "m-dup",
        "sourceId": "MANGADEX",
        "mangaTitle": "Same Title Test",
        "chapterId": "ch-legacy-old",
        "chapterTitle": "Legacy Chapter",
        "chapterNumber": 0.5
    })
    .to_string();
    ChapterArchive::write(
        &legacy_cbz,
        &[ArchiveImage {
            entry_name: "0001.png".to_string(),
            file_path: img_src,
        }],
        None,
        Some(&legacy_manifest),
    )
    .unwrap();

    let all_dl = dl.list_downloaded();
    assert_eq!(all_dl.len(), 3);
    assert!(dl.find_downloaded_chapter("ch-id-1").is_some());
    assert!(dl.find_downloaded_chapter("ch-id-2").is_some());
    let legacy_found = dl.find_downloaded_chapter("ch-legacy-old").unwrap();
    assert_eq!(dl.local_pages(&legacy_found).len(), 1);

    srv.abort();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_nsfw_whole_word_and_no_false_positives_on_titles() {
    let barakamon = Manga::new("https://example.com/manga/barakamon", "Barakamon", "MANGADEX");
    assert!(!barakamon.is_nsfw(), "Barakamon must not match 'bara'");

    let premature = Manga::new("https://example.com/manga/premature", "Premature", "MANGADEX");
    assert!(!premature.is_nsfw(), "Premature must not match 'mature'");

    let mut tagged = Manga::new("m-tag", "Normal Title", "MANGADEX");
    tagged.genres = vec!["Romance".to_string(), "Mature".to_string()];
    assert!(tagged.is_nsfw(), "Real 18+ genre tag must stay hidden");

    let explicit_title = Manga::new("m-18", "Series 18+ Edition", "MANGADEX");
    assert!(explicit_title.is_nsfw());
}

#[test]
fn test_user_status_migrates_old_db_and_survives_source_refresh() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_user_status_mig_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("zibra_library.sqlite3");

    // Create a pre-migration database without user_status column
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE library_manga (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 cover_url TEXT,
                 description TEXT NOT NULL DEFAULT '',
                 source_id TEXT NOT NULL,
                 author TEXT,
                 artist TEXT,
                 genres_json TEXT NOT NULL DEFAULT '[]',
                 status TEXT,
                 cached_chapter_count INTEGER,
                 url TEXT,
                 is_manhwa INTEGER NOT NULL DEFAULT 1,
                 category TEXT NOT NULL DEFAULT 'Favorites',
                 added_at INTEGER NOT NULL
             );
             CREATE TABLE history_manga (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 cover_url TEXT,
                 description TEXT NOT NULL DEFAULT '',
                 source_id TEXT NOT NULL,
                 author TEXT,
                 artist TEXT,
                 genres_json TEXT NOT NULL DEFAULT '[]',
                 status TEXT,
                 cached_chapter_count INTEGER,
                 url TEXT,
                 is_manhwa INTEGER NOT NULL DEFAULT 1,
                 last_accessed INTEGER NOT NULL
             );
             INSERT INTO library_manga (id, title, source_id, status, added_at)
             VALUES ('m-done', 'Finished Read', 'ASURASCANS', 'COMPLETED', 100),
                    ('m-pub', 'Ongoing Read', 'ASURASCANS', 'ONGOING', 100);
             INSERT INTO history_manga (id, title, source_id, status, last_accessed)
             VALUES ('m-done', 'Finished Read', 'ASURASCANS', 'COMPLETED', 100),
                    ('m-pub', 'Ongoing Read', 'ASURASCANS', 'ONGOING', 100);",
        )
        .unwrap();
    }

    let store = LibraryStore::new(&dir).unwrap();
    let favs = store.list_favorites();
    let done = favs.iter().find(|m| m.id == "m-done").unwrap();
    let pub_only = favs.iter().find(|m| m.id == "m-pub").unwrap();
    assert_eq!(done.user_status.as_deref(), Some("COMPLETED"));
    assert_eq!(pub_only.user_status, None);

    // User marks m-pub as READING, then source refresh claims publication is COMPLETED
    store
        .set_manga_status_with_manga(None, "m-pub", "READING")
        .unwrap();
    let mut refreshed = Manga::new("m-pub", "Ongoing Read", "ASURASCANS");
    refreshed.status = Some("COMPLETED".to_string());
    store.record_history(&refreshed);
    store.save_favorite(&refreshed).unwrap();

    let after_fav = store
        .list_favorites()
        .into_iter()
        .find(|m| m.id == "m-pub")
        .unwrap();
    assert_eq!(after_fav.status.as_deref(), Some("COMPLETED"));
    assert_eq!(after_fav.user_status.as_deref(), Some("READING"));

    let after_hist = store
        .list_history()
        .into_iter()
        .find(|m| m.id == "m-pub")
        .unwrap();
    assert_eq!(after_hist.status.as_deref(), Some("COMPLETED"));
    assert_eq!(after_hist.user_status.as_deref(), Some("READING"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_fetch_image_uses_per_host_user_agent_and_cookie() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let solver_ua = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 ZibraSolver/1.0";
    let solver_cookie = "cf_clearance=host_ua_match_ok";
    zibra_core::set_domain_user_agent("http://localhost/", solver_ua);
    zibra_core::set_domain_cookie("http://localhost/", solver_cookie);

    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
    png.resize(80, 0x33);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let captured_srv = captured.clone();

    let srv = tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            *captured_srv.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).to_string();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            let _ = sock.write_all(header.as_bytes()).await;
            let _ = sock.write_all(&png).await;
        }
    });

    // Client deliberately configured with a different default UA than the solver UA
    let client = reqwest::Client::builder()
        .user_agent("WrongDefaultUA/99.0")
        .build()
        .unwrap();
    let img_url = format!("http://localhost:{}/cover.png", port);
    let referers = zibra_core::build_image_referers(&img_url, None);
    let bytes = zibra_core::fetch_image_with_referers(
        &client,
        &img_url,
        &referers,
        &std::collections::HashMap::new(),
        32,
    )
    .await
    .unwrap();
    assert_eq!(bytes.len(), 80);

    let req_text = captured.lock().unwrap().to_lowercase();
    assert!(
        req_text.contains(&format!("user-agent: {}", solver_ua.to_lowercase())),
        "expected solver UA in image request, got:\n{}",
        req_text
    );
    assert!(
        req_text.contains("cookie: cf_clearance=host_ua_match_ok"),
        "expected host cookie in image request, got:\n{}",
        req_text
    );
    assert!(
        !req_text.contains("sec-ch-ua:"),
        "WebKit UA must not send Chrome Sec-Ch-Ua headers"
    );

    zibra_core::clear_domain_cookie("http://localhost/");
    srv.abort();
}

#[tokio::test]
async fn test_fetch_image_stops_on_connection_error_and_caps_10s() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::net::TcpListener;

    // 1. Connection reset / EOF immediately on accept -> simulates unreachable/broken host across 4 referers.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_srv = hits.clone();
    let srv = tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            drop(sock); // immediate connection close (incomplete message / connect error)
        }
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(4))
        .build()
        .unwrap();
    let img_url = format!("http://{}/cover.jpg", addr);
    let referers = zibra_core::build_image_referers(
        &img_url,
        Some("https://referer-a.test/manga/1"),
    );
    assert_eq!(referers.len(), 4);

    let t0 = std::time::Instant::now();
    let res = zibra_core::fetch_image_with_referers(
        &client,
        &img_url,
        &referers,
        &std::collections::HashMap::new(),
        32,
    )
    .await;
    let elapsed_eof = t0.elapsed();
    let attempts = hits.load(Ordering::SeqCst);
    eprintln!("[BENCH] broken-host attempts={} elapsed={:?}", attempts, elapsed_eof);
    assert!(res.is_err());
    assert_eq!(attempts, 1, "must stop after 1 attempt instead of trying all 4 referers");
    srv.abort();

    // 2. Stalled/blackhole server with 4 referers and 15s client timeout -> must cap at ~10s total, not 4*15s=60s.
    let stall_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stall_addr = stall_listener.local_addr().unwrap();
    let stall_srv = tokio::spawn(async move {
        let mut sockets = Vec::new();
        while let Ok((sock, _)) = stall_listener.accept().await {
            sockets.push(sock); // hold open without sending headers
        }
    });
    let slow_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap();
    let stall_url = format!("http://{}/slow.jpg", stall_addr);
    let stall_refs = zibra_core::build_image_referers(
        &stall_url,
        Some("https://referer-b.test/manga/2"),
    );
    let t1 = std::time::Instant::now();
    let stall_res = zibra_core::fetch_image_with_referers(
        &slow_client,
        &stall_url,
        &stall_refs,
        &std::collections::HashMap::new(),
        32,
    )
    .await;
    let elapsed_stall = t1.elapsed();
    eprintln!("[BENCH] stalled-host elapsed={:?}", elapsed_stall);
    assert!(stall_res.is_err());
    assert!(
        elapsed_stall.as_secs_f32() < 11.5,
        "expected ~10s total cap, took {:?}",
        elapsed_stall
    );
    stall_srv.abort();
}

#[test]
fn test_unified_cache_levels_promotion_ttl_and_budget() {
    use zibra_core::{CacheKind, CacheLevel, Chapter, ReadingProgress, CACHE_TTL_72H_MS};

    let dir = std::env::temp_dir().join(format!(
        "zibra_core_unified_cache_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();
    let pinned = std::collections::HashSet::new();
    let now = 1_700_000_000_000i64;

    let mut fav_old = Manga::new("fav-old", "UNPINNED_SRC", "Older Favourite");
    fav_old.cover_url = Some("https://cdn.test/fav-old.jpg".into());
    let mut fav_new = Manga::new("fav-new", "UNPINNED_SRC", "Newer Favourite");
    fav_new.cover_url = Some("https://cdn.test/fav-new.jpg".into());
    let temp = Manga::new("temp-1", "UNPINNED_SRC", "Browsed Temp");

    // 1. Ephemeral browse resolves to Session
    assert_eq!(
        store.resolve_manga_cache_level(&temp.id, &temp.source_id, &pinned),
        CacheLevel::Session
    );
    let sess_file = dir.join("cache").join("pages").join("sess.bin");
    std::fs::create_dir_all(sess_file.parent().unwrap()).unwrap();
    std::fs::write(&sess_file, vec![1u8; 400]).unwrap();
    store.put_cached_file_entry(
        CacheKind::Page,
        "https://cdn.test/sess.jpg",
        "pages/sess.bin",
        400,
        Some(&temp.id),
        Some(&temp.source_id),
        CacheLevel::Session,
        now,
    );

    // Reading progress promotes manga & its existing cache entries to 72h TTL
    store.put_cached_details(&temp, CacheLevel::Session, now);
    store.save_progress(&ReadingProgress {
        manga_id: temp.id.clone(),
        chapter_id: "ch-1".into(),
        page_index: 3,
        total_pages: Some(20),
        scroll_offset_y: 0.0,
        chapter_number: Some(1.0),
        updated_at: now,
    });
    assert_eq!(
        store.resolve_manga_cache_level(&temp.id, &temp.source_id, &pinned),
        CacheLevel::Ttl72h
    );

    // 72h TTL pruning deletes only stale level-1 entries > 72h after last access
    assert_eq!(store.prune_expired_72h_at(now + CACHE_TTL_72H_MS - 1_000), 0);
    assert!(store.get_cached_details(&temp.id, now + 100).is_some());
    assert_eq!(
        store.prune_expired_72h_at(now + 100 + CACHE_TTL_72H_MS + 1_000),
        2
    );
    assert!(!sess_file.exists(), "expired 72h page file must be removed");

    // 2. Favouriting from ANY source makes its cache Permanent without copying
    store.put_cached_details(&fav_old, CacheLevel::Session, now);
    store.save_favorite(&fav_old).unwrap();
    assert_eq!(
        store.resolve_manga_cache_level(&fav_old.id, &fav_old.source_id, &pinned),
        CacheLevel::Permanent
    );
    store.save_favorite(&fav_new).unwrap();
    store.save_progress(&ReadingProgress {
        manga_id: fav_old.id.clone(),
        chapter_id: "c1".into(),
        page_index: 1,
        total_pages: Some(10),
        scroll_offset_y: 0.0,
        chapter_number: Some(1.0),
        updated_at: now - 10_000,
    });
    store.save_progress(&ReadingProgress {
        manga_id: fav_new.id.clone(),
        chapter_id: "c1".into(),
        page_index: 1,
        total_pages: Some(10),
        scroll_offset_y: 0.0,
        chapter_number: Some(1.0),
        updated_at: now,
    });

    // Unfavouriting demotes back down to Ttl72h (since progress exists) / Session
    store.remove_favorite(&temp.id).unwrap();
    assert_eq!(store.purge_session_cache(), 0);

    // 3. Budget eviction order: Session -> oldest 72h -> least-recently-read fav pages
    //    NEVER deletes permanent cover/details/chapters or downloads!
    let download_cbz = dir.join("downloads").join("kept.cbz");
    std::fs::create_dir_all(download_cbz.parent().unwrap()).unwrap();
    std::fs::write(&download_cbz, b"cbz-data").unwrap();

    let fav_cover = dir.join("cache").join("covers").join("fav_old.cov");
    let fav_old_page = dir.join("cache").join("pages").join("fav_old_p1.bin");
    let fav_new_page = dir.join("cache").join("pages").join("fav_new_p1.bin");
    let ttl_page = dir.join("cache").join("pages").join("ttl_p1.bin");
    let sess_page2 = dir.join("cache").join("pages").join("sess2.bin");
    for (p, sz) in [
        (&fav_cover, 120usize),
        (&fav_old_page, 500),
        (&fav_new_page, 500),
        (&ttl_page, 400),
        (&sess_page2, 300),
    ] {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![7u8; sz]).unwrap();
    }

    store.put_cached_chapters(
        &fav_old.id,
        &fav_old.source_id,
        &[Chapter::new("c1", &fav_old.id, "Ch 1", Some(1.0), &fav_old.source_id)],
        CacheLevel::Permanent,
        now,
    );
    store.put_cached_file_entry(
        CacheKind::Cover,
        "https://cdn.test/fav-old.jpg",
        "covers/fav_old.cov",
        120,
        Some(&fav_old.id),
        Some(&fav_old.source_id),
        CacheLevel::Permanent,
        now,
    );
    store.put_cached_file_entry(
        CacheKind::Page,
        "https://cdn.test/fav-old/1.jpg",
        "pages/fav_old_p1.bin",
        500,
        Some(&fav_old.id),
        Some(&fav_old.source_id),
        CacheLevel::Permanent,
        now,
    );
    store.put_cached_file_entry(
        CacheKind::Page,
        "https://cdn.test/fav-new/1.jpg",
        "pages/fav_new_p1.bin",
        500,
        Some(&fav_new.id),
        Some(&fav_new.source_id),
        CacheLevel::Permanent,
        now,
    );
    store.put_cached_file_entry(
        CacheKind::Page,
        "https://cdn.test/ttl/1.jpg",
        "pages/ttl_p1.bin",
        400,
        None,
        Some("KOMGA"),
        CacheLevel::Ttl72h,
        now,
    );
    store.put_cached_file_entry(
        CacheKind::Page,
        "https://cdn.test/sess2.jpg",
        "pages/sess2.bin",
        300,
        None,
        Some("ASURASCANS"),
        CacheLevel::Session,
        now,
    );

    // Budget leaves room only for permanent metadata/cover + newer-read fav page:
    // must drop sess2 (300), ttl (400), and older fav page fav_old_p1 (500),
    // while keeping newer fav page + fav metadata/cover intact.
    let target_budget = store.cache_stats(u64::MAX).used_bytes - (300 + 400 + 500) + 50;
    let remaining = store.enforce_cache_budget(target_budget);
    assert!(
        remaining <= target_budget,
        "remaining={} exceeded budget {}",
        remaining,
        target_budget
    );
    assert!(!sess_page2.exists(), "Session page evicted first");
    assert!(!ttl_page.exists(), "72h page evicted second");
    assert!(!fav_old_page.exists(), "older-read fav page evicted third");
    assert!(fav_new_page.exists(), "newer-read fav page kept within budget");
    assert!(fav_cover.exists(), "Permanent cover must never be evicted");
    assert!(store.get_cached_details(&fav_old.id, now).is_some(), "Permanent details must never be evicted");
    assert!(store.get_cached_chapters(&fav_old.id, now).is_some(), "Permanent chapters must never be evicted");
    assert!(download_cbz.exists(), "Downloads must never be touched by cache eviction");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_history_separates_last_read_at_from_open_access_and_migrates() {
    let dir = std::env::temp_dir().join(format!(
        "zibra_core_history_read_at_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();

    let read_manga = Manga::new("m-read", "Read Series", "MANGADEX");
    let opened_manga = Manga::new("m-opened", "Just Opened", "MANGADEX");

    store.record_history(&read_manga);
    store.save_progress(&ReadingProgress {
        manga_id: read_manga.id.clone(),
        chapter_id: "ch-1".into(),
        page_index: 2,
        total_pages: Some(15),
        scroll_offset_y: 0.0,
        chapter_number: Some(1.0),
        updated_at: 1_700_000_500_000,
    });

    // Opening another manga's details updates last_accessed only, NOT last_read_at
    std::thread::sleep(std::time::Duration::from_millis(5));
    store.record_history(&opened_manga);
    // Re-opening read_manga details must NOT change its last_read_at
    store.record_history(&read_manga);

    let entries = store.list_history_entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].manga.id, "m-read", "read manga stays above opened-only manga");
    assert_eq!(entries[0].last_read_at, Some(1_700_000_500_000));
    assert_eq!(entries[1].manga.id, "m-opened");
    assert_eq!(entries[1].last_read_at, None);

    let (latest_m, _) = store.latest_global_read().unwrap();
    assert_eq!(latest_m.id, "m-read");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_migrate_manga_source_atomic_chapter_number_mapping() {
    use zibra_core::Chapter;

    let dir = std::env::temp_dir().join(format!(
        "zibra_core_migrate_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = LibraryStore::new(&dir).unwrap();

    let mut old = Manga::new("old-1", "Hero Title", "SOURCE_A");
    old.user_status = Some("READING".into());
    store.save_favorite(&old).unwrap();
    store.record_history(&old);
    store.save_progress(&ReadingProgress {
        manga_id: "old-1".into(),
        chapter_id: "old-ch-1".into(),
        page_index: 10,
        total_pages: Some(12),
        scroll_offset_y: 0.0,
        chapter_number: Some(1.0),
        updated_at: 1_700_000_100_000,
    });
    store.save_progress(&ReadingProgress {
        manga_id: "old-1".into(),
        chapter_id: "old-ch-10-5".into(),
        page_index: 5,
        total_pages: Some(20),
        scroll_offset_y: 12.0,
        chapter_number: Some(10.5),
        updated_at: 1_700_000_200_000,
    });

    let target = Manga::new("new-1", "Hero Title", "SOURCE_B");
    let target_chapters = vec![
        Chapter::new("new-ch-1", "new-1", "Ch 1", Some(1.0), "SOURCE_B"),
        Chapter::new("new-ch-10-5", "new-1", "Ch 10.5", Some(10.5), "SOURCE_B"),
        Chapter::new("new-ch-11", "new-1", "Ch 11", Some(11.0), "SOURCE_B"),
    ];

    // Invalid same-id migration leaves old entry intact
    assert!(store.migrate_manga_source("old-1", &old, &target_chapters).is_err());
    assert!(store.is_favorite("old-1"));

    let report = store
        .migrate_manga_source("old-1", &target, &target_chapters)
        .unwrap();
    assert!(report.migrated_favorite);
    assert!(report.migrated_history);
    assert_eq!(report.total_old_read_chapters, 2);
    assert_eq!(report.mapped_read_chapters, 2);
    assert_eq!(report.mapped_progress_chapter_id.as_deref(), Some("new-ch-10-5"));

    // Old entry removed; new entry carries favourite, status, history, read chapters, and progress
    assert!(!store.is_favorite("old-1"));
    assert!(store.latest_progress("old-1").is_none());
    assert!(store.is_favorite("new-1"));
    assert_eq!(store.get_user_status("new-1").as_deref(), Some("READING"));
    let read_ids = store.read_chapter_ids("new-1");
    assert!(read_ids.contains("new-ch-1"));
    assert!(read_ids.contains("new-ch-10-5"));
    let prog = store.latest_progress("new-1").unwrap();
    assert_eq!(prog.chapter_id, "new-ch-10-5");
    assert_eq!(prog.page_index, 5);
    assert_eq!(store.list_history_entries()[0].last_read_at, Some(1_700_000_200_000));

    let _ = std::fs::remove_dir_all(&dir);
}
