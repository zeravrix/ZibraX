use crate::extractor::{
    extract_chapter_pages, extract_element_upload_date, fetch_html_resilient,
    is_host_unavailable, parse_chapter_number, parse_upload_date, resolve_url,
};
use crate::{MangaPageResult, Source};
use async_trait::async_trait;
use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{Html, Selector};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

static CL_LOAD_REGEX: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)cl\.load\s*\(\s*[^)]*?['"]([^'"]+)['"]"#).unwrap());
static LABEL_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(".post-labels a, a[rel='tag'], .tags a, a[href*='/search/label/']").unwrap());
static CH_CONTAINER_SEL: Lazy<Selector> = Lazy::new(|| {
    Selector::parse(
        ".cl a[href], #cl a[href], #chapterlist a[href], .chapter-list a[href], ul.chapters a[href], .episodelist a[href], #Daftar_Chapter a[href]",
    )
    .unwrap()
});
static CH_HTML_SEL: Lazy<Selector> = Lazy::new(|| {
    Selector::parse(
        "a[href*='chapter'], a[href*='ch-'], a[href*='episode']",
    )
    .unwrap()
});
static DETAIL_OG_IMG_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse("meta[property='og:image'], .thumb img, .post-body img, img[itemprop='image']").unwrap());
static DETAIL_TITLE_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse("h1.entry-title, h1.post-title, h1[itemprop='name'], h1").unwrap());
static DETAIL_DESC_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse("#synopsis, .synopsis, .entry-content[itemprop='description']").unwrap());
static DETAIL_DESC_META_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse("meta[name='description'], meta[property='og:description']").unwrap());
static DETAIL_STATUS_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse(".status, span.status, [data-status]").unwrap());
static CH_DATE_SEL: Lazy<Selector> =
    Lazy::new(|| Selector::parse("span.chapter-release-date, .chapterdate, time, span.date").unwrap());

pub struct ZeistEngine {
    id: String,
    name: String,
    base_url: String,
    lang: String,
    rank: u32,
    tags: Vec<SourceTag>,
    client: reqwest::Client,
}

