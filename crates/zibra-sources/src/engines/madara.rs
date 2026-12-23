use crate::extractor::{
    apply_session_headers, extract_best_image_url, extract_chapter_pages, extract_element_upload_date,
    fetch_html_resilient, is_cloudflare_challenge, is_host_unavailable, paginate_chapters,
    parse_chapter_number, resolve_url, ChapterPageOutput, HostUnavailable,
};
use crate::{ChapterBatch, MangaPageResult, Source};
use async_trait::async_trait;
use scraper::{ElementRef, Html, Selector};
use std::collections::{HashMap, HashSet};
use once_cell::sync::Lazy;
use parking_lot::RwLock;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

const MAX_PROBE_DURATION: Duration = Duration::from_secs(12);

// Compiled once: parse_card runs for every card of every listing page.
static LINK_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href*='/manga/'], a[href*='/series/'], a[href*='/serie/'], a[href*='/comics/'], a[href*='/comic/'], a[href*='/webtoon/'], a[href*='/webtoons/'], a[href*='/manhwa/'], a[href*='/manhua/'], a[href*='/komik/'], a[href*='/titles/'], a[href*='/project/'], .post-title a, .entry-title a, .item-title a, h3 a, h4 a, h5 a, .thumb a, a").unwrap());
static TITLE_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(".post-title, .entry-title, .item-title, .data h3, .tt, h3, h4, h5").unwrap());
static IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("img").unwrap());
static LIST_CARD_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div.row.c-tabs-item__content, div.page-item-detail, .manga__item, .manga-item, .item-summary, .bsx, .listupd .bs, .box, .page-listing-item, .item-thumb, .col-6, .col-md-2, .col-sm-3, .col-xs-4, article").unwrap());
static LIST_DIRECT_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href*='/serie/'], a[href*='/series/'], a[href*='/manga/'], a[href*='/webtoon/'], a[href*='/comics/'], a[href*='/manhwa/']").unwrap());
static CH_LIST_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("li.wp-manga-chapter a, .chapter-item a, .listing-chapters_wrap a, #chapter-list a[href], .version-chap li a, #chapterlist li a, .eplister ul li a, .list-chapter a").unwrap());
static CH_DATE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("span.chapter-release-date, .chapter-release-date, .chapterdate, time, span.date").unwrap());
static DETAIL_TITLE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".post-title h1, .summary_content h1, h1.entry-title, h1").unwrap());
static DETAIL_IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".summary_image img, .profile-manga img, .item-thumb img, .post-thumb img, .featured-image img").unwrap());
static DETAIL_DESC_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".description-summary, .summary__content, .summary_content, .description").unwrap());
static DETAIL_GENRE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".genres-content a, .genres a, .mgen a").unwrap());
static HOLDER_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div[id^='manga-chapters-holder']").unwrap());

pub struct MadaraEngine {
    id: String,
    name: String,
    base_url: String,
    lang: String,
    rank: u32,
    tags: Vec<SourceTag>,
    client: reqwest::Client,
    list_path: Option<String>,
    working_list_path: Arc<RwLock<Option<String>>>,
}

