use zibra_sources::LiveSourceRegistry;

#[test]
fn test_live_source_registry_pure_rust_all_sources() {
    let registry = LiveSourceRegistry::new();
    let total = registry.all_sources().len();
    println!("Total pure Rust sources registered: {}", total);
    assert!(
        total >= 600,
        "LiveSourceRegistry must contain at least 600 pure Rust sources, got {}",
        total
    );

    // Verify key sources exist
    assert!(registry.get("MANGADEX").is_some(), "MangaDex must exist");
    assert!(registry.get("MANGASWAT").is_some(), "MangaSwat must exist");
    assert!(registry.get("AZORA").is_some(), "Azora must exist");
    assert!(registry.get("TEAMX").is_some(), "TeamX must exist");
    #[cfg(not(feature = "sfw-only"))]
    assert!(registry.get("TOONILY").is_some(), "Toonily must exist");
    #[cfg(feature = "sfw-only")]
    assert!(registry.get("TOONILY").is_none(), "Toonily must be absent in sfw-only");
    assert!(registry.get("ASURASCANS").is_some(), "AsuraScans must exist");
    assert!(
        registry.all_sources().iter().any(|s| s.id().starts_with("zibra:")),
        "Catalog sources must exist"
    );
}

#[cfg(feature = "sfw-only")]
#[test]
fn sfw_only_strips_all_nsfw_sources_and_pinned_defaults() {
    let registry = LiveSourceRegistry::new();
    assert!(registry.get("TOONILY").is_none());
    assert!(registry.get("ARABTOONS").is_none());
    assert!(registry.get("zibra:yonabar").is_none());
    assert!(registry.get("zibra:mangarosie").is_none());

    for src in registry.all_sources() {
        assert!(!src.is_nsfw(), "NSFW source leaked into sfw-only: {}", src.id());
        assert!(
            !zibra_core::is_nsfw_source_text(src.id(), src.name(), src.base_url()),
            "NSFW source text leaked into sfw-only: {} ({})",
            src.id(),
            src.base_url()
        );
    }

    for pinned in zibra_core::default_pinned_source_ids() {
        assert!(
            !zibra_core::is_nsfw_source_text(&pinned, &pinned, ""),
            "NSFW source in default_pinned_source_ids: {}",
            pinned
        );
        let src = registry.get(&pinned).expect("default pinned source must exist");
        assert!(!src.is_nsfw(), "default pinned source must be SFW: {}", pinned);
    }
}

#[test]
fn broken_catalog_sources_are_not_registered() {
    let registry = LiveSourceRegistry::new();
    assert!(registry.get("zibra:comic21").is_none(), "COMIC21 is flagged is_broken");
}

#[test]
fn source_icons_use_site_own_origin_not_google_proxy() {
    let registry = LiveSourceRegistry::new();
    let local = registry.get("LOCAL_FILES").unwrap();
    assert!(local.icon_url().is_empty(), "LOCAL_FILES should use fallback glyph");

    let md = registry.get("MANGADEX").unwrap();
    assert_eq!(md.icon_url(), "https://mangadex.org/favicon.ico");
    assert!(registry
        .all_sources()
        .iter()
        .all(|s| !s.icon_url().contains("google.com/s2/favicons")));
}

#[tokio::test]
#[ignore = "hits live internet endpoints"]
async fn live_part5_asura_and_dilar_smoke() {
    let reg = LiveSourceRegistry::new();

    let asura = reg.get("ASURASCANS").expect("ASURASCANS registered");
    let p1 = asura.latest(1).await.expect("Asura latest p1");
    let p2 = asura.latest(2).await.expect("Asura latest p2");
    assert!(!p1.items.is_empty(), "Asura p1 non-empty");
    assert!(!p2.items.is_empty(), "Asura p2 non-empty");
    assert_ne!(p1.items[0].id, p2.items[0].id, "Asura p1 and p2 must differ");
    let pop = asura.popular(1).await.expect("Asura popular");
    assert!(!pop.items.is_empty());
    let srch = asura.search(1, "overgeared").await.expect("Asura search");
    assert!(!srch.items.is_empty());
    let det = asura.details(&srch.items[0]).await.expect("Asura details");
    let chs = asura.chapters(&det).await.expect("Asura chapters");
    assert!(!chs.is_empty());
    let pgs = asura.pages(&chs[0]).await.expect("Asura pages");
    assert!(!pgs.is_empty());
    println!(
        "ASURA LIVE OK: p1={}, p2={}, pop={}, chs={}, pages={}",
        p1.items.len(),
        p2.items.len(),
        pop.items.len(),
        chs.len(),
        pgs.len()
    );

    let dilar = reg.get("DILAR").expect("DILAR registered");
    let dl = dilar.latest(1).await.expect("Dilar latest");
    assert!(!dl.items.is_empty());
    let d_chs = dilar.chapters(&dl.items[0]).await.expect("Dilar chapters");
    if let Some(ch) = d_chs.first() {
        match dilar.pages(ch).await {
            Ok(pages) => println!("DILAR LIVE PAGES OK: {}", pages.len()),
            Err(e) => println!("DILAR LIVE HANDLED CLEANLY: {}", e),
        }
    }
}