impl ZeistEngine {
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
        }
    }

    async fn fetch_feed(&self, url: &str) -> anyhow::Result<Value> {
        let text = fetch_html_resilient(&self.client, url, Some(&format!("{}/", self.base_url))).await?;
        Ok(serde_json::from_str::<Value>(&text)?)
    }

    fn has_more_results(root: &Value, start: u32, returned: usize) -> bool {
        if returned == 0 {
            return false;
        }
        if let Some(total) = root
            .get("feed")
            .and_then(|f| f.get("openSearch$totalResults"))
            .and_then(|t| t.get("$t"))
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<u64>().ok())
        {
            return (start.saturating_sub(1) as u64 + returned as u64) < total;
        }
        returned >= 20
    }

    fn parse_entries(&self, root: &Value) -> Vec<Manga> {
        let mut items = Vec::new();
        let Some(entries) = root
            .get("feed")
            .and_then(|f| f.get("entry"))
            .and_then(|e| e.as_array())
        else {
            return items;
        };

        for entry in entries {
            let title = entry
                .get("title")
                .and_then(|t| t.get("$t"))
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled")
                .trim()
                .to_string();
            let mut alt_url = None;
            if let Some(links) = entry.get("link").and_then(|l| l.as_array()) {
                for l in links {
                    if l.get("rel").and_then(|r| r.as_str()) == Some("alternate") {
                        alt_url = l.get("href").and_then(|h| h.as_str()).map(String::from);
                        break;
                    }
                }
            }
            let Some(url) = alt_url else { continue };
            let cover = entry
                .get("media$thumbnail")
                .and_then(|m| m.get("url"))
                .and_then(|u| u.as_str())
                .map(|u| u.replace("/s72-c/", "/w400/").replace("=s72-c", "=w400"));

            let mut manga = Manga::new(url, title, &self.id);
            manga.cover_url = cover;
            manga.enrich_manhwa_tags();
            items.push(manga);
        }
        items
    }

    fn push_chapters_from_feed(&self, root: &Value, manga_id: &str, seen: &mut HashSet<String>, out: &mut Vec<Chapter>) {
        let Some(entries) = root
            .get("feed")
            .and_then(|f| f.get("entry"))
            .and_then(|e| e.as_array())
        else {
            return;
        };
        for entry in entries {
            let title = entry
                .get("title")
                .and_then(|t| t.get("$t"))
                .and_then(|v| v.as_str())
                .unwrap_or("Chapter")
                .trim()
                .to_string();
            let mut href = None;
            if let Some(links) = entry.get("link").and_then(|l| l.as_array()) {
                for l in links {
                    if l.get("rel").and_then(|r| r.as_str()) == Some("alternate") {
                        href = l.get("href").and_then(|h| h.as_str()).map(String::from);
                        break;
                    }
                }
            }
            if let Some(ch_url) = href {
                if ch_url.trim_end_matches('/') != manga_id.trim_end_matches('/') && seen.insert(ch_url.clone()) {
                    let num = parse_chapter_number(&title);
                    let mut ch = Chapter::new(ch_url, manga_id.to_string(), title, num, &self.id);
                    ch.upload_date = entry
                        .get("published")
                        .or_else(|| entry.get("updated"))
                        .and_then(|p| p.get("$t"))
                        .and_then(|v| v.as_str())
                        .and_then(parse_upload_date);
                    out.push(ch);
                }
            }
        }
    }

    fn parse_details_from_html(&self, html: &str, orig: &Manga) -> Manga {
        let mut updated = orig.clone();
        let doc = Html::parse_document(html);
        if let Some(t) = doc.select(&DETAIL_TITLE_SEL).next() {
            let txt = t.text().collect::<String>().trim().to_string();
            if !txt.is_empty() {
                updated.title = txt;
            }
        }
        if let Some(el) = doc.select(&DETAIL_OG_IMG_SEL).next() {
            let img = el
                .value()
                .attr("content")
                .or_else(|| el.value().attr("data-src"))
                .or_else(|| el.value().attr("src"))
                .and_then(|s| resolve_url(&orig.id, s));
            if img.is_some() {
                updated.cover_url = img;
            }
        }
        let desc = doc
            .select(&DETAIL_DESC_SEL)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                doc.select(&DETAIL_DESC_META_SEL)
                    .next()
                    .and_then(|el| el.value().attr("content"))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            });
        if let Some(d) = desc {
            updated.description = d;
        }
        if let Some(st) = doc.select(&DETAIL_STATUS_SEL).next() {
            let s = st.text().collect::<String>().trim().to_string();
            if !s.is_empty() {
                updated.status = Some(s);
            }
        }
        let genres: Vec<String> = doc
            .select(&LABEL_SEL)
            .map(|e| e.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !genres.is_empty() {
            updated.genres = genres;
        }
        updated.enrich_manhwa_tags();
        updated
    }

    fn extract_chapters_from_html(&self, doc: &Html, manga_id: &str, seen: &mut HashSet<String>) -> Vec<Chapter> {
        let mut container_links: Vec<_> = doc.select(&CH_CONTAINER_SEL).collect();
        if container_links.is_empty() {
            container_links = doc.select(&CH_HTML_SEL).collect();
        }
        let mut out = Vec::new();
        for a in container_links {
            let Some(href) = a.value().attr("href") else { continue };
            let Some(full_url) = resolve_url(manga_id, href) else { continue };
            let lower = full_url.to_ascii_lowercase();
            if full_url.trim_end_matches('/') == manga_id.trim_end_matches('/')
                || lower.contains("/search/label/")
                || lower.contains('#')
                || !seen.insert(full_url.clone())
            {
                continue;
            }
            let title = a.text().collect::<String>().trim().to_string();
            let label = if title.is_empty() { "Chapter".to_string() } else { title };
            let num = parse_chapter_number(&label);
            let mut ch = Chapter::new(full_url, manga_id.to_string(), label, num, &self.id);
            ch.upload_date = extract_element_upload_date(a, &CH_DATE_SEL);
            out.push(ch);
        }
        out
    }
}

#[async_trait]
impl Source for ZeistEngine {
    fn id(&self) -> &str { &self.id }
    fn name(&self) -> &str { &self.name }
    fn language(&self) -> &str { &self.lang }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { self.rank }
    fn tags(&self) -> &[SourceTag] { &self.tags }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.latest(page).await
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let start = ((page.max(1) - 1) * 20) + 1;
        let feed_urls = [
            format!("{}/feeds/posts/default/-/Series?alt=json&orderby=updated&start-index={}&max-results=20", self.base_url, start),
            format!("{}/feeds/posts/default/-/Project?alt=json&orderby=updated&start-index={}&max-results=20", self.base_url, start),
            format!("{}/feeds/posts/default/-/Manga?alt=json&orderby=updated&start-index={}&max-results=20", self.base_url, start),
            format!("{}/feeds/posts/default/-/Komik?alt=json&orderby=updated&start-index={}&max-results=20", self.base_url, start),
            format!("{}/feeds/posts/default?alt=json&orderby=updated&start-index={}&max-results=20", self.base_url, start),
        ];

        let mut last_err = None;
        for url in feed_urls {
            match self.fetch_feed(&url).await {
                Ok(root) => {
                    let items = self.parse_entries(&root);
                    if !items.is_empty() {
                        let has_next_page = Self::has_more_results(&root, start, items.len());
                        return Ok(MangaPageResult { has_next_page, items });
                    }
                }
                Err(e) if is_host_unavailable(&e) => return Err(e),
                Err(e) => last_err = Some(e),
            }
        }

