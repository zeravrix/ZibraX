use crate::extractor::{fetch_html_resilient, parse_chapter_number};
use crate::{MangaPageResult, Source};
use async_trait::async_trait;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::Value;
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

const CDN_BASE: &str = "https://cdn.flamecomics.xyz/uploads/images/series";
const PAGE_SIZE: usize = 24;

static NEXT_DATA_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)<script[^>]*id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#).unwrap()
});

fn extract_next_page_props(html: &str) -> anyhow::Result<Value> {
    let caps = NEXT_DATA_REGEX
        .captures(html)
        .ok_or_else(|| anyhow::anyhow!("FlameComics: __NEXT_DATA__ script missing"))?;
    let json_text = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let root: Value = serde_json::from_str(json_text)?;
    root.get("props")
        .and_then(|p| p.get("pageProps"))
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("FlameComics: pageProps missing in __NEXT_DATA__"))
}

fn series_id_str(val: &Value) -> String {
    if let Some(n) = val.as_i64() {
        n.to_string()
    } else if let Some(s) = val.as_str() {
        s.trim().to_string()
    } else {
        String::new()
    }
}

fn parse_categories(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| {
                v.as_str()
                    .or_else(|| v.get("name").and_then(|n| n.as_str()))
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => {
            if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(s) {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|x| x.trim().to_string()))
                    .filter(|x| !x.is_empty())
                    .collect()
            } else {
                s.split(',')
                    .map(|x| x.trim().to_string())
                    .filter(|x| !x.is_empty())
                    .collect()
            }
        }
        _ => Vec::new(),
    }
}

fn series_cover_url(sid: &str, cover_field: Option<&str>, cache_bust: i64) -> Option<String> {
    let cover = cover_field?.trim();
    if cover.is_empty() {
        return None;
    }
    if cover.starts_with("http://") || cover.starts_with("https://") {
        return Some(cover.to_string());
    }
    if cache_bust > 0 {
        Some(format!(
            "{}/{}/{}?{}",
            CDN_BASE,
            sid,
            cover.trim_start_matches('/'),
            cache_bust
        ))
    } else {
        Some(format!("{}/{}/{}", CDN_BASE, sid, cover.trim_start_matches('/')))
    }
}

fn value_to_manga(item: &Value, base_url: &str, source_id: &str) -> Option<Manga> {
    let sid = series_id_str(item.get("series_id").unwrap_or(&Value::Null));
    let title = item.get("title")?.as_str()?.trim();
    if sid.is_empty() || title.is_empty() {
        return None;
    }

    let url = format!("{}/series/{}", base_url.trim_end_matches('/'), sid);
    let last_edit = item
        .get("last_edit")
        .or_else(|| item.get("time"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let cover = series_cover_url(
        &sid,
        item.get("cover").and_then(|v| v.as_str()),
        last_edit,
    );

    let mut m = Manga::new(url, title, source_id);
    m.cover_url = cover;
    m.description = item
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    m.author = item
        .get("author")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    m.artist = item
        .get("artist")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    m.status = item
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    m.genres = parse_categories(item.get("categories").or_else(|| item.get("tags")));
    m.is_manhwa = true;
    m.enrich_manhwa_tags();
    Some(m)
}

pub struct FlameComicsSource {
    base_url: String,
    client: reqwest::Client,
    tags: Vec<SourceTag>,
}

impl FlameComicsSource {
    pub fn new(base_url: impl Into<String>, client: reqwest::Client) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client,
            tags: vec![
                SourceTag::English,
                SourceTag::Manhwa,
                SourceTag::Webtoon,
                SourceTag::VerifiedWorking,
            ],
        }
    }

    async fn fetch_browse_series(&self) -> anyhow::Result<Vec<Value>> {
        let url = format!("{}/browse", self.base_url);
        let html = fetch_html_resilient(&self.client, &url, Some(&format!("{}/", self.base_url))).await?;
        let props = extract_next_page_props(&html)?;
        let arr = props
            .get("series")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if arr.is_empty() {
            return Err(anyhow::anyhow!("FlameComics: browse returned 0 series"));
        }
        Ok(arr)
    }

    fn paginate_values(&self, items: Vec<Value>, page: u32) -> MangaPageResult {
        let p = page.max(1) as usize;
        let total = items.len();
        let start = (p - 1).saturating_mul(PAGE_SIZE);
        if start >= total {
            return MangaPageResult {
                items: Vec::new(),
                has_next_page: false,
            };
        }
        let end = (start + PAGE_SIZE).min(total);
        let mapped = items[start..end]
            .iter()
            .filter_map(|v| value_to_manga(v, &self.base_url, self.id()))
            .collect();
        MangaPageResult {
            items: mapped,
            has_next_page: end < total,
        }
    }

    fn extract_series_id(&self, manga: &Manga) -> String {
        let raw = manga.url.as_deref().unwrap_or(&manga.id);
        let tail = raw.trim_end_matches('/').rsplit('/').next().unwrap_or("").trim();
        if !tail.is_empty() {
            return tail.to_string();
        }
        manga
            .id
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    }
}

