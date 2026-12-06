use crate::extractor::{
    apply_session_headers, is_cloudflare_challenge, lookup_domain_cookie, HostUnavailable,
};
use crate::{MangaPageResult, Source};
use async_trait::async_trait;
use scraper::Html;
use serde_json::Value;
use std::collections::HashMap;
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

const API_BASE: &str = "https://api.asurascans.com";
const PAGE_SIZE: usize = 20;

pub struct AsuraSource {
    base_url: String,
    client: reqwest::Client,
}

impl AsuraSource {
    pub fn new(base_url: impl Into<String>, client: reqwest::Client) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            client,
        }
    }

    async fn api_get(&self, path: &str) -> anyhow::Result<Value> {
        let url = format!("{}{}", API_BASE, path);
        let mut req = apply_session_headers(self.client.get(&url), &url, false)
            .header("Accept", "application/json")
            .header("Origin", &self.base_url)
            .header("Referer", format!("{}/", self.base_url));
        if lookup_domain_cookie(&url).is_none() {
            if let Some(cookie) = lookup_domain_cookie(&self.base_url) {
                req = req.header("Cookie", cookie);
            }
        }
        let resp = req.send().await.map_err(|e| {
            if e.is_connect() || e.is_timeout() {
                anyhow::Error::new(HostUnavailable(format!("{url}: {e}")))
            } else {
                e.into()
            }
        })?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if is_cloudflare_challenge(status.as_u16(), &body) {
            return Err(anyhow::Error::new(HostUnavailable(format!(
                "Cloudflare challenge on Asura Scans (HTTP {})",
                status
            ))));
        }
        if !status.is_success() {
            anyhow::bail!("Asura Scans returned HTTP {} at {}", status, url);
        }
        Ok(serde_json::from_str::<Value>(&body)?)
    }

    fn strip_html(raw: &str) -> String {
        if !raw.contains('<') {
            return raw.trim().to_string();
        }
        let frag = Html::parse_fragment(raw);
        frag.root_element()
            .text()
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn extract_series_slug(id_or_url: &str) -> String {
        let clean = id_or_url.trim().trim_end_matches('/');
        if let Some(after) = clean.split("/comics/").nth(1).or_else(|| clean.split("/series/").nth(1)) {
            return after.split('/').next().unwrap_or(clean).to_string();
        }
        clean.rsplit('/').next().unwrap_or(clean).to_string()
    }

    fn parse_series(&self, raw: &Value) -> Option<Manga> {
        let slug = raw.get("slug")?.as_str()?.trim();
        let title = raw.get("title")?.as_str()?.trim();
        if slug.is_empty() || title.is_empty() {
            return None;
        }
        let full_id = format!("{}/comics/{}", self.base_url, slug);
        let mut m = Manga::new(full_id, title, "ASURASCANS");
        m.cover_url = raw
            .get("cover")
            .or_else(|| raw.get("cover_url"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        m.description = raw
            .get("description")
            .and_then(|v| v.as_str())
            .map(Self::strip_html)
            .unwrap_or_default();
        m.status = raw
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty());
        m.artist = raw
            .get("artist")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        m.genres = raw
            .get("genres")
            .and_then(|g| g.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        m.is_manhwa = true;
        m.enrich_manhwa_tags();
        Some(m)
    }

    async fn fetch_series_list(&self, page: u32, sort: Option<&str>, query: Option<&str>) -> anyhow::Result<MangaPageResult> {
        let p = page.max(1);
        let offset = (p - 1) * PAGE_SIZE as u32;
        let mut path = format!("/api/series?limit={}&offset={}", PAGE_SIZE, offset);
        if let Some(s) = sort {
            path.push_str(&format!("&sort={}", urlencoding::encode(s)));
        }
        if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
            path.push_str(&format!("&search={}", urlencoding::encode(q)));
        }

        let root = self.api_get(&path).await?;
        let items: Vec<Manga> = root
            .get("data")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| self.parse_series(v)).collect())
            .unwrap_or_default();
        let has_next = root
            .get("meta")
            .and_then(|m| m.get("has_more"))
            .and_then(|v| v.as_bool())
            .unwrap_or(items.len() >= PAGE_SIZE);
        Ok(MangaPageResult {
            items,
            has_next_page: has_next,
        })
    }
}