        if page <= 1 {
            if let Some(e) = last_err {
                return Err(e);
            }
        }
        Ok(MangaPageResult {
            has_next_page: false,
            items: Vec::new(),
        })
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        let start = ((page.max(1) - 1) * 20) + 1;
        let url = format!(
            "{}/feeds/posts/default?alt=json&q={}&start-index={}&max-results=20",
            self.base_url,
            urlencoding::encode(query.trim()),
            start
        );
        let root = self.fetch_feed(&url).await?;
        let items = self.parse_entries(&root);
        let has_next_page = Self::has_more_results(&root, start, items.len());
        Ok(MangaPageResult {
            has_next_page,
            items,
        })
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let html = fetch_html_resilient(&self.client, &manga.id, Some(&format!("{}/", self.base_url))).await?;
        Ok(self.parse_details_from_html(&html, manga))
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        let mut list = Vec::new();
        let mut seen = HashSet::new();
        let mut candidate_labels: Vec<String> = Vec::new();

        if let Ok(html) = fetch_html_resilient(&self.client, &manga.id, Some(&format!("{}/", self.base_url))).await {
            for cap in CL_LOAD_REGEX.captures_iter(&html) {
                if let Some(m) = cap.get(1) {
                    let lbl = m.as_str().trim().to_string();
                    if !lbl.is_empty() && !candidate_labels.contains(&lbl) {
                        candidate_labels.push(lbl);
                    }
                }
            }
            let doc = Html::parse_document(&html);
            list.extend(self.extract_chapters_from_html(&doc, &manga.id, &mut seen));
            for tag_el in doc.select(&LABEL_SEL) {
                let lbl = tag_el.text().collect::<String>().trim().to_string();
                if !lbl.is_empty()
                    && !lbl.eq_ignore_ascii_case("series")
                    && !lbl.eq_ignore_ascii_case("ongoing")
                    && !lbl.eq_ignore_ascii_case("completed")
                    && !lbl.eq_ignore_ascii_case("manhwa")
                    && !lbl.eq_ignore_ascii_case("manga")
                    && !candidate_labels.contains(&lbl)
                {
                    candidate_labels.push(lbl);
                }
            }
        }

        if list.is_empty() {
            if !candidate_labels.contains(&manga.title) {
                candidate_labels.push(manga.title.clone());
            }
            for lbl in candidate_labels {
                let mut start = 1u32;
                let mut got_any_for_label = false;
                for _batch in 0..25 {
                    let feed_url = format!(
                        "{}/feeds/posts/default/-/{}?alt=json&start-index={}&max-results=500",
                        self.base_url,
                        urlencoding::encode(&lbl),
                        start
                    );
                    let Ok(root) = self.fetch_feed(&feed_url).await else {
                        break;
                    };
                    let raw_count = root
                        .get("feed")
                        .and_then(|f| f.get("entry"))
                        .and_then(|e| e.as_array())
                        .map(|a| a.len())
                        .unwrap_or(0);
                    let before = list.len();
                    self.push_chapters_from_feed(&root, &manga.id, &mut seen, &mut list);
                    if list.len() > before {
                        got_any_for_label = true;
                    }
                    if raw_count == 0 || list.len() == before || !Self::has_more_results(&root, start, raw_count) {
                        break;
                    }
                    start = start.saturating_add(raw_count as u32);
                }
                if got_any_for_label {
                    break;
                }
            }
        }

        Ok(list)
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let html = fetch_html_resilient(&self.client, &chapter.id, Some(&format!("{}/", self.base_url))).await?;
        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), chapter.id.clone());
        Ok(extract_chapter_pages(
            &html,
            &chapter.id,
            ".post-body img, #reader img, .separator img, article img, #readerarea img",
            &headers,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn details_and_container_scoped_chapters_parse_cleanly() {
        let src = ZeistEngine::new("Z", "Zeist", "https://zeist.test", "en", 1, vec![], reqwest::Client::new());
        let html = r#"
            <html><head>
              <meta property="og:image" content="https://zeist.test/cover.jpg" />
              <meta name="description" content="Fallback desc" />
            </head><body>
              <h1 class="entry-title">Hero Story</h1>
              <div id="synopsis">Full synopsis text</div>
              <span class="status">Ongoing</span>
              <div class="post-labels"><a href="/search/label/Action">Action</a></div>
              <nav><a href="https://zeist.test/chapter-99-nav">Related Nav</a></nav>
              <div id="chapterlist">
                <a href="https://zeist.test/chapter-1">Chapter 1</a>
              </div>
            </body></html>
        "#;
        let orig = Manga::new("https://zeist.test/hero", "Hero", "Z");
        let d = src.parse_details_from_html(html, &orig);
        assert_eq!(d.title, "Hero Story");
        assert_eq!(d.description, "Full synopsis text");
        assert_eq!(d.cover_url.as_deref(), Some("https://zeist.test/cover.jpg"));
        assert_eq!(d.status.as_deref(), Some("Ongoing"));
        assert_eq!(d.genres, vec!["Action"]);

        let doc = Html::parse_document(html);
        let mut seen = HashSet::new();
        let chs = src.extract_chapters_from_html(&doc, &orig.id, &mut seen);
        assert_eq!(chs.len(), 1, "must ignore nav chapter link outside container");
        assert_eq!(chs[0].title, "Chapter 1");
    }
}
