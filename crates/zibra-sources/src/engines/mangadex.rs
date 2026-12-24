use crate::extractor::parse_upload_date;
use crate::{MangaPageResult, Source};
use async_trait::async_trait;
use serde_json::Value;
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

pub struct MangaDexSource {
    client: reqwest::Client,
    api_url: String,
    preferred_lang: String,
}

impl MangaDexSource {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            api_url: "https://api.mangadex.org".to_string(),
            preferred_lang: "en".to_string(),
        }
    }

    pub fn with_language(mut self, lang: impl Into<String>) -> Self {
        let raw = lang.into().trim().to_ascii_lowercase();
        self.preferred_lang = raw;
        self
    }

    fn chapter_lang_query(&self) -> String {
        match self.preferred_lang.as_str() {
            "" | "all" | "multi" => "translatedLanguage[]=en&translatedLanguage[]=ar".to_string(),
            code if code.chars().all(|c| c.is_ascii_lowercase() || c == '-') => {
                format!("translatedLanguage[]={}", code)
            }
            _ => "translatedLanguage[]=en".to_string(),
        }
    }

    fn parse_chapter_item(&self, item: &Value, manga_id: &str) -> Option<Chapter> {
        let ch_id = item.get("id")?.as_str()?;
        let attrs = item.get("attributes")?;

        // Skip external-only chapters that host zero pages on MangaDex
        let pages_count = attrs.get("pages").and_then(|v| v.as_u64());
        let has_external = attrs
            .get("externalUrl")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty());
        if has_external && pages_count.unwrap_or(0) == 0 {
            return None;
        }
        if pages_count == Some(0) {
            return None;
        }

        let raw_num = attrs
            .get("chapter")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let ch_title = attrs.get("title").and_then(|v| v.as_str()).unwrap_or("").trim();
        let (label, number) = match raw_num {
            Some(num_str) => {
                let lbl = if ch_title.is_empty() {
                    format!("Chapter {}", num_str)
                } else {
                    format!("Ch. {} - {}", num_str, ch_title)
                };
                (lbl, num_str.parse::<f32>().ok())
            }
            None => {
                let lbl = if ch_title.is_empty() {
                    "Oneshot".to_string()
                } else {
                    format!("Oneshot - {}", ch_title)
                };
                (lbl, None)
            }
        };

        let mut ch = Chapter::new(
            ch_id.to_string(),
            manga_id.to_string(),
            label,
            number,
            "MANGADEX",
        );
        ch.upload_date = attrs
            .get("readableAt")
            .or_else(|| attrs.get("publishAt"))
            .or_else(|| attrs.get("updatedAt"))
            .and_then(|v| v.as_str())
            .and_then(parse_upload_date);
        Some(ch)
    }

    fn parse_manga_data(&self, data: &Value) -> Option<Manga> {
        let id = data.get("id")?.as_str()?.to_string();
        let attrs = data.get("attributes")?;
        let titles = attrs.get("title")?.as_object()?;
        let title = titles
            .get("en")
            .or_else(|| titles.get("ja-ro"))
            .or_else(|| titles.values().next())
            .and_then(|v| v.as_str())
            .unwrap_or("Untitled")
            .to_string();

        let desc_obj = attrs.get("description");
        let desc = desc_obj
            .and_then(|d| {
                if !self.preferred_lang.is_empty() && self.preferred_lang != "all" {
                    d.get(&self.preferred_lang)
                } else {
                    None
                }
            })
            .or_else(|| desc_obj.and_then(|d| d.get("en")))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();

        let orig_lang = attrs.get("originalLanguage").and_then(|l| l.as_str()).unwrap_or("");
        let is_manhwa = orig_lang == "ko" || orig_lang == "zh";

        let status = attrs.get("status").and_then(|s| s.as_str()).map(|s| match s {
            "ongoing" => "Ongoing".to_string(),
            "completed" => "Completed".to_string(),
            "hiatus" => "Hiatus".to_string(),
            "cancelled" => "Cancelled".to_string(),
            other => other.to_string(),
        });

        let mut cover_file = None;
        let mut author = None;
        let mut artist = None;
        if let Some(rels) = data.get("relationships").and_then(|r| r.as_array()) {
            for rel in rels {
                match rel.get("type").and_then(|t| t.as_str()) {
                    Some("cover_art") => {
                        cover_file = rel
                            .get("attributes")
                            .and_then(|a| a.get("fileName"))
                            .and_then(|f| f.as_str())
                            .map(String::from);
                    }
                    Some("author") if author.is_none() => {
                        author = rel
                            .get("attributes")
                            .and_then(|a| a.get("name"))
                            .and_then(|n| n.as_str())
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                    }
                    Some("artist") if artist.is_none() => {
                        artist = rel
                            .get("attributes")
                            .and_then(|a| a.get("name"))
                            .and_then(|n| n.as_str())
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                    }
                    _ => {}
                }
            }
        }

        let mut genres: Vec<String> = attrs
            .get("tags")
            .and_then(|t| t.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|tag| {
                        tag.get("attributes")
                            .and_then(|a| a.get("name"))
                            .and_then(|n| n.get("en").or_else(|| n.as_object().and_then(|m| m.values().next())))
                            .and_then(|s| s.as_str())
                            .map(|s| s.trim().to_string())
                    })
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if let Some(rating) = attrs.get("contentRating").and_then(|v| v.as_str()) {
            if matches!(rating, "erotica" | "pornographic")
                && !genres.iter().any(|g| g == "18+" || g.eq_ignore_ascii_case("nsfw"))
            {
                genres.push("18+".to_string());
            }
        }

        let cover_url = cover_file.map(|f| format!("https://uploads.mangadex.org/covers/{}/{}", id, f));
        let mut m = Manga::new(id, title, "MANGADEX");
        m.cover_url = cover_url;
        m.description = desc;
        m.author = author;
        m.artist = artist;
        m.status = status;
        m.genres = genres;
        m.is_manhwa = is_manhwa;
        m.enrich_manhwa_tags();
        Some(m)
    }

    async fn get_json(&self, url: &str) -> anyhow::Result<Value> {
        let resp = self
            .client
            .get(url)
            .header("User-Agent", "ZibraX-App/2.2.1 (https://github.com/zeravrix/ZibraX)")
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            anyhow::bail!("MangaDex returned HTTP {}: {}", status, text);
        }
        let root: Value = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("MangaDex JSON error: {} (body len {})", e, text.len()))?;
        Ok(root)
    }

    async fn fetch_list(&self, url: &str) -> anyhow::Result<MangaPageResult> {
        let root = self.get_json(url).await?;
        let items: Vec<Manga> = root
            .get("data")
            .and_then(|d| d.as_array())
            .map(|arr| arr.iter().filter_map(|v| self.parse_manga_data(v)).collect())
            .unwrap_or_default();
        let total = root.get("total").and_then(|v| v.as_u64()).unwrap_or(0);
        let offset = root.get("offset").and_then(|v| v.as_u64()).unwrap_or(0);
        let limit = root.get("limit").and_then(|v| v.as_u64()).unwrap_or(24);
        let has_next_page = !items.is_empty() && (total == 0 || offset + limit < total);
        Ok(MangaPageResult {
            has_next_page,
            items,
        })
    }
}

