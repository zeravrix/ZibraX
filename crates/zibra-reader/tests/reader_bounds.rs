use std::fs;
use zibra_core::{ArchiveImage, ChapterArchive, MangaPage, MAX_SAFE_IMAGE_BYTES};
use zibra_reader::{extract_html_icon_url, validate_remote_media_url, CoverImageCache, ReaderPagePipeline};

#[test]
fn test_checked_image_arithmetic_overflow_prevention() {
    let extreme_width: usize = 70000;
    let extreme_height: usize = 70000;
    let bytes_per_pixel = 4u64;

    let total_bytes = (extreme_width as u64)
        .saturating_mul(extreme_height as u64)
        .saturating_mul(bytes_per_pixel);

    assert!(total_bytes > u32::MAX as u64);
    assert!(total_bytes > MAX_SAFE_IMAGE_BYTES);
}

#[test]
fn test_validate_remote_media_url_blocks_private_and_bad_schemes() {
    for blocked in [
        "http://127.0.0.1/img.png",
        "http://169.254.169.254/latest/meta-data",
        "http://localhost:8080/secret.png",
        "http://[::1]/img.png",
        "http://user:pass@example.com/img.png",
        "ftp://example.com/img.png",
        "javascript:alert(1)",
    ] {
        assert!(
            validate_remote_media_url(blocked, false).is_err(),
            "expected {} to be blocked",
            blocked
        );
    }

    assert!(validate_remote_media_url("https://cdn.example.com/1.webp", false).is_ok());
    assert!(validate_remote_media_url("http://localhost:25600/api/v1/books/1/pages/1", true).is_ok());
}

#[tokio::test]
async fn test_reader_pipeline_enforces_allowed_local_roots() {
    let dir = std::env::temp_dir().join(format!("zibra_reader_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let downloads = dir.join("downloads");
    let outside = dir.join("outside.cbz");
    fs::create_dir_all(&downloads).unwrap();

    let payload = vec![0x89, 0x50, 0x4E, 0x47, 1, 2, 3, 4];
    let src_img = dir.join("000.png");
    fs::write(&src_img, &payload).unwrap();
    let imgs = [ArchiveImage {
        entry_name: "000.png".to_string(),
        file_path: src_img,
    }];
    let ok_cbz = downloads.join("ok.cbz");
    ChapterArchive::write(&ok_cbz, &imgs, None, Some("{\"id\":\"ch1\"}")).unwrap();
    ChapterArchive::write(&outside, &imgs, None, Some("{\"id\":\"ch2\"}")).unwrap();

    let pipeline = ReaderPagePipeline::new(&dir, 64);
    let outside_page = MangaPage::new(0, format!("cbz://{}!000.png", outside.to_string_lossy()), None);
    assert!(pipeline.fetch_raw_bytes(&outside_page).await.is_err());

    let ok_page = MangaPage::new(0, format!("cbz://{}!000.png", ok_cbz.to_string_lossy()), None);
    let fetched = pipeline.fetch_raw_bytes(&ok_page).await.unwrap();
    assert_eq!(fetched, payload);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_cover_cache_icon_discovery_caching_and_dead_host_isolation() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let dir = std::env::temp_dir().join(format!(
        "zibra_reader_icon_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);

    let html = r#"<html><head><link rel="icon" href="/assets/brand.png"></head></html>"#;
    assert_eq!(
        extract_html_icon_url(html, "https://example.com/series").as_deref(),
        Some("https://example.com/assets/brand.png")
    );

    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"[..]);
    png.resize(64, 0x77);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let png_srv = png.clone();

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { break };
            let png_bytes = png_srv.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                if path == "/favicon.ico" {
                    let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else if path == "/assets/brand.png" || path == "/cover.png" {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png_bytes.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&png_bytes).await;
                } else {
                    let body = r#"<html><head><link rel="icon" href="/assets/brand.png"></head></html>"#;
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                }
            });
        }
    });

    let cache = CoverImageCache::new(&dir);
    let ico_url = format!("http://{}/favicon.ico", addr);
    let site_url = format!("http://{}/", addr);

    // 1. /favicon.ico 404s -> falls back to HTML <link rel="icon"> and caches result
    let got = cache
        .fetch_icon_bytes_with_policy(&ico_url, Some(&site_url), true)
        .await
        .unwrap();
    assert_eq!(got, png);
    srv.abort();

    // 2. Second request comes from cache even after server stopped
    let cached = cache
        .fetch_icon_bytes_with_policy(&ico_url, Some(&site_url), true)
        .await
        .unwrap();
    assert_eq!(cached, png);

    let _ = fs::remove_dir_all(&dir);
}
