use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manga {
    pub id: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub description: String,
    pub source_id: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub genres: Vec<String>,
    pub status: Option<String>,
    #[serde(default)]
    pub user_status: Option<String>,
    pub cached_chapter_count: Option<u32>,
    pub url: Option<String>,
    pub is_manhwa: bool,
}

pub const NSFW_EXPLICIT_WORDS: &[&str] = &[
    "18+", "+18", "nsfw", "hentai", "erotica", "erotic", "ecchi", "uncensored", "doujin",
    "futanari", "pornhwa", "manhwa18", "manga18", "webtoon18", "yaoi", "hanime", "dewasa",
    "للكبار", "اباحي",
];

pub const NSFW_TAG_WORDS: &[&str] = &[
    "r18", "xxx", "smut", "porn", "adult", "mature", "milf", "yuri", "bara",
];

pub const NSFW_SOURCE_HOSTS: &[&str] = &[
    "nhentai", "hitomi", "imhentai", "e-hentai", "exhentai", "simply-hentai", "asmhentai",
    "wnacg", "18comic", "jmcomic", "comic18", "multporn", "8muses", "luscious", "pururin",
    "tsumino", "allporncomic", "myreadingmanga", "toomics", "harimanga", "toonily",
    "templetoons", "hiperdex", "manhwaden", "manytoon",
];