impl MadaraEngine {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        base_url: impl Into<String>,
        lang: impl Into<String>,
        rank: u32,
        tags: Vec<SourceTag>,
        client: reqwest::Client,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            lang: lang.into(),
            rank,
            tags,
            client,
            list_path: None,
            working_list_path: Arc::new(RwLock::new(None)),
        }
    }

    pub fn with_list_path(mut self, path: impl Into<String>) -> Self {
        self.list_path = Some(path.into().trim_matches('/').to_string());
        self
    }

    async fn fetch_html(&self, url: &str) -> anyhow::Result<String> {
        fetch_html_resilient(&self.client, url, Some(&self.base_url)).await
    }

    fn parse_card(&self, card: ElementRef<'_>, page_url: &str) -> Option<Manga> {
        let is_anchor = card.value().name() == "a";
        let link_sel = &*LINK_SEL;
        
        let anchor = if is_anchor && card.value().attr("href").is_some() {
            card
        } else {
            card.select(link_sel).next()?
        };
        let href = anchor.value().attr("href")?;
        let url = resolve_url(page_url, href)?;
        let clean_path = url.trim_end_matches('/');
        if clean_path == self.base_url
            || clean_path.ends_with("/manga")
            || clean_path.ends_with("/series")
            || clean_path.ends_with("/webtoons")
            || clean_path.ends_with("/comics")
            || clean_path.ends_with("/manhwa")
            || clean_path.ends_with("/manhua")
            || clean_path.contains("/genre/")
            || clean_path.contains("/genres/")
            || clean_path.contains("/category/")
            || clean_path.contains("/tag/")
            || clean_path.contains("/author/")
            || clean_path.contains("/user/")
            || clean_path.contains("/bookmark")
            || clean_path.contains("/feed")
            || clean_path.contains("/page/")
            || clean_path.contains("/wp-content/")
            || clean_path.contains("/wp-admin/")
        {
            return None;
        }

        let title_sel = &*TITLE_SEL;
        let title = card
            .select(title_sel)
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| anchor.value().attr("title").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
            .unwrap_or_else(|| anchor.text().collect::<String>().trim().to_string());

        if title.is_empty() {
            return None;
        }

        let img_sel = &*IMG_SEL;
        let cover_url = card.select(img_sel).next().and_then(|img| extract_best_image_url(img, page_url));

        let mut manga = Manga::new(url, title, &self.id);
        manga.cover_url = cover_url;
        manga.enrich_manhwa_tags();
        Some(manga)
    }

    /// Cards from a listing page or an admin-ajax fragment.
    fn parse_listing(&self, html: &str, page_url: &str) -> Vec<Manga> {
        let card_sel = &*LIST_CARD_SEL;
        let direct_sel = &*LIST_DIRECT_SEL;
        let doc = Html::parse_document(html);
        let mut seen = HashSet::new();
        let mut found: Vec<Manga> = doc
            .select(&card_sel)
            .filter_map(|c| self.parse_card(c, page_url))
            .filter(|m| seen.insert(m.id.clone()))
            .collect();
        if found.is_empty() {
            found = doc
                .select(&direct_sel)
                .filter_map(|a| self.parse_card(a, page_url))
                .filter(|m| seen.insert(m.id.clone()))
                .collect();
        }
        found
    }

    /// Primary Madara listing route: POST admin-ajax.php `madara_load_more` (page is 0-based).
    async fn ajax_list(&self, page: u32, order: &str, query: Option<&str>) -> anyhow::Result<Option<Vec<Manga>>> {
        let p = page.max(1);
        let mut form: Vec<(&str, String)> = vec![
            ("action", "madara_load_more".into()),
            ("page", p.saturating_sub(1).to_string()),
            ("template", "madara-core/content/content-search".into()),
            ("vars[s]", query.unwrap_or("").trim().to_string()),
            ("vars[paged]", p.to_string()),
            ("vars[template]", "search".into()),
            ("vars[meta_query][0][relation]", "AND".into()),
            ("vars[meta_query][relation]", "AND".into()),
            ("vars[post_type]", "wp-manga".into()),
            ("vars[post_status]", "publish".into()),
            ("vars[manga_archives_item_layout]", "default".into()),
        ];
        match order {
            "views" => form.extend([("vars[meta_key]", "_wp_manga_views".into()), ("vars[orderby]", "meta_value_num".into()), ("vars[order]", "desc".into())]),
            "latest" => form.extend([("vars[meta_key]", "_latest_update".into()), ("vars[orderby]", "meta_value_num".into()), ("vars[order]", "desc".into())]),
            _ => form.push(("vars[orderby]", String::new())),
        }
        let url = format!("{}/wp-admin/admin-ajax.php", self.base_url);
        let req = apply_session_headers(self.client.post(&url), &url, false)
            .header("Referer", format!("{}/", self.base_url))
            .header("X-Requested-With", "XMLHttpRequest");
        let sent = req.form(&form).send().await;
        let resp = match sent {
            Ok(r) => r,
            Err(e) if e.is_connect() || e.is_timeout() => {
                return Err(HostUnavailable(format!("{url}: {e}")).into())
            }
            _ => return Ok(None),
        };
        let status = resp.status();
        let Ok(body) = resp.text().await else { return Ok(None) };
        if is_cloudflare_challenge(status.as_u16(), &body) {
            return Err(HostUnavailable(format!(
                "Cloudflare challenge on {} (HTTP {})",
                self.name, status
            ))
            .into());
        }
        if !status.is_success() {
            return Ok(None);
        }
        let found = self.parse_listing(&body, &url);
        Ok((!found.is_empty()).then_some(found))
    }

    fn sorted_archive_candidates(&self, page: u32, order: &str) -> Vec<String> {
        let p = page.max(1);
        let mut list = Vec::new();
        let remembered = self.working_list_path.read().clone();
        if let Some(ref wp) = remembered {
            let pat = if wp.is_empty() {
                if p > 1 {
                    format!("{}/page/{}/?m_orderby={}", self.base_url, p, order)
                } else {
                    format!("{}/?m_orderby={}", self.base_url, order)
                }
            } else if p > 1 {
                format!("{}/{}/page/{}/?m_orderby={}", self.base_url, wp, p, order)
            } else {
                format!("{}/{}/?m_orderby={}", self.base_url, wp, order)
            };
            list.push(pat);
        }
        if let Some(ref lp) = self.list_path {
            let u = if p > 1 {
                format!("{}/{}/page/{}/?m_orderby={}", self.base_url, lp, p, order)
            } else {
                format!("{}/{}/?m_orderby={}", self.base_url, lp, order)
            };
            if !list.contains(&u) {
                list.push(u);
            }
        }
        let bases = ["manga", "webtoons", "series", "comics", "manhwa"];
        if p > 1 {
            for b in bases {
                let u = format!("{}/{}/page/{}/?m_orderby={}", self.base_url, b, p, order);
                if !list.contains(&u) {
                    list.push(u);
                }
            }
            list.push(format!("{}/page/{}/?s=&post_type=wp-manga&m_orderby={}", self.base_url, p, order));
            list.push(format!("{}/page/{}/?m_orderby={}", self.base_url, p, order));
        } else {
            for b in bases {
                let u = format!("{}/{}/?m_orderby={}", self.base_url, b, order);
                if !list.contains(&u) {
                    list.push(u);
                }
            }
            list.push(format!("{}/?m_orderby={}", self.base_url, order));
        }
        list
    }

    fn record_working_path(&self, url: &str) {
        if let Some(rest) = url.strip_prefix(&self.base_url) {
            let path = rest.split('?').next().unwrap_or("").trim_matches('/');
            let base_seg = path.split('/').next().unwrap_or("");
            if base_seg != "page" {
                *self.working_list_path.write() = Some(base_seg.to_string());
            }
        }
    }

    async fn try_candidates(&self, candidates: Vec<String>) -> anyhow::Result<(Vec<Manga>, Option<anyhow::Error>)> {
        let mut last_err = None;
        let deadline = Instant::now() + MAX_PROBE_DURATION;
        for u in candidates {
            if Instant::now() >= deadline {
                if last_err.is_none() {
                    last_err = Some(anyhow::anyhow!("Probe timed out after {}s on {}", MAX_PROBE_DURATION.as_secs(), self.name));
                }
                break;
            }
            match self.fetch_html(&u).await {
                Ok(html) if html.len() > 200 => {
                    let found = self.parse_listing(&html, &u);
                    if !found.is_empty() {
                        self.record_working_path(&u);
                        return Ok((found, None));
                    }
                }
                Ok(_) => {}
                Err(e) if is_host_unavailable(&e) => return Err(e),
                Err(e) => last_err = Some(e),
            }
        }
        Ok((Vec::new(), last_err))
    }

    async fn fetch_archive(&self, page: u32, order: &str, query: Option<&str>) -> anyhow::Result<MangaPageResult> {
        let p = page.max(1);
        if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
            if let Some(items) = self.ajax_list(p, order, Some(q)).await? {
                return Ok(MangaPageResult { has_next_page: !items.is_empty(), items });
            }
            let enc = urlencoding::encode(q.trim());
            let mut candidates = vec![
                format!("{}/page/{}/?s={}&post_type=wp-manga", self.base_url, p, enc),
                format!("{}/?s={}&post_type=wp-manga&paged={}", self.base_url, enc, p),
                format!("{}/?s={}&page={}", self.base_url, enc, p),
            ];
            if p == 1 {
                candidates.push(format!("{}/?s={}", self.base_url, enc));
            }
            let (items, last_err) = self.try_candidates(candidates).await?;
            if items.is_empty() {
                if p > 1 && last_err.is_none() {
                    return Ok(MangaPageResult { items, has_next_page: false });
                }
                if let Some(e) = last_err {
                    return Err(e);
                }
                anyhow::bail!("0 titles matched selectors on {} (Site layout or endpoint changed)", self.name);
            }
            return Ok(MangaPageResult { has_next_page: !items.is_empty(), items });
        }

        // Try explicit m_orderby archive pages first so Madara sorts strictly by latest/views
        // instead of falling back to unindexed post dates in admin-ajax search templates.
        let (mut items, mut last_err) = self.try_candidates(self.sorted_archive_candidates(p, order)).await?;

        if items.is_empty() {
            if let Some(ajax_items) = self.ajax_list(p, order, None).await? {
                return Ok(MangaPageResult { has_next_page: !ajax_items.is_empty(), items: ajax_items });
            }
        }

        if items.is_empty() && p == 1 {
            let mut fallback = vec![format!("{}/", self.base_url)];
            if let Some(ref lp) = self.list_path {
                fallback.push(format!("{}/{}/", self.base_url, lp));
            }
            fallback.extend([
                format!("{}/webtoons/", self.base_url),
                format!("{}/manga/", self.base_url),
                format!("{}/series/", self.base_url),
                format!("{}/comics/", self.base_url),
                format!("{}/manhwa/", self.base_url),
            ]);
            let (fb_items, fb_err) = self.try_candidates(fallback).await?;
            items = fb_items;
            if last_err.is_none() {
                last_err = fb_err;
            }
        }

        if items.is_empty() {
            if p > 1 && last_err.is_none() {
                return Ok(MangaPageResult { items, has_next_page: false });
            }
            if let Some(e) = last_err {
                return Err(e);
            }
            anyhow::bail!("0 titles matched selectors on {} (Site layout or endpoint changed)", self.name);
        }

        Ok(MangaPageResult {
            has_next_page: !items.is_empty(),
            items,
        })
    }

    fn parse_chapters_from_html(&self, html: &str, manga_id: &str) -> Vec<Chapter> {
        let doc = Html::parse_document(html);
        let ch_sel = &*CH_LIST_SEL;
        let mut list = Vec::new();
        let mut seen = HashSet::new();

        for link in doc.select(&ch_sel) {
            if let Some(href) = link.value().attr("href") {
                let h_trim = href.trim();
                if h_trim.is_empty() || h_trim.starts_with('#') || h_trim.to_ascii_lowercase().starts_with("javascript:") {
                    continue;
                }
                if let Some(full_url) = resolve_url(manga_id, h_trim) {
                    let clean_url = full_url.split("?style=paged").next().unwrap_or(&full_url).to_string();
                    if clean_url.trim_end_matches('/') == manga_id.trim_end_matches('/') || !seen.insert(clean_url.clone()) {
                        continue;
                    }
                    let title = link.text().collect::<String>().trim().to_string();
                    let label = if title.is_empty() { "Chapter".to_string() } else { title };
                    let num = parse_chapter_number(&label);
                    let mut ch = Chapter::new(clean_url, manga_id.to_string(), label, num, &self.id);
                    ch.upload_date = extract_element_upload_date(link, &CH_DATE_SEL);
                    list.push(ch);
                }
            }
        }
        list
    }

    fn merge_chapters_unique(primary: Vec<Chapter>, secondary: Vec<Chapter>) -> Vec<Chapter> {
        let mut out = Vec::with_capacity(primary.len() + secondary.len());
        let mut seen = HashSet::new();
        for ch in primary.into_iter().chain(secondary.into_iter()) {
            if seen.insert(ch.id.clone()) {
                out.push(ch);
            }
        }
        out
    }

    async fn post_chapter_ajax(
        &self,
        url: &str,
        referer: &str,
        body: Option<&str>,
    ) -> anyhow::Result<String> {
        let mut req = apply_session_headers(self.client.post(url), url, false)
            .header("Referer", referer)
            .header("X-Requested-With", "XMLHttpRequest");
        if let Some(form) = body {
            req = req
                .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
                .body(form.to_string());
        }
        let resp = req.send().await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if is_cloudflare_challenge(status.as_u16(), &text) {
            return Err(HostUnavailable(format!(
                "Cloudflare challenge on {} chapters (HTTP {})",
                self.name, status
            ))
            .into());
        }
        if !status.is_success() {
            anyhow::bail!("HTTP {} on {} chapters", status, self.name);
        }
        Ok(text)
    }

    async fn fetch_ajax_chapters_streamed(
        &self,
        manga_id: &str,
        html: &str,
        on_chunk: &(dyn Fn(Vec<Chapter>) + Send + Sync),
    ) -> anyhow::Result<ChapterBatch> {
        let base_ajax = format!("{}/ajax/chapters/", manga_id.trim_end_matches('/'));
        let mut incomplete = false;
        let ajax_res = paginate_chapters(
            base_ajax.clone(),
            25,
            std::time::Duration::ZERO,
            |_, url| async move { self.post_chapter_ajax(&url, manga_id, None).await },
            |page_idx, _, xhr_html| ChapterPageOutput {
                chapters: self.parse_chapters_from_html(xhr_html, manga_id),
                next_target: Some(format!("{}?page={}", base_ajax, page_idx + 2)),
            },
            on_chunk,
        )
        .await;

        if let Ok(res) = ajax_res {
            incomplete = res.incomplete;
            if !res.chapters.is_empty() {
                return Ok(ChapterBatch {
                    chapters: res.chapters,
                    incomplete,
                });
            }
        }

        let holder_id = {
            let doc = Html::parse_document(html);
            doc.select(&HOLDER_SEL)
                .next()
                .and_then(|el| el.value().attr("data-id"))
                .map(String::from)
        };
        if let Some(data_id) = holder_id {
            let admin_ajax = format!("{}/wp-admin/admin-ajax.php", self.base_url);
            let body = format!("action=manga_get_chapters&manga={}", urlencoding::encode(&data_id));
            let xhr_html = self.post_chapter_ajax(&admin_ajax, manga_id, Some(&body)).await?;
            let chs = self.parse_chapters_from_html(&xhr_html, manga_id);
            if !chs.is_empty() {
                on_chunk(chs.clone());
            }
            return Ok(ChapterBatch {
                chapters: chs,
                incomplete: false,
            });
        }
        Ok(ChapterBatch {
            chapters: Vec::new(),
            incomplete,
        })
    }
}