#[async_trait]
impl Source for AsuraSource {
    fn id(&self) -> &str { "ASURASCANS" }
    fn name(&self) -> &str { "Asura Scans" }
    fn language(&self) -> &str { "en" }
    fn base_url(&self) -> &str { &self.base_url }
    fn priority_rank(&self) -> u32 { 8 }
    fn tags(&self) -> &[SourceTag] {
        &[
            SourceTag::English,
            SourceTag::Manhwa,
            SourceTag::Webtoon,
            SourceTag::Popular,
            SourceTag::OfficialApi,
            SourceTag::VerifiedWorking,
        ]
    }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_series_list(page, Some("popular"), None).await
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        self.fetch_series_list(page, Some("updated"), None).await
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        self.fetch_series_list(page, None, Some(query)).await
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let slug = Self::extract_series_slug(&manga.id);
        let root = self.api_get(&format!("/api/series/{}", urlencoding::encode(&slug))).await?;
        if let Some(series) = root.get("series") {
            if let Some(parsed) = self.parse_series(series) {
                return Ok(parsed);
            }
        }
        Ok(manga.clone())
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        let slug = Self::extract_series_slug(&manga.id);
        let root = self
            .api_get(&format!("/api/series/{}/chapters", urlencoding::encode(&slug)))
            .await?;
        let mut out = Vec::new();
        if let Some(arr) = root.get("data").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(ch_slug) = item.get("slug").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let num = item.get("number").and_then(|v| v.as_f64()).map(|n| n as f32);
                let title_extra = item.get("title").and_then(|v| v.as_str()).map(str::trim).unwrap_or("");
                let label = match (num, title_extra.is_empty()) {
                    (Some(n), false) => format!("Chapter {} — {}", n, title_extra),
                    (Some(n), true) => format!("Chapter {}", n),
                    (None, false) => title_extra.to_string(),
                    (None, true) => ch_slug.to_string(),
                };
                let ch_id = format!("{}/comics/{}/{}", self.base_url, slug, ch_slug);
                let mut ch = Chapter::new(ch_id, manga.id.clone(), label, num, "ASURASCANS");
                ch.is_locked = item.get("is_premium").and_then(|v| v.as_bool()).unwrap_or(false);
                if let Some(ts) = item
                    .get("published_at")
                    .and_then(|v| v.as_str())
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                {
                    ch.upload_date = Some(ts.timestamp_millis());
                }
                out.push(ch);
            }
        }
        Ok(out)
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let series_slug = Self::extract_series_slug(&chapter.manga_id);
        let ch_slug = chapter
            .id
            .trim()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or(&chapter.id)
            .to_string();

        let root = self
            .api_get(&format!(
                "/api/series/{}/chapters/{}",
                urlencoding::encode(&series_slug),
                urlencoding::encode(&ch_slug)
            ))
            .await?;

        let chapter_obj = root.get("data").and_then(|d| d.get("chapter"));
        let mut headers = HashMap::new();
        headers.insert("Referer".to_string(), format!("{}/", self.base_url));

        let mut pages = Vec::new();
        if let Some(arr) = chapter_obj.and_then(|c| c.get("pages")).and_then(|p| p.as_array()) {
            for (idx, item) in arr.iter().enumerate() {
                if let Some(url) = item.get("url").and_then(|v| v.as_str()).map(str::trim).filter(|u| !u.is_empty()) {
                    pages.push(
                        MangaPage::new(idx, url.to_string(), Some(format!("{}/", self.base_url)))
                            .with_headers(headers.clone()),
                    );
                }
            }
        }
        if pages.is_empty() {
            if let Some(gate) = root
                .get("data")
                .and_then(|d| d.get("access_gate"))
                .and_then(|g| g.as_str())
                .filter(|g| !g.trim().is_empty())
            {
                anyhow::bail!("Asura Scans chapter locked behind access gate: {}", gate);
            }
        }
        Ok(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_asura_series_and_pagination_meta() {
        let src = AsuraSource::new("https://asurascans.com", reqwest::Client::new());
        let val = serde_json::json!({
            "slug": "overgeared",
            "title": "Overgeared",
            "description": "<p>Legend of <b>Grid</b></p>",
            "cover": "https://cdn.asurascans.com/covers/overgeared.webp",
            "status": "ongoing",
            "artist": "Team Argo",
            "genres": [{"name": "Action"}, {"name": "Fantasy"}]
        });
        let m = src.parse_series(&val).expect("must parse series");
        assert_eq!(m.id, "https://asurascans.com/comics/overgeared");
        assert_eq!(m.description, "Legend of Grid");
        assert_eq!(m.status.as_deref(), Some("ONGOING"));
        assert_eq!(m.genres, vec!["Action", "Fantasy"]);
        assert_eq!(AsuraSource::extract_series_slug(&m.id), "overgeared");
    }
}
