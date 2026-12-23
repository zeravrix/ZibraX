use crate::extractor::{
    extract_best_image_url, extract_chapter_pages, extract_element_upload_date,
    fetch_html_resilient, paginate_chapters, parse_chapter_number, resolve_url, ChapterPageOutput,
};
use crate::{ChapterBatch, MangaPageResult, Source};
use async_trait::async_trait;
use once_cell::sync::Lazy;
use scraper::{Html, Selector};
use std::collections::{HashMap, HashSet};
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

static A_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[href]").unwrap());
static IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("img").unwrap());
static TITLE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".tt, h3, h4, .post-title").unwrap());
static DETAIL_TITLE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div.author-info-title h1, h1").unwrap());
static DETAIL_DESC_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div.review-content").unwrap());
static DETAIL_IMG_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div.text-right img, .poster img, .series-thumb img").unwrap());
static CH_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("div.chapter-card, .eplister ul li").unwrap());
static CH_DATE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("span.chapter-release-date, .chapterdate, time, span.date, .tx-date, .epl-date, small").unwrap());
static NEXT_PAGE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse("a[rel='next'], .pagination a[rel='next']").unwrap());
static PAGINATION_PAGE_SEL: Lazy<Selector> = Lazy::new(|| Selector::parse(".pagination a[href*='page=']").unwrap());

pub struct TeamXSource {
    client: reqwest::Client,
    base_url: String,
}

impl TeamXSource {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            base_url: "https://olympustaff.com".to_string(),
        }
    }

    async fn fetch_html(&self, url: &str) -> anyhow::Result<String> {
        fetch_html_resilient(&self.client, url, Some(&format!("{}/", self.base_url))).await
    }

    fn parse_cards(&self, html: &str, selector: &str, page_url: &str) -> Vec<Manga> {
        let doc = Html::parse_document(html);
        let Ok(sel) = Selector::parse(selector) else { return Vec::new() };
        let a_sel = &*A_SEL;
        let img_sel = &*IMG_SEL;
        let title_sel = &*TITLE_SEL;

        let mut list = Vec::new();
        let mut seen = HashSet::new();

        for card in doc.select(&sel) {
            let a = card.select(a_sel).next().unwrap_or(card);
            let Some(href) = a.value().attr("href") else { continue };
            let Some(full_url) = resolve_url(page_url, href) else { continue };
            if !seen.insert(full_url.clone()) {
                continue;
            }
            let title = card
                .select(title_sel)
                .next()
                .map(|e| e.text().collect::<String>().trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| a.value().attr("title").map(|s| s.trim().to_string()))
                .unwrap_or_else(|| a.text().collect::<String>().trim().to_string());
            if title.is_empty() {
                continue;
            }
            let cover = card.select(img_sel).next().and_then(|i| extract_best_image_url(i, page_url));
            let mut m = Manga::new(full_url, title, "TEAMX");
            m.cover_url = cover;
            m.is_manhwa = true;
            m.enrich_manhwa_tags();
            list.push(m);
        }
        list
    }

    fn parse_chapters_doc_and_next(
        &self,
        html: &str,
        page_url: &str,
        manga_id: &str,
        page_idx: usize,
    ) -> ChapterPageOutput {
        let doc = Html::parse_document(html);
        let ch_sel = &*CH_SEL;
        let a_sel = &*A_SEL;
        let mut chapters = Vec::new();
        let mut seen = HashSet::new();

        for el in doc.select(ch_sel) {
            let Some(a) = el.select(a_sel).next() else { continue };
            let Some(href) = a.value().attr("href") else { continue };
            let Some(full_url) = resolve_url(manga_id, href) else { continue };
            if !seen.insert(full_url.clone()) {
                continue;
            }
            let num_attr = el.value().attr("data-number").unwrap_or("");
            let title = if !num_attr.is_empty() {
                format!("الفصل {}", num_attr)
            } else {
                a.text().collect::<String>().trim().to_string()
            };
            let num = num_attr.parse::<f32>().ok().or_else(|| parse_chapter_number(&title));
            let mut ch = Chapter::new(full_url, manga_id.to_string(), title, num, "TEAMX");
            ch.upload_date = extract_element_upload_date(el, &CH_DATE_SEL)
                .or_else(|| extract_element_upload_date(a, &CH_DATE_SEL));
            chapters.push(ch);
        }

        let next_target = doc
            .select(&NEXT_PAGE_SEL)
            .next()
            .and_then(|a| a.value().attr("href"))
            .and_then(|href| resolve_url(page_url, href))
            .or_else(|| {
                let target_param = format!("page={}", page_idx + 2);
                doc.select(&PAGINATION_PAGE_SEL)
                    .filter_map(|a| a.value().attr("href"))
                    .find(|href| href.contains(&target_param))
                    .and_then(|href| resolve_url(page_url, href))
            });

        ChapterPageOutput {
            chapters,
            next_target,
        }
    }
}

