use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
#[cfg(target_os = "linux")]
pub const DEFAULT_PLATFORM: &str = "\"Linux\"";

#[cfg(not(target_os = "linux"))]
pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
#[cfg(not(target_os = "linux"))]
pub const DEFAULT_PLATFORM: &str = "\"Windows\"";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    Dark,
    Amoled,
    Light,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppLanguage {
    English,
    Arabic,
    French,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReaderModePreference {
    Vertical,
    Single,
    Double,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationLevel {
    #[serde(alias = "Full")]
    Smooth,
    Reduced,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorTheme {
    Totoro,
    Monet,
    Expressive,
    Miku,
    Asuka,
    Mion,
    Rikka,
    Sakura,
    Mamimi,
    Kanade,
    #[serde(alias = "Orange")]
    Itsuka,
    AmoledVoid,
    HighContrast,
}

impl ColorTheme {
    pub const ALL: &'static [ColorTheme] = &[
        ColorTheme::Totoro,
        ColorTheme::Monet,
        ColorTheme::Expressive,
        ColorTheme::Miku,
        ColorTheme::Asuka,
        ColorTheme::Mion,
        ColorTheme::Rikka,
        ColorTheme::Sakura,
        ColorTheme::Mamimi,
        ColorTheme::Kanade,
        ColorTheme::Itsuka,
        ColorTheme::AmoledVoid,
        ColorTheme::HighContrast,
    ];

    pub fn id(&self) -> &'static str {
        match self {
            ColorTheme::Totoro => "totoro",
            ColorTheme::Monet => "monet",
            ColorTheme::Expressive => "expressive",
            ColorTheme::Miku => "miku",
            ColorTheme::Asuka => "asuka",
            ColorTheme::Mion => "mion",
            ColorTheme::Rikka => "rikka",
            ColorTheme::Sakura => "sakura",
            ColorTheme::Mamimi => "mamimi",
            ColorTheme::Kanade => "kanade",
            ColorTheme::Itsuka => "itsuka",
            ColorTheme::AmoledVoid => "amoled",
            ColorTheme::HighContrast => "mono",
        }
    }
}

pub fn default_pinned_source_ids() -> HashSet<String> {
    [
        "MANGADEX",
        "MANGASWAT",
        "AZORA",
        "TEAMX",
        "MANGALEK",
        "MANGASPARK",
        "DILAR",
        "HIJALA",
        "ASURASCANS",
        "FLAMESCANS",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme: AppTheme,
    pub color_theme: ColorTheme,
    pub language: AppLanguage,
    pub reader_mode: ReaderModePreference,
    pub reading_direction: String,
    pub fit_to_width: bool,
    pub seam_trim_px: u32,
    pub preferred_source_language: String,
    pub infinite_chapter_scroll: bool,
    pub preload_pages_ahead: usize,
    pub ram_cache_budget_mb: usize,
    #[serde(alias = "disk_cache_budget_mb")]
    pub max_cache_size_mb: usize,
    pub max_concurrent_downloads: usize,
    pub custom_user_agent: String,
    pub nsfw_enabled: bool,
    pub animation_level: AnimationLevel,
    #[serde(default = "default_pinned_source_ids")]
    pub pinned_source_ids: HashSet<String>,
    pub custom_source_domains: HashMap<String, String>,
    pub custom_source_cookies: HashMap<String, String>,
    #[serde(default)]
    pub custom_source_user_agents: HashMap<String, String>,
    pub komga_server_url: String,
    pub komga_api_key: String,
    pub kavita_server_url: String,
    pub kavita_api_key: String,
    #[serde(default = "default_true")]
    pub onboarding_completed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: AppTheme::Dark,
            color_theme: ColorTheme::Totoro,
            language: AppLanguage::English,
            reader_mode: ReaderModePreference::Vertical,
            reading_direction: "LTR".to_string(),
            fit_to_width: true,
            seam_trim_px: 0,
            preferred_source_language: "ALL".to_string(),
            infinite_chapter_scroll: true,
            preload_pages_ahead: 5,
            ram_cache_budget_mb: 192,
            max_cache_size_mb: 1024,
            max_concurrent_downloads: 4,
            custom_user_agent: DEFAULT_USER_AGENT.to_string(),
            nsfw_enabled: false,
            animation_level: AnimationLevel::Smooth,
            pinned_source_ids: default_pinned_source_ids(),
            custom_source_domains: HashMap::new(),
            custom_source_cookies: HashMap::new(),
            custom_source_user_agents: HashMap::new(),
            komga_server_url: String::new(),
            komga_api_key: String::new(),
            kavita_server_url: String::new(),
            kavita_api_key: String::new(),
            onboarding_completed: false,
        }
    }
}

impl AppSettings {
    pub fn cache_budget_bytes(&self) -> u64 {
        (self.max_cache_size_mb.max(64) as u64) * 1024 * 1024
    }

    #[cfg(feature = "sfw-only")]
    pub fn enforce_sfw_policy(&mut self) {
        self.nsfw_enabled = false;
        self.pinned_source_ids
            .retain(|id| !crate::is_nsfw_source_text(id, id, ""));
    }

    #[cfg(not(feature = "sfw-only"))]
    pub fn enforce_sfw_policy(&mut self) {}
}

pub struct AppSettingsStore {
    file_path: PathBuf,
    write_lock: Arc<Mutex<()>>,
}

impl AppSettingsStore {
    pub fn new(app_dir: &Path) -> Self {
        let _ = fs::create_dir_all(app_dir);
        Self {
            file_path: app_dir.join("zibra_settings.json"),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    fn read_or_default_locked(&self) -> AppSettings {
        if let Ok(text) = fs::read_to_string(&self.file_path) {
            if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&text) {
                let was_amoled = raw
                    .get("is_amoled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if let Ok(mut parsed) = serde_json::from_value::<AppSettings>(raw) {
                    if was_amoled && parsed.theme != AppTheme::Amoled {
                        parsed.theme = AppTheme::Amoled;
                    }
                    parsed.enforce_sfw_policy();
                    return parsed;
                }
            }
        }
        let mut default = AppSettings::default();
        default.enforce_sfw_policy();
        let _ = self.write_locked(&default);
        default
    }

    fn write_locked(&self, settings: &AppSettings) -> anyhow::Result<()> {
        if let Some(parent) = self.file_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(settings)?;
        let tmp = self.file_path.with_extension("json.part");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &self.file_path)?;
        Ok(())
    }

    pub fn load(&self) -> AppSettings {
        let _g = self.write_lock.lock();
        self.read_or_default_locked()
    }

    pub fn save(&self, settings: &AppSettings) -> anyhow::Result<()> {
        let _g = self.write_lock.lock();
        let mut sanitized = settings.clone();
        sanitized.enforce_sfw_policy();
        self.write_locked(&sanitized)
    }

    /// Atomically load, mutate, and persist settings under the store write lock.
    pub fn update<F>(&self, mutate: F) -> anyhow::Result<AppSettings>
    where
        F: FnOnce(&mut AppSettings),
    {
        let _g = self.write_lock.lock();
        let mut settings = self.read_or_default_locked();
        mutate(&mut settings);
        settings.enforce_sfw_policy();
        self.write_locked(&settings)?;
        Ok(settings)
    }
}
