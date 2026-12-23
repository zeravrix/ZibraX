use crate::extractor::{
    extract_best_image_url, extract_chapter_pages, extract_element_upload_date,
    fetch_html_resilient, is_host_unavailable, paginate_chapters, parse_chapter_number,
    resolve_url, ChapterPageOutput,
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

// Compiled once: parse_generic_card runs per card (and per anchor inside it).
static A_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href]").unwrap());
static IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("img").unwrap());
static TITLE_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(".post-title, .entry-title, .item-title, .tt, h1, h2, h3, h4, .title a").unwrap());
static LIST_CARD_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".page-item-detail, .manga-item, .item-summary, .row.c-tabs-item__content, .bs .bsx, .listupd .bsx, .utao .uta, article, .manga-card, .box, .content-genres-item, .list-truyen-item-wrap, .story_item, .truyen-list .list-truyen-item-wrap, .comics-grid .comic-card, .items .item, .list .group, .list .element, .media, .thumb-item-flow").unwrap());
static LIST_LINK_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href*='/manga/'], a[href*='/series/'], a[href*='/serie/'], a[href*='/comic/'], a[href*='/comics/'], a[href*='/webtoon/'], a[href*='/manhwa/'], a[href*='/komik/'], a[href*='/read/'], a[href*='/story/'], a[href*='/truyen/'], .list .group .title a, .list .element .title a").unwrap());
static DETAIL_TITLE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("h1, .entry-title, .post-title, .story-info-right h1").unwrap());
static DETAIL_DESC_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".description-summary, .summary__content, .entry-content[itemprop=description], .description, #noidungm, .panel-story-info-description, .post-content").unwrap());
static DETAIL_IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".summary_image img, .thumb img, .info-image img, .manga-thumb img, .cover img, .poster img").unwrap());
static DETAIL_GENRE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".genres-content a, .mgen a, a[href*='genre'], .genre a").unwrap());
static CH_CONTAINER_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".chapter-item a, .wp-manga-chapter a, .listing-chapters_wrap a, #chapterlist li a, .eplister ul li a, .row-content-chapter a, .chapter-list a, #nt_listchapter a, .list-chapter a, ul.chapters a, .list-chapters a, .list .element .title a, a.chapter-name").unwrap());
static CH_LINK_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href*='/chapter'], a[href*='/episode'], a[href*='/chapitre'], a[href*='/ch-'], a[href*='/read/']").unwrap());
static CH_DATE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("span.chapter-release-date, .chapterdate, time, .chapter-time, span.date, .date, .published").unwrap());
static NEXT_PAGE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[rel='next'], .pagination a.next, a.next.page-numbers, .wp-pagenavi a.nextpostslink").unwrap());

pub struct GenericHtmlEngine {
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

impl GenericHtmlEngine {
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

    fn parse_generic_card(&self, card: ElementRef<'_>, page_url: &str) -> Option<Manga> {
        let is_anchor = card.value().name() == "a";
        let link = if is_anchor && card.value().attr("href").is_some() {
            Some(card)
        } else {
            let a_sel = &*A_SEL;
            let mut best_anchor = None;
            let mut best_score = -1i32;

            for candidate in card.select(a_sel) {
                let Some(href) = candidate.value().attr("href") else { continue };
                let lower = href.to_ascii_lowercase();
                if lower.contains("javascript:") || lower.contains('#') {
                    continue;
                }
                let mut score = 0;
                if candidate.select(&IMG_SEL).next().is_some() {
                    score += 5;
                }
                if lower.contains("/manga/")
                    || lower.contains("/series/")
                    || lower.contains("/serie/")
                    || lower.contains("/title/")
                    || lower.contains("/comic/")
                    || lower.contains("/comics/")
                    || lower.contains("/webtoon/")
                    || lower.contains("/webtoons/")
                    || lower.contains("/manhwa/")
                    || lower.contains("/komik/")
                {
                    score += 4;
                }
                if !lower.contains("chapter")
                    && !lower.contains("episode")
                    && !lower.contains("genre")
                    && !lower.contains("tag")
                    && !lower.contains("login")
                {
                    score += 2;
                }
                if score > best_score {
                    best_score = score;
                    best_anchor = Some(candidate);
                }
            }
            best_anchor
        }?;

        let href = link.value().attr("href")?;
        let url = resolve_url(page_url, href)?;
        if !url.starts_with("http")
            || url.trim_end_matches('/') == self.base_url
            || url.contains("/genre/")
            || url.contains("/tag/")
            || url.contains("/login")
            || url.contains("/search")
        {
            return None;
        }

        let title_sel = &*TITLE_SEL;
        let title = card
            .select(title_sel)
            .next()
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| link.value().attr("title").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
            .or_else(|| {
                let t = link.text().collect::<String>().trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            })
            .unwrap_or_else(|| {
                url.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("Manga")
                    .replace(['-', '_'], " ")
            });

        if title.is_empty() {
            return None;
        }

        let cover_url = card
            .select(&IMG_SEL)
            .next()
            .and_then(|img| extract_best_image_url(img, page_url));

        let mut manga = Manga::new(url, title, &self.id);
        manga.cover_url = cover_url;
        manga.enrich_manhwa_tags();
        Some(manga)
    }

