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
    assert_eq!(settings.is_amoled, deserialized.is_amoled);
    assert_eq!(settings.language, deserialized.language);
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
    assert_eq!(lib.list_favorites()[0].status.as_deref(), Some("COMPLETED"));
    assert_eq!(lib.list_history()[0].status.as_deref(), Some("COMPLETED"));

    let mut ongoing = manga.clone();
    ongoing.status = Some("ONGOING".to_string());
    lib.record_history(&ongoing);
    assert_eq!(
        lib.list_history()[0].status.as_deref(),
        Some("COMPLETED"),
        "record_history must not overwrite user COMPLETED status"
    );

    lib.set_manga_status_with_manga(Some(&manga), "m-fav-1", "READING")
        .unwrap();
    assert_eq!(lib.list_history()[0].status.as_deref(), Some("READING"));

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
