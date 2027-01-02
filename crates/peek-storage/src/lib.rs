//! SQLite (WAL) local storage, Windows Credential Manager token store,
//! and read-only one-time importer from legacy `%LOCALAPPDATA%\PEeK\*.json`.

pub mod credentials;
pub mod importer;
mod paths;

use std::path::Path;

pub use paths::{app_data_dir, data_dir};

use peek_domain::{LocalMediaLibrary, PlaybackSettings, ServerProfile};
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Credential error: {0}")]
    Credential(String),
}

#[derive(Debug, Clone)]
pub struct MediaCacheRow {
    pub key: String,
    pub stored_at: String,
    pub payload_json: String,
}

pub struct PeekStorage {
    conn: Connection,
}

impl PeekStorage {
    /// Opens (or creates) the SQLite database in WAL mode.
    pub fn open(db_path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        let storage = Self { conn };
        storage.migrate()?;
        Ok(storage)
    }

    /// Opens an in-memory SQLite store (for tests).
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        let storage = Self { conn };
        storage.migrate()?;
        Ok(storage)
    }

    fn migrate(&self) -> Result<(), StorageError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS servers (
                id TEXT PRIMARY KEY,
                profile_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS media_cache (
                cache_key TEXT PRIMARY KEY,
                stored_at TEXT NOT NULL,
                payload_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS search_history (
                query TEXT PRIMARY KEY,
                position INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS local_libraries (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                path TEXT NOT NULL,
                added_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    // --- Settings ---

    pub fn get_setting_raw(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting_raw(&self, key: &str, value_json: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO settings(key, value_json) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, value_json],
        )?;
        Ok(())
    }

    pub fn load_playback_settings(&self) -> Result<PlaybackSettings, StorageError> {
        match self.get_setting_raw("playback_settings")? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(PlaybackSettings::default()),
        }
    }

    pub fn save_playback_settings(&self, settings: &PlaybackSettings) -> Result<(), StorageError> {
        let raw = serde_json::to_string(settings)?;
        self.set_setting_raw("playback_settings", &raw)
    }

    pub fn get_device_id(&self) -> Result<Option<String>, StorageError> {
        Ok(self
            .get_setting_raw("device_id")?
            .and_then(|raw| serde_json::from_str::<String>(&raw).ok()))
    }

    pub fn set_device_id(&self, device_id: &str) -> Result<(), StorageError> {
        let raw = serde_json::to_string(device_id)?;
        self.set_setting_raw("device_id", &raw)
    }

    // --- Server profiles (never contain passwords or access tokens) ---

    pub fn upsert_server(&self, profile: &ServerProfile) -> Result<(), StorageError> {
        let json = serde_json::to_string(profile)?;
        self.conn.execute(
            "INSERT INTO servers(id, profile_json, updated_at) VALUES(?1, ?2, unixepoch())
             ON CONFLICT(id) DO UPDATE SET profile_json = excluded.profile_json, updated_at = unixepoch()",
            params![profile.id, json],
        )?;
        Ok(())
    }

    pub fn list_servers(&self) -> Result<Vec<ServerProfile>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT profile_json FROM servers ORDER BY updated_at DESC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(profile) = serde_json::from_str::<ServerProfile>(&row?) {
                out.push(profile);
            }
        }
        Ok(out)
    }

    pub fn remove_server(&self, id: &str) -> Result<(), StorageError> {
        self.conn
            .execute("DELETE FROM servers WHERE id = ?1", params![id])?;
        Ok(())
    }

    // --- Media cache ---

    pub fn cache_get(&self, key: &str) -> Result<Option<MediaCacheRow>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT cache_key, stored_at, payload_json FROM media_cache WHERE cache_key = ?1",
                params![key],
                |r| {
                    Ok(MediaCacheRow {
                        key: r.get(0)?,
                        stored_at: r.get(1)?,
                        payload_json: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn cache_put(&self, key: &str, stored_at: &str, payload_json: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO media_cache(cache_key, stored_at, payload_json) VALUES(?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET stored_at = excluded.stored_at, payload_json = excluded.payload_json",
            params![key, stored_at, payload_json],
        )?;
        Ok(())
    }

    pub fn cache_count(&self) -> Result<usize, StorageError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM media_cache", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    /// Bound persisted library queries without evicting recommendation records.
    pub fn prune_library_cache(&self, limit: usize, oldest: &str) -> Result<(), StorageError> {
        self.conn.execute("DELETE FROM media_cache WHERE cache_key LIKE 'library-v1/%' AND
            (stored_at < ?1 OR cache_key NOT IN (SELECT cache_key FROM media_cache
             WHERE cache_key LIKE 'library-v1/%' ORDER BY stored_at DESC LIMIT ?2))", params![oldest, limit as i64])?;
        Ok(())
    }

    pub fn local_day(&self) -> Result<String, StorageError> {
        Ok(self.conn.query_row("SELECT date('now', 'localtime')", [], |row| row.get(0))?)
    }

    // Keep only the latest ordered IDs per account. Titles, artwork and user
    // data are fetched with the current session, including after a restart.
    pub fn daily_picks(&self, profile: &str) -> Result<Option<(String, Vec<String>)>, StorageError> {
        let Some(row) = self.cache_get(&format!("daily-picks/{profile}"))? else {
            return Ok(None);
        };
        Ok(Some((row.stored_at, serde_json::from_str(&row.payload_json)?)))
    }

    pub fn save_daily_picks(&self, profile: &str, day: &str, ids: &[&str]) -> Result<(), StorageError> {
        self.cache_put(&format!("daily-picks/{profile}"), day, &serde_json::to_string(ids)?)
    }

    pub fn cache_clear(&self, preserve_recommendations: bool) -> Result<(), StorageError> {
        if preserve_recommendations {
            self.conn.execute(
                "DELETE FROM media_cache WHERE cache_key NOT LIKE 'daily-picks/%'
                 AND cache_key NOT LIKE '%/Items/Suggestions?%' AND cache_key NOT LIKE '%SortBy=Random%'",
                [],
            )?;
        } else {
            self.conn.execute("DELETE FROM media_cache", [])?;
        }
        Ok(())
    }

    // --- Search history ---

    pub fn replace_search_history(&mut self, queries: &[String]) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM search_history", [])?;
        for (idx, q) in queries.iter().enumerate() {
            let trimmed = q.trim();
            if trimmed.is_empty() {
                continue;
            }
            tx.execute(
                "INSERT OR IGNORE INTO search_history(query, position) VALUES(?1, ?2)",
                params![trimmed, idx as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn record_search(&mut self, query: &str, max_items: usize) -> Result<(), StorageError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let mut current = self.list_search_history()?;
        current.retain(|q| q != trimmed);
        current.insert(0, trimmed.to_string());
        current.truncate(max_items);
        self.replace_search_history(&current)
    }

    pub fn list_search_history(&self) -> Result<Vec<String>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT query FROM search_history ORDER BY position ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // --- Local media libraries ---

    pub fn upsert_local_library(&self, lib: &LocalMediaLibrary) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO local_libraries(id, name, path, added_at) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, path = excluded.path, added_at = excluded.added_at",
            params![lib.id, lib.name, lib.path, lib.added_at],
        )?;
        Ok(())
    }

    pub fn list_local_libraries(&self) -> Result<Vec<LocalMediaLibrary>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, path, added_at FROM local_libraries ORDER BY added_at ASC")?;
        let rows = stmt.query_map([], |r| {
            Ok(LocalMediaLibrary {
                id: r.get(0)?,
                name: r.get(1)?,
                path: r.get(2)?,
                added_at: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn remove_local_library(&self, id: &str) -> Result<(), StorageError> {
        self.conn
            .execute("DELETE FROM local_libraries WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_cache_pruning_respects_age_capacity_and_other_cache_namespaces() {
        let storage = PeekStorage::open_in_memory().unwrap();
        for (key, at) in [("library-v1/a", "001"), ("library-v1/b", "002"), ("library-v1/c", "003"), ("daily-picks/account", "000")] {
            storage.cache_put(key, at, "{}").unwrap();
        }
        storage.prune_library_cache(1, "002").unwrap();
        assert!(storage.cache_get("library-v1/a").unwrap().is_none());
        assert!(storage.cache_get("library-v1/b").unwrap().is_none());
        assert!(storage.cache_get("library-v1/c").unwrap().is_some());
        assert!(storage.cache_get("daily-picks/account").unwrap().is_some());
    }

    #[test]
    fn legacy_playback_settings_without_card_width_defaults_cleanly() {
        let json = r#"{"maxStreamingBitrate":"original","hardwareDecodingMode":"automatic","longPressSpeed":2.0,"themePreset":"morandiLightSage"}"#;
        let parsed: PlaybackSettings =
            serde_json::from_str(json).expect("deserialize legacy settings");
        assert_eq!(parsed.card_width_px, peek_domain::CARD_WIDTH_DEFAULT);
        assert!(parsed.auto_check_updates);
        assert!(parsed.skipped_update_version.is_none());
        assert!(parsed.github_mirror_prefix.is_empty());
    }
}
