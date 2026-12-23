use crate::library::LibraryStore;
use crate::models::{Chapter, Manga};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

/// Single 72-hour expiry constant for non-favourite / occasional cache items (measured from last access).
pub const CACHE_TTL_72H_MS: i64 = 72 * 60 * 60 * 1000;
/// Background revalidation threshold (1 hour).
pub const CACHE_REVALIDATE_AFTER_MS: i64 = 60 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(i32)]
pub enum CacheLevel {
    Session = 0,
    Ttl72h = 1,
    Permanent = 2,
}

impl CacheLevel {
    pub fn from_i32(val: i32) -> Self {
        match val {
            2.. => Self::Permanent,
            1 => Self::Ttl72h,
            _ => Self::Session,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    Details,
    Chapters,
    Cover,
    Page,
    Catalog,
    Icon,
}

impl CacheKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Details => "details",
            Self::Chapters => "chapters",
            Self::Cover => "cover",
            Self::Page => "page",
            Self::Catalog => "catalog",
            Self::Icon => "icon",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheStats {
    pub used_bytes: u64,
    pub max_bytes: u64,
    pub item_count: usize,
    pub session_count: usize,
    pub ttl_count: usize,
    pub permanent_count: usize,
}

impl LibraryStore {
    pub fn cache_key(kind: CacheKind, id_or_url: &str) -> String {
        format!("{}:{}", kind.as_str(), id_or_url)
    }

    pub fn resolve_manga_cache_level(
        &self,
        manga_id: &str,
        source_id: &str,
        pinned_sources: &HashSet<String>,
    ) -> CacheLevel {
        let conn = self.conn.lock();
        Self::resolve_manga_cache_level_locked(&conn, manga_id, source_id, pinned_sources)
    }

    pub fn resolve_browse_cache_level(
        source_id: Option<&str>,
        pinned_sources: &HashSet<String>,
    ) -> CacheLevel {
        match source_id {
            Some(sid)
                if sid.is_empty()
                    || sid == "LOCAL_FILES"
                    || sid == "KOMGA"
                    || sid == "KAVITA"
                    || pinned_sources.contains(sid) =>
            {
                CacheLevel::Ttl72h
            }
            None => CacheLevel::Ttl72h,
            Some(_) => CacheLevel::Session,
        }
    }

    pub(crate) fn resolve_manga_cache_level_locked(
        conn: &Connection,
        manga_id: &str,
        source_id: &str,
        pinned_sources: &HashSet<String>,
    ) -> CacheLevel {
        let is_fav = conn
            .query_row(
                "SELECT 1 FROM library_manga WHERE id = ?1",
                params![manga_id],
                |_| Ok(true),
            )
            .optional()
            .unwrap_or(None)
            .unwrap_or(false);
        if is_fav {
            return CacheLevel::Permanent;
        }
        let has_progress = conn
            .query_row(
                "SELECT 1 FROM reading_progress WHERE manga_id = ?1
                 UNION ALL
                 SELECT 1 FROM chapter_progress WHERE manga_id = ?1
                 LIMIT 1",
                params![manga_id],
                |_| Ok(true),
            )
            .optional()
            .unwrap_or(None)
            .unwrap_or(false);
        if has_progress {
            return CacheLevel::Ttl72h;
        }
        let _ = source_id;
        let _ = pinned_sources;
        // Opened (or browsing from unpinned source) without reading or favouriting stays Session.
        CacheLevel::Session
    }

    pub(crate) fn promote_manga_cache_locked(conn: &Connection, manga_id: &str, min_level: CacheLevel) {
        let _ = conn.execute(
            "UPDATE cache_entries SET level = MAX(level, ?1) WHERE manga_id = ?2",
            params![min_level as i32, manga_id],
        );
    }

    pub(crate) fn demote_unfavorited_cache_locked(conn: &Connection, manga_id: &str) {
        let has_progress = conn
            .query_row(
                "SELECT 1 FROM reading_progress WHERE manga_id = ?1
                 UNION ALL
                 SELECT 1 FROM chapter_progress WHERE manga_id = ?1
                 LIMIT 1",
                params![manga_id],
                |_| Ok(true),
            )
            .optional()
            .unwrap_or(None)
            .unwrap_or(false);
        let next_level = if has_progress {
            CacheLevel::Ttl72h as i32
        } else {
            CacheLevel::Session as i32
        };
        let _ = conn.execute(
            "UPDATE cache_entries SET level = ?1 WHERE manga_id = ?2",
            params![next_level, manga_id],
        );
    }

    pub fn get_cached_details(&self, manga_id: &str, now_ms: i64) -> Option<(Manga, i64)> {
        let key = Self::cache_key(CacheKind::Details, manga_id);
        let conn = self.conn.lock();
        let row: Option<(String, i64, i32, i64)> = conn
            .query_row(
                "SELECT payload_json, fetched_at, level, last_accessed FROM cache_entries
                 WHERE cache_key = ?1 AND payload_json IS NOT NULL",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (json, fetched_at, level_i, last_accessed) = row?;
        if CacheLevel::from_i32(level_i) == CacheLevel::Ttl72h
            && now_ms.saturating_sub(last_accessed) > CACHE_TTL_72H_MS
        {
            return None;
        }
        let manga: Manga = serde_json::from_str(&json).ok()?;
        let _ = conn.execute(
            "UPDATE cache_entries SET last_accessed = ?1 WHERE cache_key = ?2",
            params![now_ms, key],
        );
        Some((manga, fetched_at))
    }

    pub fn put_cached_details(&self, manga: &Manga, level: CacheLevel, now_ms: i64) {
        let Ok(json) = serde_json::to_string(manga) else {
            return;
        };
        let key = Self::cache_key(CacheKind::Details, &manga.id);
        let size_bytes = json.len() as i64;
        let conn = self.conn.lock();
        let _ = conn.execute(
            "INSERT INTO cache_entries (cache_key, kind, manga_id, source_id, level, payload_json, file_path, size_bytes, fetched_at, last_accessed)
             VALUES (?1, 'details', ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?7)
             ON CONFLICT(cache_key) DO UPDATE SET
                 source_id = excluded.source_id,
                 level = MAX(cache_entries.level, excluded.level),
                 payload_json = excluded.payload_json,
                 size_bytes = excluded.size_bytes,
                 fetched_at = excluded.fetched_at,
                 last_accessed = excluded.last_accessed",
            params![key, manga.id, manga.source_id, level as i32, json, size_bytes, now_ms],
        );
    }

    pub fn get_cached_chapters(&self, manga_id: &str, now_ms: i64) -> Option<(Vec<Chapter>, i64)> {
        let key = Self::cache_key(CacheKind::Chapters, manga_id);
        let conn = self.conn.lock();
        let meta: Option<(i64, i32, i64)> = conn
            .query_row(
                "SELECT fetched_at, level, last_accessed FROM cache_entries WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (fetched_at, level_i, last_accessed) = meta?;
        if CacheLevel::from_i32(level_i) == CacheLevel::Ttl72h
            && now_ms.saturating_sub(last_accessed) > CACHE_TTL_72H_MS
        {
            return None;
        }
        let mut stmt = conn
            .prepare(
                "SELECT chapter_id, manga_id, title, number, source_id, volume, scanlator, upload_date, url, is_locked
                 FROM cached_chapters
                 WHERE manga_id = ?1
                 ORDER BY position ASC",
            )
            .ok()?;
        let chapters: Vec<Chapter> = stmt
            .query_map(params![manga_id], |r| {
                Ok(Chapter {
                    id: r.get(0)?,
                    manga_id: r.get(1)?,
                    title: r.get(2)?,
                    number: r.get::<_, Option<f64>>(3)?.map(|n| n as f32),
                    source_id: r.get(4)?,
                    volume: r.get(5)?,
                    scanlator: r.get(6)?,
                    upload_date: r.get(7)?,
                    url: r.get(8)?,
                    is_locked: r.get::<_, i32>(9)? != 0,
                })
            })
            .ok()?
            .filter_map(Result::ok)
            .collect();
        if chapters.is_empty() {
            return None;
        }
        let _ = conn.execute(
            "UPDATE cache_entries SET last_accessed = ?1 WHERE cache_key = ?2",
            params![now_ms, key],
        );
        Some((chapters, fetched_at))
    }

    pub fn put_cached_chapters(
        &self,
        manga_id: &str,
        source_id: &str,
        chapters: &[Chapter],
        level: CacheLevel,
        now_ms: i64,
    ) {
        if chapters.is_empty() {
            return;
        }
        let key = Self::cache_key(CacheKind::Chapters, manga_id);
        let approx_bytes: i64 = chapters
            .iter()
            .map(|c| (c.id.len() + c.title.len() + c.url.as_deref().map_or(0, str::len) + 64) as i64)
            .sum();
        let mut conn = self.conn.lock();
        let Ok(tx) = conn.transaction() else {
            return;
        };
        let _ = tx.execute(
            "DELETE FROM cached_chapters WHERE manga_id = ?1",
            params![manga_id],
        );
        if let Ok(mut stmt) = tx.prepare(
            "INSERT INTO cached_chapters (manga_id, chapter_id, title, number, source_id, volume, scanlator, upload_date, url, is_locked, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        ) {
            for (pos, ch) in chapters.iter().enumerate() {
                let _ = stmt.execute(params![
                    manga_id,
                    ch.id,
                    ch.title,
                    ch.number.map(|n| n as f64),
                    ch.source_id,
                    ch.volume,
                    ch.scanlator,
                    ch.upload_date,
                    ch.url,
                    if ch.is_locked { 1 } else { 0 },
                    pos as i64,
                ]);
            }
        }
        let _ = tx.execute(
            "INSERT INTO cache_entries (cache_key, kind, manga_id, source_id, level, payload_json, file_path, size_bytes, fetched_at, last_accessed)
             VALUES (?1, 'chapters', ?2, ?3, ?4, NULL, NULL, ?5, ?6, ?6)
             ON CONFLICT(cache_key) DO UPDATE SET
                 source_id = excluded.source_id,
                 level = MAX(cache_entries.level, excluded.level),
                 size_bytes = excluded.size_bytes,
                 fetched_at = excluded.fetched_at,
                 last_accessed = excluded.last_accessed",
            params![key, manga_id, source_id, level as i32, approx_bytes, now_ms],
        );
        let _ = tx.commit();
    }

    pub fn get_cached_catalog(&self, source_id: &str, now_ms: i64) -> Option<(String, i64)> {
        let key = Self::cache_key(CacheKind::Catalog, source_id);
        let conn = self.conn.lock();
        let row: Option<(String, i64, i32, i64)> = conn
            .query_row(
                "SELECT payload_json, fetched_at, level, last_accessed FROM cache_entries
                 WHERE cache_key = ?1 AND payload_json IS NOT NULL",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (json, fetched_at, level_i, last_accessed) = row?;
        if CacheLevel::from_i32(level_i) == CacheLevel::Ttl72h
            && now_ms.saturating_sub(last_accessed) > CACHE_TTL_72H_MS
        {
            return None;
        }
        let _ = conn.execute(
            "UPDATE cache_entries SET last_accessed = ?1 WHERE cache_key = ?2",
            params![now_ms, key],
        );
        Some((json, fetched_at))
    }

    pub fn put_cached_catalog(
        &self,
        source_id: &str,
        payload_json: &str,
        level: CacheLevel,
        now_ms: i64,
    ) {
        let key = Self::cache_key(CacheKind::Catalog, source_id);
        let size_bytes = payload_json.len() as i64;
        let conn = self.conn.lock();
        let _ = conn.execute(
            "INSERT INTO cache_entries (cache_key, kind, manga_id, source_id, level, payload_json, file_path, size_bytes, fetched_at, last_accessed)
             VALUES (?1, 'catalog', NULL, ?2, ?3, ?4, NULL, ?5, ?6, ?6)
             ON CONFLICT(cache_key) DO UPDATE SET
                 level = MAX(cache_entries.level, excluded.level),
                 payload_json = excluded.payload_json,
                 size_bytes = excluded.size_bytes,
                 fetched_at = excluded.fetched_at,
                 last_accessed = excluded.last_accessed",
            params![key, source_id, level as i32, payload_json, size_bytes, now_ms],
        );
    }

    pub fn touch_cache_entry(&self, kind: CacheKind, id_or_url: &str, now_ms: i64) {
        let key = Self::cache_key(kind, id_or_url);
        let conn = self.conn.lock();
        let _ = conn.execute(
            "UPDATE cache_entries SET last_accessed = ?1 WHERE cache_key = ?2",
            params![now_ms, key],
        );
    }

    pub fn get_cached_file_entry(
        &self,
        kind: CacheKind,
        id_or_url: &str,
        now_ms: i64,
    ) -> Option<(PathBuf, i64)> {
        let key = Self::cache_key(kind, id_or_url);
        let conn = self.conn.lock();
        let row: Option<(Option<String>, i64, i32, i64)> = conn
            .query_row(
                "SELECT file_path, fetched_at, level, last_accessed FROM cache_entries WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .ok()
            .flatten();
        let (rel_opt, fetched_at, level_i, last_accessed) = row?;
        if CacheLevel::from_i32(level_i) == CacheLevel::Ttl72h
            && now_ms.saturating_sub(last_accessed) > CACHE_TTL_72H_MS
        {
            return None;
        }
        let rel = rel_opt?;
        let full = self.root.join("cache").join(&rel);
        if !full.is_file() {
            return None;
        }
        let _ = conn.execute(
            "UPDATE cache_entries SET last_accessed = ?1 WHERE cache_key = ?2",
            params![now_ms, key],
        );
        Some((full, fetched_at))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn put_cached_file_entry(
        &self,
        kind: CacheKind,
        id_or_url: &str,
        rel_file_path: &str,
        size_bytes: u64,
        manga_id: Option<&str>,
        source_id: Option<&str>,
        level: CacheLevel,
        now_ms: i64,
    ) {
        let key = Self::cache_key(kind, id_or_url);
        let conn = self.conn.lock();
        let effective_level = match manga_id {
            Some(mid) => {
                let is_fav = conn
                    .query_row(
                        "SELECT 1 FROM library_manga WHERE id = ?1",
                        params![mid],
                        |_| Ok(true),
                    )
                    .optional()
                    .unwrap_or(None)
                    .unwrap_or(false);
                if is_fav {
                    CacheLevel::Permanent
                } else {
                    level
                }
            }
            None => level,
        };
        let _ = conn.execute(
            "INSERT INTO cache_entries (cache_key, kind, manga_id, source_id, level, payload_json, file_path, size_bytes, fetched_at, last_accessed)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?8)
             ON CONFLICT(cache_key) DO UPDATE SET
                 manga_id = COALESCE(excluded.manga_id, cache_entries.manga_id),
                 source_id = COALESCE(excluded.source_id, cache_entries.source_id),
                 level = MAX(cache_entries.level, excluded.level),
                 file_path = excluded.file_path,
                 size_bytes = excluded.size_bytes,
                 fetched_at = excluded.fetched_at,
                 last_accessed = excluded.last_accessed",
            params![
                key,
                kind.as_str(),
                manga_id,
                source_id,
                effective_level as i32,
                rel_file_path,
                size_bytes as i64,
                now_ms,
            ],
        );
    }

    fn delete_cache_rows_locked(&self, conn: &Connection, rows: &[(String, String, Option<String>, Option<String>)]) {
        let cache_dir = self.root.join("cache");
        for (key, kind, manga_id, file_path) in rows {
            if let Some(rel) = file_path {
                let p = cache_dir.join(rel);
                let _ = fs::remove_file(p);
            }
            if kind == "chapters" {
                if let Some(mid) = manga_id {
                    let _ = conn.execute("DELETE FROM cached_chapters WHERE manga_id = ?1", params![mid]);
                }
            }
            let _ = conn.execute("DELETE FROM cache_entries WHERE cache_key = ?1", params![key]);
        }
    }

    pub fn purge_session_cache(&self) -> usize {
        let conn = self.conn.lock();
        let rows: Vec<(String, String, Option<String>, Option<String>)> = conn
            .prepare("SELECT cache_key, kind, manga_id, file_path FROM cache_entries WHERE level = 0")
            .and_then(|mut s| {
                s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map(|iter| iter.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        let count = rows.len();
        self.delete_cache_rows_locked(&conn, &rows);
        count
    }

    pub fn prune_expired_72h_at(&self, now_ms: i64) -> usize {
        let cutoff = now_ms - CACHE_TTL_72H_MS;
        let conn = self.conn.lock();
        let rows: Vec<(String, String, Option<String>, Option<String>)> = conn
            .prepare("SELECT cache_key, kind, manga_id, file_path FROM cache_entries WHERE level = 1 AND last_accessed < ?1")
            .and_then(|mut s| {
                s.query_map(params![cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map(|iter| iter.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();
        let count = rows.len();
        self.delete_cache_rows_locked(&conn, &rows);
        count
    }

    /// Evicts items only while total cache size exceeds `max_bytes`:
    /// 1) Session items, 2) oldest 72h items, 3) page images of least recently read favourites.
    ///
    /// Permanent covers, details, and chapter lists are never evicted; downloads are never touched.
    pub fn enforce_cache_budget(&self, max_bytes: u64) -> u64 {
        let conn = self.conn.lock();
        let mut total: u64 = conn
            .query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM cache_entries", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            .max(0) as u64;

        if total <= max_bytes {
            return total;
        }

        let queries = [
            "SELECT cache_key, kind, manga_id, file_path, size_bytes FROM cache_entries WHERE level = 0 ORDER BY last_accessed ASC",
            "SELECT cache_key, kind, manga_id, file_path, size_bytes FROM cache_entries WHERE level = 1 ORDER BY last_accessed ASC",
            "SELECT c.cache_key, c.kind, c.manga_id, c.file_path, c.size_bytes
             FROM cache_entries c
             LEFT JOIN reading_progress r ON c.manga_id = r.manga_id
             WHERE c.level = 2 AND c.kind = 'page'
             ORDER BY COALESCE(r.updated_at, c.last_accessed) ASC, c.last_accessed ASC",
        ];

        for sql in queries {
            if total <= max_bytes {
                break;
            }
            type EvictRow = (String, String, Option<String>, Option<String>, u64);
            let candidates: Vec<EvictRow> = conn
                .prepare(sql)
                .and_then(|mut s| {
                    s.query_map([], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get::<_, i64>(4)?.max(0) as u64,
                        ))
                    })
                    .map(|iter| iter.filter_map(Result::ok).collect())
                })
                .unwrap_or_default();

            for (key, kind, mid, fpath, sz) in candidates {
                if total <= max_bytes {
                    break;
                }
                self.delete_cache_rows_locked(&conn, &[(key, kind, mid, fpath)]);
                total = total.saturating_sub(sz);
            }
        }

        total
    }

    pub fn cache_stats(&self, max_bytes: u64) -> CacheStats {
        let conn = self.conn.lock();
        let mut stats = CacheStats {
            max_bytes,
            ..Default::default()
        };
        if let Ok(mut stmt) = conn.prepare(
            "SELECT level, COUNT(*), COALESCE(SUM(size_bytes), 0) FROM cache_entries GROUP BY level",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                    r.get::<_, i64>(2)?.max(0) as u64,
                ))
            }) {
                for (lvl, cnt, bytes) in rows.flatten() {
                    stats.item_count += cnt;
                    stats.used_bytes += bytes;
                    match CacheLevel::from_i32(lvl) {
                        CacheLevel::Session => stats.session_count += cnt,
                        CacheLevel::Ttl72h => stats.ttl_count += cnt,
                        CacheLevel::Permanent => stats.permanent_count += cnt,
                    }
                }
            }
        }
        stats
    }

    pub fn clear_all_cache(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute("DELETE FROM cache_entries", []);
        let _ = conn.execute("DELETE FROM cached_chapters", []);
        drop(conn);
        let cache_dir = self.root.join("cache");
        if cache_dir.is_dir() {
            let _ = fs::remove_dir_all(&cache_dir);
            let _ = fs::create_dir_all(cache_dir.join("covers"));
            let _ = fs::create_dir_all(cache_dir.join("pages"));
            let _ = fs::create_dir_all(cache_dir.join("icons"));
        }
    }
}