#[async_trait]
impl Source for FlameComicsSource {
    fn id(&self) -> &str {
        "FLAMESCANS"
    }
    fn name(&self) -> &str {
        "Flame Comics"
    }
    fn language(&self) -> &str {
        "en"
    }
    fn base_url(&self) -> &str {
        &self.base_url
    }
    fn priority_rank(&self) -> u32 {
        9
    }
    fn tags(&self) -> &[SourceTag] {
        &self.tags
    }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let mut items = self.fetch_browse_series().await?;
        items.sort_by_key(|v| {
            let rank = v.get("popularityRank").and_then(|r| r.as_i64()).unwrap_or(i64::MAX);
            if rank <= 0 { i64::MAX } else { rank }
        });
        Ok(self.paginate_values(items, page))
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let mut items = self.fetch_browse_series().await?;
        items.sort_by(|a, b| {
            let ta = a.get("last_edit").or_else(|| a.get("time")).and_then(|v| v.as_i64()).unwrap_or(0);
            let tb = b.get("last_edit").or_else(|| b.get("time")).and_then(|v| v.as_i64()).unwrap_or(0);
            tb.cmp(&ta)
        });
        Ok(self.paginate_values(items, page))
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        let q = query.trim().to_ascii_lowercase();
        let items = self.fetch_browse_series().await?;
        let filtered: Vec<Value> = if q.is_empty() {
            items
        } else {
            items
                .into_iter()
                .filter(|v| {
                    let title = v.get("title").and_then(|t| t.as_str()).unwrap_or("").to_ascii_lowercase();
                    let desc = v.get("description").and_then(|t| t.as_str()).unwrap_or("").to_ascii_lowercase();
                    let cats = parse_categories(v.get("categories")).join(" ").to_ascii_lowercase();
                    title.contains(&q) || desc.contains(&q) || cats.contains(&q)
                })
                .collect()
        };
        Ok(self.paginate_values(filtered, page))
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let sid = self.extract_series_id(manga);
        let url = format!("{}/series/{}", self.base_url, sid);
        let html = fetch_html_resilient(&self.client, &url, Some(&format!("{}/browse", self.base_url))).await?;
        let props = extract_next_page_props(&html)?;
        if let Some(series) = props.get("series") {
            if let Some(mut parsed) = value_to_manga(series, &self.base_url, self.id()) {
                if parsed.cover_url.is_none() {
                    parsed.cover_url = manga.cover_url.clone();
                }
                return Ok(parsed);
            }
        }
        Ok(manga.clone())
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        let sid = self.extract_series_id(manga);
        let url = format!("{}/series/{}", self.base_url, sid);
        let html = fetch_html_resilient(&self.client, &url, Some(&format!("{}/browse", self.base_url))).await?;
        let props = extract_next_page_props(&html)?;
        let Some(arr) = props.get("chapters").and_then(|v| v.as_array()) else {
            return Ok(Vec::new());
        };