fn content_rating_query() -> &'static str {
    if cfg!(feature = "sfw-only") {
        "contentRating[]=safe"
    } else {
        "contentRating[]=safe&contentRating[]=suggestive"
    }
}

#[async_trait]
impl Source for MangaDexSource {
    fn id(&self) -> &str { "MANGADEX" }
    fn name(&self) -> &str { "MangaDex" }
    fn language(&self) -> &str { "en" }
    fn base_url(&self) -> &str { "https://mangadex.org" }
    fn priority_rank(&self) -> u32 { 1 }
    fn tags(&self) -> &[SourceTag] {
        &[
            SourceTag::English,
            SourceTag::MultiLang,
            SourceTag::Manhwa,
            SourceTag::Manga,
            SourceTag::OfficialApi,
            SourceTag::FastCdn,
            SourceTag::Popular,
            SourceTag::VerifiedWorking,
        ]
    }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let offset = (page.saturating_sub(1)) * 24;
        let url = format!(
            "{}/manga?limit=24&offset={}&includes[]=cover_art&{}&order[followedCount]=desc",
            self.api_url,
            offset,
            content_rating_query()
        );
        self.fetch_list(&url).await
    }

    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult> {
        let offset = (page.saturating_sub(1)) * 24;
        let url = format!(
            "{}/manga?limit=24&offset={}&includes[]=cover_art&{}&order[latestUploadedChapter]=desc",
            self.api_url,
            offset,
            content_rating_query()
        );
        self.fetch_list(&url).await
    }

    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult> {
        let offset = (page.saturating_sub(1)) * 24;
        let url = format!(
            "{}/manga?limit=24&offset={}&title={}&includes[]=cover_art&{}",
            self.api_url,
            offset,
            urlencoding::encode(query.trim()),
            content_rating_query()
        );
        self.fetch_list(&url).await
    }

    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga> {
        let url = format!(
            "{}/manga/{}?includes[]=cover_art&includes[]=author&includes[]=artist",
            self.api_url, manga.id
        );
        let root = self.get_json(&url).await?;
        if let Some(data) = root.get("data") {
            if let Some(m) = self.parse_manga_data(data) {
                return Ok(m);
            }
        }
        Ok(manga.clone())
    }

    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>> {
        let mut list = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let limit = 500usize;
        let mut offset = 0usize;
        let lang_q = self.chapter_lang_query();

        for _batch in 0..30 {
            let url = format!(
                "{}/manga/{}/feed?limit={}&offset={}&{}&order[chapter]=desc",
                self.api_url, manga.id, limit, offset, lang_q
            );
            let root = self.get_json(&url).await?;
            let Some(arr) = root.get("data").and_then(|d| d.as_array()) else {
                break;
            };
            if arr.is_empty() {
                break;
            }

            let mut added = 0usize;
            for item in arr {
                let Some(ch_id) = item.get("id").and_then(|v| v.as_str()) else { continue };
                if !seen.insert(ch_id.to_string()) {
                    continue;
                }
                if let Some(ch) = self.parse_chapter_item(item, &manga.id) {
                    list.push(ch);
                    added += 1;
                }
            }

            let total = root.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            offset += arr.len();
            if added == 0 && offset >= total {
                break;
            }
            if arr.len() < limit || (total > 0 && offset >= total) {
                break;
            }
        }
        Ok(list)
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>> {
        let url = format!("{}/at-home/server/{}", self.api_url, chapter.id);
        let root = self.get_json(&url).await?;
        let base_url = root
            .get("baseUrl")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("Missing MangaDex at-home baseUrl"))?;
        let ch_obj = root
            .get("chapter")
            .ok_or_else(|| anyhow::anyhow!("Missing MangaDex chapter payload"))?;
        let hash = ch_obj.get("hash").and_then(|v| v.as_str()).unwrap_or("");
        let files = ch_obj
            .get("data")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut pages = Vec::new();
        for (idx, f) in files.iter().enumerate() {
            if let Some(fname) = f.as_str() {
                let img_url = format!("{}/data/{}/{}", base_url, hash, fname);
                pages.push(MangaPage::new(idx, img_url, Some("https://mangadex.org/".to_string())));
            }
        }
        Ok(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_author_artist_status_and_preferred_lang() {
        let src = MangaDexSource::new(reqwest::Client::new()).with_language("ar");
        assert_eq!(src.chapter_lang_query(), "translatedLanguage[]=ar");

        let payload = json!({
            "id": "m-1",
            "attributes": {
                "title": { "en": "Test Manga" },
                "description": { "en": "EN desc", "ar": "AR desc" },
                "originalLanguage": "ko",
                "status": "hiatus",
                "tags": []
            },
            "relationships": [
                { "type": "author", "attributes": { "name": "Kim Author" } },
                { "type": "artist", "attributes": { "name": "Park Artist" } },
                { "type": "cover_art", "attributes": { "fileName": "cov.jpg" } }
            ]
        });
        let m = src.parse_manga_data(&payload).unwrap();
        assert_eq!(m.author.as_deref(), Some("Kim Author"));
        assert_eq!(m.artist.as_deref(), Some("Park Artist"));
        assert_eq!(m.status.as_deref(), Some("Hiatus"));
        assert_eq!(m.description, "AR desc");
    }

    #[test]
    fn labels_oneshot_and_skips_external_zero_page_chapters() {
        let src = MangaDexSource::new(reqwest::Client::new());
        let external = json!({
            "id": "c-ext",
            "attributes": { "chapter": "5", "externalUrl": "https://example.com/ch5", "pages": 0 }
        });
        assert!(src.parse_chapter_item(&external, "m-1").is_none());

        let oneshot = json!({
            "id": "c-one",
            "attributes": { "chapter": null, "title": "", "pages": 12 }
        });
        let ch = src.parse_chapter_item(&oneshot, "m-1").unwrap();
        assert_eq!(ch.title, "Oneshot");
        assert_eq!(ch.number, None);

        let oneshot_titled = json!({
            "id": "c-one2",
            "attributes": { "chapter": null, "title": "Pilot", "pages": 18 }
        });
        assert_eq!(
            src.parse_chapter_item(&oneshot_titled, "m-1").unwrap().title,
            "Oneshot - Pilot"
        );
    }
}