#[async_trait]
impl Source for MadaraEngine {
    fn id(&self) -> &str { &self.id }
    fn name(&self) -> &str { &self.name }
    fn language(&self) -> &str { &self.lang }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { self.rank }
    fn tags(&self) -> &[SourceTag] { &self.tags }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_archive(page, "views", None).await
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_archive(page, "latest", None).await
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        self.fetch_archive(page, "latest", Some(query)).await
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let html = self.fetch_html(&manga.id).await?;
        let doc = Html::parse_document(&html);
        let title_sel = &*DETAIL_TITLE_SEL;
        let img_sel = &*DETAIL_IMG_SEL;
        let desc_sel = &*DETAIL_DESC_SEL;
        let genre_sel = &*DETAIL_GENRE_SEL;

        let title = doc
            .select(&title_sel)
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| manga.title.clone());

        let cover = doc
            .select(&img_sel)
            .next()
            .and_then(|img| extract_best_image_url(img, &manga.id))
            .filter(|c| !c.is_empty() && !c.to_lowercase().contains("logo") && !c.to_lowercase().contains("favicon"))
            .or_else(|| manga.cover_url.clone());

        let description = doc
            .select(&desc_sel)
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .unwrap_or_else(|| manga.description.clone());

        let genres: Vec<String> = doc
            .select(&genre_sel)
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let mut updated = manga.clone();
        updated.title = title;
        updated.cover_url = cover;
        updated.description = description;
        if !genres.is_empty() {
            updated.genres = genres;
        }
        updated.enrich_manhwa_tags();
        Ok(updated)
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        self.chapters_streamed(manga, &|_| {})
            .await
            .map(|b| b.chapters)
    }

    async fn chapters_streamed(
        &self,
        manga: &Manga,
        on_chunk: &(dyn Fn(Vec<Chapter>) + Send + Sync),
    ) -> anyhow::Result<ChapterBatch> {
        let html = self.fetch_html(&manga.id).await?;
        let html_chapters = self.parse_chapters_from_html(&html, &manga.id);
        let has_holder = Html::parse_document(&html).select(&HOLDER_SEL).next().is_some();

        let emitted = parking_lot::Mutex::new(HashSet::<String>::new());
        let emit_unique = |batch: Vec<Chapter>| {
            let mut guard = emitted.lock();
            let fresh: Vec<Chapter> = batch
                .into_iter()
                .filter(|ch| guard.insert(ch.id.clone()))
                .collect();
            drop(guard);
            if !fresh.is_empty() {
                on_chunk(fresh);
            }
        };

        if !html_chapters.is_empty() {
            emit_unique(html_chapters.clone());
        }

        // Fetch AJAX even when HTML shows a truncated subset (commonly ~37 preview rows).
        if html_chapters.is_empty() || html_chapters.len() <= 50 || has_holder {
            if let Ok(ajax_batch) = self
                .fetch_ajax_chapters_streamed(&manga.id, &html, &emit_unique)
                .await
            {
                if !ajax_batch.chapters.is_empty() {
                    let merged = if ajax_batch.chapters.len() > html_chapters.len() {
                        Self::merge_chapters_unique(ajax_batch.chapters, html_chapters)
                    } else {
                        Self::merge_chapters_unique(html_chapters, ajax_batch.chapters)
                    };
                    return Ok(ChapterBatch {
                        chapters: merged,
                        incomplete: ajax_batch.incomplete,
                    });
                }
            }
        }

        Ok(ChapterBatch {
            chapters: html_chapters,
            incomplete: false,
        })
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let list_url = if chapter.id.contains("?style=") {
            chapter.id.clone()
        } else {
            format!("{}?style=list", chapter.id.trim_end_matches('/'))
        };
        let html = match self.fetch_html(&list_url).await {
            Ok(h) => h,
            Err(_) => self.fetch_html(&chapter.id).await?,
        };
        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), format!("{}/", self.base_url));
        Ok(extract_chapter_pages(
            &html,
            &chapter.id,
            "div.wp-manga-chapter-img img, .reading-content img, .page-break img, .chapter_image img, img.wp-manga-chapter-img",
            &headers,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAGMENT: &str = r#"<div class="page-item-detail"><div class="item-thumb"><a href="https://x.test/manga/solo-leveling/" title="Solo Leveling"><img data-src="https://x.test/c.jpg"></a></div><div class="item-summary"><h3 class="h5"><a href="https://x.test/manga/solo-leveling/">Solo Leveling</a></h3></div></div>
    <div class="page-item-detail"><a href="https://x.test/manga/tower/"><img src="https://x.test/t.jpg"></a><h3><a href="https://x.test/manga/tower/">Tower</a></h3></div>"#;

    #[tokio::test]
    async fn dead_host_fails_fast_instead_of_walking_every_path() {
        let e = MadaraEngine::new("T", "T", "http://127.0.0.1:1", "en", 1, vec![], reqwest::Client::new());
        let t = std::time::Instant::now();
        let err = e.popular(1).await.unwrap_err();
        assert!(crate::extractor::is_host_unavailable(&err), "{err}");
        // Windows loopback SYN backoff (~2s * 2 attempts = ~4s) vs ~32s walking all paths.
        assert!(t.elapsed().as_secs() < 10, "elapsed {:?}", t.elapsed());
    }

    #[test]
    fn parses_admin_ajax_fragment() {
        let e = MadaraEngine::new("T", "T", "https://x.test", "en", 1, vec![], reqwest::Client::new());
        let items = e.parse_listing(FRAGMENT, "https://x.test/wp-admin/admin-ajax.php");
        let titles: Vec<_> = items.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles, ["Solo Leveling", "Tower"]);
        assert_eq!(items[0].id, "https://x.test/manga/solo-leveling/");
    }

    #[test]
    fn sorted_archive_candidates_prioritize_m_orderby() {
        let e = MadaraEngine::new("T", "T", "https://x.test", "en", 1, vec![], reqwest::Client::new())
            .with_list_path("webtoon");
        let latest = e.sorted_archive_candidates(1, "latest");
        assert_eq!(latest[0], "https://x.test/webtoon/?m_orderby=latest");
        assert!(latest.iter().all(|u| u.contains("m_orderby=latest")));

        let popular = e.sorted_archive_candidates(2, "views");
        assert_eq!(popular[0], "https://x.test/webtoon/page/2/?m_orderby=views");
        assert!(popular.iter().all(|u| u.contains("m_orderby=views")));
    }

    #[test]
    fn merge_chapters_unique_keeps_all_beyond_37_preview() {
        let preview: Vec<_> = (1..=37)
            .rev()
            .map(|n| Chapter::new(format!("https://x.test/m/ch-{n}/"), "https://x.test/m/", format!("Ch {n}"), Some(n as f32), "T"))
            .collect();
        let full_ajax: Vec<_> = (1..=120)
            .rev()
            .map(|n| Chapter::new(format!("https://x.test/m/ch-{n}/"), "https://x.test/m/", format!("Ch {n}"), Some(n as f32), "T"))
            .collect();
        let merged = MadaraEngine::merge_chapters_unique(full_ajax, preview);
        assert_eq!(merged.len(), 120);
        assert_eq!(merged.first().unwrap().number, Some(120.0));
        assert_eq!(merged.last().unwrap().number, Some(1.0));
    }

    #[test]
    fn remembers_working_list_path_for_next_requests() {
        let src = MadaraEngine::new("M", "Madara", "https://madara.test", "en", 1, vec![], reqwest::Client::new());
        src.record_working_path("https://madara.test/webtoons/?m_orderby=latest");
        let cands = src.sorted_archive_candidates(2, "latest");
        assert_eq!(cands[0], "https://madara.test/webtoons/page/2/?m_orderby=latest");
    }

    #[tokio::test]
    async fn madara_ajax_streams_and_marks_incomplete_after_retry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let p2_hits = Arc::new(AtomicUsize::new(0));
        let p2_hits_srv = p2_hits.clone();

        let srv = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let p2_hits_req = p2_hits_srv.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, body) = if path.contains("ajax/chapters") && path.contains("page=2") {
                        p2_hits_req.fetch_add(1, Ordering::SeqCst);
                        ("500 Internal Server Error", "err".to_string())
                    } else if path.contains("ajax/chapters") {
                        (
                            "200 OK",
                            format!(
                                r#"<ul><li class="wp-manga-chapter"><a href="http://{addr}/manga/x/ch-2/">Chapter 2</a></li></ul>"#
                            ),
                        )
                    } else {
                        (
                            "200 OK",
                            "<html><head><title>Manga Series</title></head><body><div class=\"post-title\"><h1>Test Manga</h1></div><div id=\"manga-chapters-holder\" data-id=\"99\"></div></body></html>"
                                .to_string(),
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 {}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let e = MadaraEngine::new(
            "T",
            "T",
            format!("http://{}", addr),
            "en",
            1,
            vec![],
            reqwest::Client::new(),
        );
        let manga = Manga::new(format!("http://{}/manga/x/", addr), "Test", "T");
        let chunks = Arc::new(parking_lot::Mutex::new(Vec::<usize>::new()));
        let chunks_cb = chunks.clone();
        let batch = e
            .chapters_streamed(&manga, &move |c| chunks_cb.lock().push(c.len()))
            .await
            .unwrap();

        assert_eq!(batch.chapters.len(), 1);
        assert!(batch.incomplete);
        assert_eq!(p2_hits.load(Ordering::SeqCst), 2);
        assert_eq!(*chunks.lock(), vec![1]);
        srv.abort();
    }
}
