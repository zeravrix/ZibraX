use crate::library::LibraryStore;
use crate::settings::AppSettings;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

static BACKUP_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct BackupManager {
    root: PathBuf,
}

impl BackupManager {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    fn temp_path(&self, label: &str) -> PathBuf {
        let seq = BACKUP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        self.root
            .join(format!(".zibra_{}_{}_{}.tmp", label, std::process::id(), seq))
    }

    pub fn export_backup(&self, library: &LibraryStore, target: &Path) -> anyhow::Result<PathBuf> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(&self.root)?;

        let tmp_db = self.temp_path("export_db");
        let snapshot_res = library.export_snapshot(&tmp_db);
        if let Err(e) = snapshot_res {
            let _ = fs::remove_file(&tmp_db);
            return Err(e);
        }
        let db_bytes = fs::read(&tmp_db);
        let _ = fs::remove_file(&tmp_db);
        let db_bytes = db_bytes?;

        let file = File::create(target)?;
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("zibra_library.sqlite3", options)?;
        zip.write_all(&db_bytes)?;

        let settings_path = self.root.join("zibra_settings.json");
        if settings_path.is_file() {
            let bytes = fs::read(&settings_path)?;
            zip.start_file("zibra_settings.json", options)?;
            zip.write_all(&bytes)?;
        }

        zip.finish()?;
        Ok(target.to_path_buf())
    }

    pub fn import_backup(&self, library: &LibraryStore, archive_path: &Path) -> anyhow::Result<usize> {
        let file = File::open(archive_path)?;
        let mut zip = ZipArchive::new(file)?;
        let mut restored = 0usize;

        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            let name = entry.name().to_string();
            if name == "zibra_library.sqlite3" {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                let tmp_db = self.temp_path("import_db");
                fs::write(&tmp_db, &buf)?;
                let res = library.restore_from_snapshot(&tmp_db);
                let _ = fs::remove_file(&tmp_db);
                res?;
                restored += 1;
            } else if name == "zibra_settings.json" {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                serde_json::from_slice::<AppSettings>(&buf)?;
                let dest = self.root.join("zibra_settings.json");
                let tmp_settings = self.temp_path("import_settings");
                fs::write(&tmp_settings, &buf)?;
                fs::rename(&tmp_settings, &dest)?;
                restored += 1;
            }
        }
        Ok(restored)
    }
}
