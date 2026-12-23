pub mod archive;
pub mod backup;
pub mod cache;
pub mod downloader;
pub mod library;
pub mod models;
pub mod session;
pub mod settings;

pub use archive::{natural_cmp, ArchiveImage, ChapterArchive};
pub use backup::BackupManager;
pub use cache::{CacheKind, CacheLevel, CacheStats, CACHE_REVALIDATE_AFTER_MS, CACHE_TTL_72H_MS};
pub use downloader::{
    build_image_referers, detect_image_ext, fetch_image_with_referers, is_html_or_challenge,
    is_transport_failure, DesktopDownloader, DownloadJobState, DownloadStatus, MAX_SAFE_IMAGE_BYTES,
};
pub use library::{HistoryEntry, LibraryStore, MigrationReport};
pub use models::*;
pub use session::*;
pub use settings::*;