        let mut chapters = Vec::new();
        for ch in arr {
            let token = ch.get("token").and_then(|v| v.as_str()).unwrap_or("").trim();
            if token.is_empty() {
                continue;
            }
            let num_str = ch.get("chapter").and_then(|v| v.as_str()).unwrap_or("");
            let ch_num = parse_chapter_number(num_str);
            let raw_title = ch.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
            let clean_num = num_str.trim_end_matches(".00").trim();
            let display_title = if !raw_title.is_empty() && !clean_num.is_empty() {
                format!("Ch. {} - {}", clean_num, raw_title)
            } else if !clean_num.is_empty() {
                format!("Chapter {}", clean_num)
            } else if !raw_title.is_empty() {
                raw_title.to_string()
            } else {
                format!("Chapter {}", token)
            };

            let ch_url = format!("{}/series/{}/{}", self.base_url, sid, token);
            let mut chapter = Chapter::new(ch_url, manga.id.clone(), display_title, ch_num, self.id());
            chapter.upload_date = ch.get("release_date").and_then(|v| v.as_i64()).map(|s| s * 1000);
            chapters.push(chapter);
        }

        chapters.sort_by(|a, b| {
            b.number
                .unwrap_or(-1.0)
                .partial_cmp(&a.number.unwrap_or(-1.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(chapters)
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let ch_url = if chapter.id.starts_with("http") {
            chapter.id.clone()
        } else if let Some(u) = &chapter.url {
            if u.starts_with("http") {
                u.clone()
            } else {
                format!("{}/{}", self.base_url, u.trim_start_matches('/'))
            }
        } else {
            format!("{}/{}", self.base_url, chapter.id.trim_start_matches('/'))
        };
        let html = fetch_html_resilient(&self.client, &ch_url, Some(&format!("{}/", self.base_url))).await?;
        let props = extract_next_page_props(&html)?;
        let Some(ch) = props.get("chapter") else {
            return Ok(Vec::new());
        };
        let sid = series_id_str(ch.get("series_id").unwrap_or(&Value::Null));
        let token = ch
            .get("token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| ch_url.trim_end_matches('/').rsplit('/').next())
            .unwrap_or("");
        let edit_time = ch.get("edit_time").and_then(|v| v.as_i64()).unwrap_or(0);
        let referer = format!("{}/", self.base_url);

        let mut indexed: Vec<(usize, String)> = Vec::new();
        match ch.get("images") {
            Some(Value::Object(map)) => {
                for (k, v) in map {
                    let idx = k.parse::<usize>().unwrap_or(usize::MAX);
                    if let Some(name) = v.get("name").and_then(|n| n.as_str()) {
                        let url = if name.starts_with("http") {
                            name.to_string()
                        } else if edit_time > 0 {
                            format!("{}/{}/{}/{}?{}", CDN_BASE, sid, token, name.trim_start_matches('/'), edit_time)
                        } else {
                            format!("{}/{}/{}/{}", CDN_BASE, sid, token, name.trim_start_matches('/'))
                        };
                        indexed.push((idx, url));
                    }
                }
            }
            Some(Value::Array(arr)) => {
                for (idx, v) in arr.iter().enumerate() {
                    let name = v.as_str().or_else(|| v.get("name").and_then(|n| n.as_str()));
                    if let Some(name) = name {
                        let url = if name.starts_with("http") {
                            name.to_string()
                        } else if edit_time > 0 {
                            format!("{}/{}/{}/{}?{}", CDN_BASE, sid, token, name.trim_start_matches('/'), edit_time)
                        } else {
                            format!("{}/{}/{}/{}", CDN_BASE, sid, token, name.trim_start_matches('/'))
                        };
                        indexed.push((idx, url));
                    }
                }
            }
            _ => {}
        }

        indexed.sort_by_key(|(idx, _)| *idx);
        Ok(indexed
            .into_iter()
            .enumerate()
            .map(|(i, (_, url))| MangaPage::new(i, url, Some(referer.clone())))
            .collect())
    }
}