    fn list_candidates(&self, page: u32, query: Option<&str>, latest: bool) -> Vec<String> {
        let p = page.max(1);
        let mut candidates = Vec::new();
        if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
            let enc = urlencoding::encode(q.trim());
            candidates.extend([
                format!("{}/?s={}&post_type=wp-manga&page={}", self.base_url, enc, p),
                format!("{}/?s={}&page={}", self.base_url, enc, p),
                format!("{}/search?q={}&page={}", self.base_url, enc, p),
                format!("{}/search?keyword={}&page={}", self.base_url, enc, p),
                format!("{}/tim-truyen?keyword={}&page={}", self.base_url, enc, p),
            ]);
            if p <= 1 {
                candidates.push(format!("{}/search/story/{}", self.base_url, enc));
            }
            return candidates;
        }

        let (order_val, m_order_val) = if latest {
            ("update", "latest")
        } else {
            ("popular", "views")
        };

        if let Some(ref lp) = self.list_path {
            if p <= 1 {
                candidates.extend([
                    format!("{}/{}/?order={}", self.base_url, lp, order_val),
                    format!("{}/{}/?m_orderby={}", self.base_url, lp, m_order_val),
                ]);
            } else {
                candidates.extend([
                    format!("{}/{}/?page={}&order={}", self.base_url, lp, p, order_val),
                    format!("{}/{}/page/{}/?m_orderby={}", self.base_url, lp, p, m_order_val),
                ]);
            }
        }

        if latest {
            if p <= 1 {
                candidates.extend([
                    format!("{}/manga/?order=update", self.base_url),
                    format!("{}/manga/?m_orderby=latest", self.base_url),
                    format!("{}/latest-manga", self.base_url),
                    format!("{}/latest/", self.base_url),
                    self.base_url.clone(),
                ]);
            } else {
                candidates.extend([
                    format!("{}/manga/?page={}&order=update", self.base_url, p),
                    format!("{}/manga/page/{}/?m_orderby=latest", self.base_url, p),
                    format!("{}/latest-manga?page={}", self.base_url, p),
                    format!("{}/latest/{}/", self.base_url, p),
                    format!("{}/page/{}/", self.base_url, p),
                ]);
            }
        } else if p <= 1 {
            candidates.extend([
                format!("{}/manga/?order=popular", self.base_url),
                format!("{}/manga/?m_orderby=views", self.base_url),
                format!("{}/popular-manga", self.base_url),
            ]);
        } else {
            candidates.extend([
                format!("{}/manga/?page={}&order=popular", self.base_url, p),
                format!("{}/manga/page/{}/?m_orderby=views", self.base_url, p),
                format!("{}/popular-manga?page={}", self.base_url, p),
            ]);
        }

        // Unsorted base paths strictly last, only after explicit sort queries fail.
        if let Some(ref lp) = self.list_path {
            if p <= 1 {
                candidates.push(format!("{}/{}/", self.base_url, lp));
                candidates.push(format!("{}/{}", self.base_url, lp));
            } else {
                candidates.push(format!("{}/{}/page/{}/", self.base_url, lp, p));
                candidates.push(format!("{}/{}?page={}", self.base_url, lp, p));
            }
        }
        if p <= 1 {
            candidates.extend([
                format!("{}/comics/", self.base_url),
                format!("{}/manga/", self.base_url),
                format!("{}/series/", self.base_url),
                format!("{}/directory/", self.base_url),
                format!("{}/manga-list", self.base_url),
                self.base_url.clone(),
            ]);
        } else {
            candidates.extend([
                format!("{}/directory/{}/", self.base_url, p),
                format!("{}/manga-list?page={}", self.base_url, p),
                format!("{}/comics/page/{}/", self.base_url, p),
                format!("{}/series/?page={}", self.base_url, p),
                format!("{}/page/{}/", self.base_url, p),
            ]);
        }
        candidates
    }

