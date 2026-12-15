pub mod catalog;
pub mod engines;
pub mod extractor;
pub mod registry;

use async_trait::async_trait;
use zibra_core::{Chapter, Manga, MangaPage, SourceTag};

pub use registry::LiveSourceRegistry;

#[derive(Debug, Clone)]
pub struct MangaPageResult {
    pub items: Vec<Manga>,
    pub has_next_page: bool,
}

#[derive(Debug, Clone)]
pub struct ChapterBatch {
    pub chapters: Vec<Chapter>,
    pub incomplete: bool,
}

#[async_trait]
pub trait Source: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn language(&self) -> &str;
    fn base_url(&self) -> &str;
    fn priority_rank(&self) -> u32;
    fn tags(&self) -> &[SourceTag];

    fn is_nsfw(&self) -> bool {
        if self.tags().contains(&SourceTag::Nsfw) {
            return true;
        }
        zibra_core::is_nsfw_source_text(self.id(), self.name(), self.base_url())
    }

    fn icon_url(&self) -> String {
        let Ok(parsed) = url::Url::parse(self.base_url()) else {
            return String::new();
        };
        let Some(host) = parsed.host_str() else {
            return String::new();
        };
        if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" {
            return String::new();
        }
        match parsed.port() {
            Some(p) => format!("{}://{}:{}/favicon.ico", parsed.scheme(), host, p),
            None => format!("{}://{}/favicon.ico", parsed.scheme(), host),
        }
    }

    async fn popular(&self, page: u32) -> anyhow::Result<MangaPageResult>;
    async fn latest(&self, page: u32) -> anyhow::Result<MangaPageResult>;
    async fn search(&self, page: u32, query: &str) -> anyhow::Result<MangaPageResult>;
    async fn details(&self, manga: &Manga) -> anyhow::Result<Manga>;
    async fn chapters(&self, manga: &Manga) -> anyhow::Result<Vec<Chapter>>;

    async fn chapters_streamed(
        &self,
        manga: &Manga,
        on_chunk: &(dyn Fn(Vec<Chapter>) + Send + Sync),
    ) -> anyhow::Result<ChapterBatch> {
        let chapters = self.chapters(manga).await?;
        if !chapters.is_empty() {
            on_chunk(chapters.clone());
        }
        Ok(ChapterBatch {
            chapters,
            incomplete: false,
        })
    }

    async fn pages(&self, chapter: &Chapter) -> anyhow::Result<Vec<MangaPage>>;
}