pub fn contains_whole_word(haystack_lower: &str, needle: &str) -> bool {
    for (idx, _) in haystack_lower.match_indices(needle) {
        let before_ok = haystack_lower[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack_lower[idx + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

pub fn is_nsfw_source_text(id: &str, name: &str, base_url: &str) -> bool {
    let combined = format!("{} {} {}", id, name, base_url).to_lowercase();
    NSFW_EXPLICIT_WORDS
        .iter()
        .chain(NSFW_TAG_WORDS.iter())
        .chain(NSFW_SOURCE_HOSTS.iter())
        .any(|k| contains_whole_word(&combined, k))
}

impl Manga {
    pub fn new(id: impl Into<String>, title: impl Into<String>, source_id: impl Into<String>) -> Self {
        let id_str = id.into();
        let title_str = title.into();
        let src_str = source_id.into();
        let is_manhwa = Self::detect_manhwa(&title_str, &id_str, &[]);
        Self {
            id: id_str.clone(),
            title: title_str,
            cover_url: None,
            description: String::new(),
            source_id: src_str,
            author: None,
            artist: None,
            genres: if is_manhwa {
                vec!["Manhwa".to_string(), "Webtoon".to_string()]
            } else {
                Vec::new()
            },
            status: None,
            user_status: None,
            cached_chapter_count: None,
            url: Some(id_str),
            is_manhwa,
        }
    }

    pub fn detect_manhwa(title: &str, url: &str, genres: &[String]) -> bool {
        let keywords = [
            "manhwa", "webtoon", "manhua", "long strip", "full color", "korean",
            "مانهوا", "مانهو", "ويبتون", "ويب تون", "كوري", "صيني",
        ];
        let combined = format!(
            "{} {} {}",
            title.to_lowercase(),
            url.to_lowercase(),
            genres.join(" ").to_lowercase()
        );
        keywords.iter().any(|k| combined.contains(k))
    }

    pub fn enrich_manhwa_tags(&mut self) {
        if Self::detect_manhwa(&self.title, self.url.as_deref().unwrap_or(&self.id), &self.genres) {
            self.is_manhwa = true;
            if !self.genres.iter().any(|g| g.eq_ignore_ascii_case("Manhwa")) {
                self.genres.push("Manhwa".to_string());
            }
            if !self.genres.iter().any(|g| g.eq_ignore_ascii_case("Webtoon")) {
                self.genres.push("Webtoon".to_string());
            }
        }
    }

    pub fn is_nsfw(&self) -> bool {
        let title_lower = self.title.to_lowercase();
        if NSFW_EXPLICIT_WORDS
            .iter()
            .any(|k| contains_whole_word(&title_lower, k))
        {
            return true;
        }
        let genres_lower = self.genres.join(" ").to_lowercase();
        if NSFW_EXPLICIT_WORDS
            .iter()
            .chain(NSFW_TAG_WORDS.iter())
            .any(|k| contains_whole_word(&genres_lower, k))
        {
            return true;
        }
        let meta_lower = format!(
            "{} {}",
            self.url.as_deref().unwrap_or(&self.id),
            self.source_id
        )
        .to_lowercase();
        NSFW_EXPLICIT_WORDS
            .iter()
            .chain(NSFW_TAG_WORDS.iter())
            .chain(NSFW_SOURCE_HOSTS.iter())
            .any(|k| contains_whole_word(&meta_lower, k))
    }
}


#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chapter {
    pub id: String,
    pub manga_id: String,
    pub title: String,
    pub number: Option<f32>,
    pub source_id: String,
    pub volume: Option<i32>,
    pub scanlator: Option<String>,
    pub upload_date: Option<i64>,
    pub url: Option<String>,
    pub is_locked: bool,
}

impl Chapter {
    pub fn new(
        id: impl Into<String>,
        manga_id: impl Into<String>,
        title: impl Into<String>,
        number: Option<f32>,
        source_id: impl Into<String>,
    ) -> Self {
        let id_str = id.into();
        Self {
            id: id_str.clone(),
            manga_id: manga_id.into(),
            title: title.into(),
            number,
            source_id: source_id.into(),
            volume: None,
            scanlator: None,
            upload_date: None,
            url: Some(id_str),
            is_locked: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MangaPage {
    pub index: usize,
    pub image_url: String,
    pub referer: Option<String>,
    pub headers: HashMap<String, String>,
    pub is_chapter_end: bool,
    pub chapter_label: Option<String>,
}

impl MangaPage {
    pub fn new(index: usize, image_url: impl Into<String>, referer: Option<String>) -> Self {
        let mut headers = HashMap::new();
        if let Some(ref r) = referer {
            headers.insert("Referer".to_string(), r.clone());
        }
        headers.insert(
            "Accept".to_string(),
            "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8".to_string(),
        );
        Self {
            index,
            image_url: image_url.into(),
            referer,
            headers,
            is_chapter_end: false,
            chapter_label: None,
        }
    }

    pub fn with_headers(mut self, extra: HashMap<String, String>) -> Self {
        for (k, v) in extra {
            self.headers.insert(k, v);
        }
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReadingProgress {
    pub manga_id: String,
    pub chapter_id: String,
    pub page_index: usize,
    #[serde(default)]
    pub total_pages: Option<usize>,
    pub scroll_offset_y: f32,
    pub chapter_number: Option<f32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceTag {
    Manhwa,
    Webtoon,
    Manga,
    Manhua,
    Arabic,
    English,
    French,
    Spanish,
    Korean,
    Japanese,
    MultiLang,
    OfficialApi,
    FastCdn,
    VerifiedWorking,
    Popular,
    SelfHosted,
    LocalStorage,
    CloudflareProtected,
    EcdhEncrypted,
    Nsfw,
}

impl SourceTag {
    pub fn label(&self) -> &'static str {
        match self {
            SourceTag::Manhwa => "MANHWA",
            SourceTag::Webtoon => "WEBTOON",
            SourceTag::Manga => "MANGA",
            SourceTag::Manhua => "MANHUA",
            SourceTag::Arabic => "ARABIC",
            SourceTag::English => "ENGLISH",
            SourceTag::French => "FRENCH",
            SourceTag::Spanish => "SPANISH",
            SourceTag::Korean => "KOREAN",
            SourceTag::Japanese => "JAPANESE",
            SourceTag::MultiLang => "MULTI",
            SourceTag::OfficialApi => "JSON API",
            SourceTag::FastCdn => "FAST CDN",
            SourceTag::VerifiedWorking => "VERIFIED",
            SourceTag::Popular => "HOT",
            SourceTag::SelfHosted => "SELF-HOSTED",
            SourceTag::LocalStorage => "LOCAL",
            SourceTag::CloudflareProtected => "CF-GUARD",
            SourceTag::EcdhEncrypted => "ECDH-AES",
            SourceTag::Nsfw => "18+ NSFW",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatalogSortMode {
    RecommendedOrder,
    PinnedFirst,
    FastestLatency,
    Alphabetical,
    LanguageGroup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedChapter {
    pub manga_id: String,
    pub source_id: String,
    pub manga_title: String,
    pub manga_cover_url: Option<String>,
    pub chapter_id: String,
    pub chapter_title: String,
    pub number: Option<f32>,
    pub directory: PathBuf,
    pub page_count: usize,
    pub downloaded_at: i64,
    pub archive_path: Option<PathBuf>,
}

/// Lightweight on-disk Feed metadata entry cached up to 30 days (no chapter pages stored).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedCacheEntry {
    pub manga_id: String,
    pub source_id: String,
    pub manga_title: String,
    pub cover_url: Option<String>,
    pub manga_url: Option<String>,
    pub chapter_id: String,
    pub chapter_title: String,
    pub chapter_number: Option<f32>,
    pub upload_date: Option<i64>,
    pub chapter_url: Option<String>,
    pub cached_at: i64,
}

/// Aggregated per-manga progress used to keep UI percentages reactive to new chapters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaProgressSummary {
    pub cached_chapter_count: Option<u32>,
    pub read_chapters: usize,
    pub page_index: usize,
    pub total_pages: Option<usize>,
}