    async fn fetch_list_page(&self, page: u32, query: Option<&str>, latest: bool) -> anyhow::Result<MangaPageResult> {
        let p = page.max(1);
        let mut candidates = self.list_candidates(p, query, latest);
        if query.is_none() {
            if let Some(ref wp) = *self.working_list_path.read() {
                let prioritized = if wp.is_empty() {
                    if p <= 1 {
                        self.base_url.clone()
                    } else {
                        format!("{}/page/{}/", self.base_url, p)
                    }
                } else if p <= 1 {
                    format!("{}/{}/", self.base_url, wp)
                } else {
                    format!("{}/{}/page/{}/", self.base_url, wp, p)
                };
                candidates.retain(|c| c != &prioritized);
                candidates.insert(0, prioritized);
            }
        }

        let card_sel = &*LIST_CARD_SEL;
        let link_sel = &*LIST_LINK_SEL;

        let mut items = Vec::new();
        let mut seen = HashSet::new();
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
                    let doc = Html::parse_document(&html);
                    let mut found = Vec::new();

                    for card in doc.select(card_sel) {
                        if let Some(m) = self.parse_generic_card(card, &u) {
                            if seen.insert(m.id.clone()) {
                                found.push(m);
                            }
                        }
                    }

                    if found.is_empty() {
                        for link in doc.select(link_sel) {
                            if let Some(m) = self.parse_generic_card(link, &u) {
                                if seen.insert(m.id.clone()) {
                                    found.push(m);
                                }
                            }
                        }
                    }

                    if !found.is_empty() {
                        if query.is_none() {
                            if let Some(rest) = u.strip_prefix(&self.base_url) {
                                let path = rest.split('?').next().unwrap_or("").trim_matches('/');
                                let seg = path.split('/').next().unwrap_or("");
                                if seg != "page" {
                                    *self.working_list_path.write() = Some(seg.to_string());
                                }
                            }
                        }
                        items = found;
                        break;
                    }
                }
                Ok(_) => {}
                Err(e) if is_host_unavailable(&e) => return Err(e),
                Err(e) => last_err = Some(e),
            }
        }

        if items.is_empty() {
            if let Some(e) = last_err {
                return Err(e);
            }
            if p <= 1 {
                anyhow::bail!("0 titles matched selectors on {} (Site layout or endpoint changed)", self.name);
            }
        }

        Ok(MangaPageResult {
            has_next_page: !items.is_empty(),
            items,
        })
    }
}

#[async_trait]
impl Source for GenericHtmlEngine {
    fn id(&self) -> &str { &self.id }
    fn name(&self) -> &str { &self.name }
    fn language(&self) -> &str { &self.lang }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { self.rank }
    fn tags(&self) -> &[SourceTag] { &self.tags }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_list_page(page, None, false).await
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_list_page(page, None, true).await
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        self.fetch_list_page(page, Some(query), false).await
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let html = self.fetch_html(&manga.id).await?;
        let doc = Html::parse_document(&html);
        let title_sel = &*DETAIL_TITLE_SEL;
        let desc_sel = &*DETAIL_DESC_SEL;
        let img_sel = &*DETAIL_IMG_SEL;
        let genre_sel = &*DETAIL_GENRE_SEL;