#[async_trait]
impl Source for TeamXSource {
    fn id(&self) -> &str { "TEAMX" }
    fn name(&self) -> &str { "Team X (Olympus)" }
    fn language(&self) -> &str { "ar" }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { 4 }
    fn tags(&self) -> &[SourceTag] {
        &[
            SourceTag::Arabic,
            SourceTag::Manhwa,
            SourceTag::Webtoon,
            SourceTag::Popular,
            SourceTag::VerifiedWorking,
        ]
    }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let suffix = if page > 1 { format!("?page={}", page) } else { String::new() };
        let url = format!("{}/series{}", self.base_url, suffix);
        let html = self.fetch_html(&url).await?;
        let items = self.parse_cards(&html, "div.listupd div.bsx, div.bsx", &url);
        Ok(MangaPageResult {
            has_next_page: !items.is_empty(),
            items,
        })
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let suffix = if page > 1 { format!("?page={}", page) } else { String::new() };
        let url = format!("{}{}", self.base_url, suffix);
        let html = self.fetch_html(&url).await?;
        let items = self.parse_cards(&html, "div.last-chapter div.box, div.bsx", &url);
        Ok(MangaPageResult {
            has_next_page: !items.is_empty(),
            items,
        })
    }

    async fn search(&self, _page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        let url = format!("{}/search?keyword={}", self.base_url, urlencoding::encode(query.trim()));
        let html = self.fetch_html(&url).await?;
        let items = self.parse_cards(&html, "div.tx-grid a.tx-card, div.bsx", &url);
        Ok(MangaPageResult {
            has_next_page: false,
            items,
        })
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let html = self.fetch_html(&manga.id).await?;
        let doc = Html::parse_document(&html);
        let title_sel = &*DETAIL_TITLE_SEL;
        let desc_sel = &*DETAIL_DESC_SEL;
        let img_sel = &*DETAIL_IMG_SEL;

        let mut updated = manga.clone();
        if let Some(t) = doc.select(title_sel).next() {
            let txt = t.text().collect::<String>().trim().to_string();
            if !txt.is_empty() {
                updated.title = txt;
            }
        }
        if let Some(d) = doc.select(desc_sel).next() {
            updated.description = d.text().collect::<String>().trim().to_string();
        }
        if let Some(i) = doc.select(img_sel).next() {
            if let Some(c) = extract_best_image_url(i, &manga.id) {
                if !c.is_empty() && !c.to_lowercase().contains("logo") && !c.to_lowercase().contains("favicon") {
                    updated.cover_url = Some(c);
                }
            }
        }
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
            200,
            std::time::Duration::from_millis(300),
            |_, url| async move { self.fetch_html(&url).await },
            |page_idx, page_url, html| {
                self.parse_chapters_doc_and_next(html, page_url, &manga_id, page_idx)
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
            "div.image_list canvas[data-src], div.image_list img[src], div.image_list img[data-src], .reading-content img",
            &headers,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn teamx_retries_transient_page2_error_once() {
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
                        let attempt = p2_hits_req.fetch_add(1, Ordering::SeqCst);
                        if attempt == 0 {
                            ("500 Internal Server Error", "err".to_string())
                        } else {
                            (
                                "200 OK",
                                format!(
                                    r#"<html><body><div class="chapter-card" data-number="1"><a href="http://{}/ch/1">Ch 1</a></div></body></html>"#,
                                    addr
                                ),
                            )
                        }
                    } else {
                        (
                            "200 OK",
                            format!(
                                r#"<html><body>
                                    <div class="chapter-card" data-number="2"><a href="http://{addr}/ch/2">Ch 2</a></div>
                                    <ul class="pagination"><li><a class="page-link" href="http://{addr}/series/x?page=2" rel="next">2</a></li></ul>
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

        let src = TeamXSource {
            client: reqwest::Client::new(),
            base_url: format!("http://{}", addr),
        };
        let manga = Manga::new(format!("http://{}/series/x", addr), "Test", "TEAMX");
        let chs = src.chapters(&manga).await.unwrap();
        assert_eq!(chs.len(), 2, "expected both page 1 and retried page 2 chapters");
        assert_eq!(p2_hits.load(Ordering::SeqCst), 2);
        srv.abort();
    }

    #[tokio::test]
    async fn teamx_streams_page1_before_page2_and_marks_incomplete() {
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
                                    <div class="chapter-card" data-number="5"><a href="http://{addr}/ch/5">Ch 5</a></div>
                                    <ul class="pagination"><li><a class="page-link" href="http://{addr}/series/x?page=2" rel="next">2</a></li></ul>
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

        let src = TeamXSource {
            client: reqwest::Client::new(),
            base_url: format!("http://{}", addr),
        };
        let manga = Manga::new(format!("http://{}/series/x", addr), "Test", "TEAMX");
        let chunks = Arc::new(parking_lot::Mutex::new(Vec::<usize>::new()));
        let chunks_cb = chunks.clone();
        let batch = src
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