        let mut updated = manga.clone();
        if let Some(t) = doc.select(&title_sel).next() {
            let txt = t.text().collect::<String>().trim().to_string();
            if !txt.is_empty() {
                updated.title = txt;
            }
        }
        if let Some(d) = doc.select(&desc_sel).next() {
            let txt = d.text().collect::<String>().trim().to_string();
            if !txt.is_empty() {
                updated.description = txt;
            }
        }
        if let Some(img) = doc.select(&img_sel).next() {
            if let Some(cov) = extract_best_image_url(img, &manga.id) {
                if !cov.is_empty() && !cov.to_lowercase().contains("logo") && !cov.to_lowercase().contains("favicon") {
                    updated.cover_url = Some(cov);
                }
            }
        }
        let genres: Vec<String> = doc
            .select(&genre_sel)
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !genres.is_empty() {
            updated.genres = genres;
        }
        updated.enrich_manhwa_tags();
        Ok(updated)
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        self.chapters_streamed(manga, &|_| {})
            .await
            .map(|batch| batch.chapters)
    }

    async fn chapters_streamed(
        &self,
        manga: &Manga,
        on_chunk: &(dyn Fn(Vec<Chapter>) + Send + Sync),
    ) -> anyhow::Result<ChapterBatch> {
        let manga_id = manga.id.clone();
        let res = paginate_chapters(
            manga_id.clone(),
            100,
            std::time::Duration::ZERO,
            |_, url| async move { self.fetch_html(&url).await },
            |_, page_url, html| {
                let doc = Html::parse_document(html);
                let mut links: Vec<_> = doc.select(&CH_CONTAINER_SEL).collect();
                if links.is_empty() {
                    links = doc.select(&CH_LINK_SEL).collect();
                }
                let mut chapters = Vec::new();
                let mut seen = HashSet::new();

                for link in links {
                    let Some(href) = link.value().attr("href") else { continue };
                    let Some(full_url) = resolve_url(page_url, href) else { continue };
                    if full_url == manga_id || !seen.insert(full_url.clone()) {
                        continue;
                    }
                    let title = link.text().collect::<String>().trim().to_string();
                    let label = if title.is_empty() {
                        full_url
                            .trim_end_matches('/')
                            .rsplit('/')
                            .next()
                            .unwrap_or("Chapter")
                            .to_string()
                    } else {
                        title
                    };
                    let num = parse_chapter_number(&label);
                    let mut ch = Chapter::new(full_url, manga_id.clone(), label, num, &self.id);
                    ch.upload_date = extract_element_upload_date(link, &CH_DATE_SEL);
                    chapters.push(ch);
                }

                let next_target = doc
                    .select(&NEXT_PAGE_SEL)
                    .next()
                    .and_then(|a| a.value().attr("href"))
                    .and_then(|href| resolve_url(page_url, href));

                ChapterPageOutput {
                    chapters,
                    next_target,
                }
            },
            on_chunk,
        )
        .await?;
        Ok(ChapterBatch {
            chapters: res.chapters,
            incomplete: res.incomplete,
        })
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let html = self.fetch_html(&chapter.id).await?;
        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), chapter.id.clone());
        Ok(extract_chapter_pages(
            &html,
            &chapter.id,
            ".reading-content img, .page-break img, #readerarea img, .container-chapter-reader img, .vung-doc img, .chapter-image img, .reader-page img",
            &headers,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_candidates_respect_latest_and_popular_with_list_path() {
        let e = GenericHtmlEngine::new("T", "T", "https://x.test", "en", 1, vec![], reqwest::Client::new())
            .with_list_path("comics");
        let latest = e.list_candidates(1, None, true);
        let popular = e.list_candidates(1, None, false);
        assert_eq!(latest[0], "https://x.test/comics/?order=update");
        assert_eq!(popular[0], "https://x.test/comics/?order=popular");
        let unsorted = latest.iter().position(|u| u == "https://x.test/comics/").unwrap();
        assert!(unsorted > 2);
    }

    #[tokio::test]
    async fn generic_html_streams_page1_and_marks_incomplete_after_retry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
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
                    let (status, body) = if path.contains("page=2") {
                        p2_hits_req.fetch_add(1, Ordering::SeqCst);
                        ("500 Internal Server Error", "err".to_string())
                    } else {
                        (
                            "200 OK",
                            format!(
                                r#"<html><body>
                                    <ul class="list-chapter"><li><a href="http://{addr}/ch/10">Chapter 10</a></li></ul>
                                    <a rel="next" href="http://{addr}/manga/x?page=2">Next</a>
                                </body></html>"#
                            ),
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

        let e = GenericHtmlEngine::new(
            "T",
            "T",
            format!("http://{}", addr),
            "en",
            1,
            vec![],
            reqwest::Client::new(),
        );
        let manga = Manga::new(format!("http://{}/manga/x", addr), "Test", "T");
        let chunks = Arc::new(Mutex::new(Vec::<usize>::new()));
        let chunks_cb = chunks.clone();
        let batch = e
            .chapters_streamed(&manga, &move |c| {
                chunks_cb.lock().unwrap().push(c.len());
            })
            .await
            .unwrap();

        assert_eq!(batch.chapters.len(), 1);
        assert!(batch.incomplete, "failed page 2 after retry must set incomplete");
        assert_eq!(p2_hits.load(Ordering::SeqCst), 2, "must retry failed page 2 once");
        assert_eq!(*chunks.lock().unwrap(), vec![1]);
        srv.abort();
    }
}
