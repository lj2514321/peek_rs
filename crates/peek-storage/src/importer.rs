//! Read-only one-time importer from legacy Flutter PEeK JSON files (`%LOCALAPPDATA%\PEeK`).

use std::fs;
use std::path::Path;

use peek_domain::{
    AppThemePreset, HardwareDecodingMode, LocalMediaLibrary, PlaybackBitrate, PlaybackSettings,
};
use serde_json::Value;

use crate::{PeekStorage, StorageError};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub cache_entries: usize,
    pub search_queries: usize,
    pub local_libraries: usize,
    pub imported_playback_settings: bool,
    pub imported_device_id: bool,
    pub already_imported: bool,
}

const MARKER_KEY: &str = "legacy_json_imported_v1";

/// Imports legacy JSON files once without modifying or deleting any source file.
pub fn import_legacy_dir(
    storage: &mut PeekStorage,
    legacy_dir: &Path,
) -> Result<ImportReport, StorageError> {
    if storage.get_setting_raw(MARKER_KEY)?.is_some() {
        return Ok(ImportReport {
            already_imported: true,
            ..Default::default()
        });
    }

    let mut report = ImportReport::default();

    // 1. media_cache_v1.json -> { version, entries: { key: { storedAt, payload } } }
    let cache_path = legacy_dir.join("media_cache_v1.json");
    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(entries) = val.get("entries").and_then(Value::as_object) {
                for (key, entry) in entries {
                    let stored_at = entry
                        .get("storedAt")
                        .and_then(Value::as_str)
                        .unwrap_or("1970-01-01T00:00:00Z");
                    if let Some(payload) = entry.get("payload") {
                        let payload_json = serde_json::to_string(payload)?;
                        storage.cache_put(key, stored_at, &payload_json)?;
                        report.cache_entries += 1;
                    }
                }
            }
        }
    }

    // 2. search_history_v1.json -> { version, queries: [...] }
    let search_path = legacy_dir.join("search_history_v1.json");
    if let Ok(raw) = fs::read_to_string(&search_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = val.get("queries").and_then(Value::as_array) {
                let queries: Vec<String> = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                report.search_queries = queries.len();
                storage.replace_search_history(&queries)?;
            }
        }
    }

    // 3. local_libraries_v1.json -> { version, libraries: [{ id, name, path, addedAt }] }
    let local_path = legacy_dir.join("local_libraries_v1.json");
    if let Ok(raw) = fs::read_to_string(&local_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(arr) = val.get("libraries").and_then(Value::as_array) {
                for item in arr {
                    let (Some(id), Some(name), Some(path), Some(added_at)) = (
                        item.get("id").and_then(Value::as_str),
                        item.get("name").and_then(Value::as_str),
                        item.get("path").and_then(Value::as_str),
                        item.get("addedAt").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    storage.upsert_local_library(&LocalMediaLibrary {
                        id: id.into(),
                        name: name.into(),
                        path: path.into(),
                        added_at: added_at.into(),
                    })?;
                    report.local_libraries += 1;
                }
            }
        }
    }

    // 4. playback_settings_v1.json
    let settings_path = legacy_dir.join("playback_settings_v1.json");
    if let Ok(raw) = fs::read_to_string(&settings_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let max_streaming_bitrate = match val.get("maxStreamingBitrate").and_then(Value::as_str)
            {
                Some("mbps120") => PlaybackBitrate::Mbps120,
                Some("mbps80") => PlaybackBitrate::Mbps80,
                Some("mbps40") => PlaybackBitrate::Mbps40,
                Some("mbps20") => PlaybackBitrate::Mbps20,
                Some("mbps10") => PlaybackBitrate::Mbps10,
                Some("mbps5") => PlaybackBitrate::Mbps5,
                _ => PlaybackBitrate::Original,
            };
            let hardware_decoding_mode =
                match val.get("hardwareDecodingMode").and_then(Value::as_str) {
                    Some("software") => HardwareDecodingMode::Software,
                    _ => HardwareDecodingMode::Automatic,
                };
            let theme_preset = match val.get("themePreset").and_then(Value::as_str) {
                Some("monochromeCinema") => AppThemePreset::MonochromeCinema,
                _ => AppThemePreset::ChampagneCinema,
            };
            let long_press_speed = val
                .get("longPressSpeed")
                .and_then(Value::as_f64)
                .unwrap_or(2.0);
            storage.save_playback_settings(&PlaybackSettings {
                max_streaming_bitrate,
                hardware_decoding_mode,
                long_press_speed,
                theme_preset,
                ..Default::default()
            })?;
            report.imported_playback_settings = true;
        }
    }

    // 5. device_id.txt
    let device_path = legacy_dir.join("device_id.txt");
    if let Ok(raw) = fs::read_to_string(&device_path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            storage.set_device_id(trimmed)?;
            report.imported_device_id = true;
        }
    }

    storage.set_setting_raw(MARKER_KEY, "true")?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn imports_synthetic_legacy_dir_once() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("peek_import_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("media_cache_v1.json"),
            r#"{"version":1,"entries":{"k1":{"storedAt":"2026-01-01T00:00:00Z","payload":{"Items":[]}}}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("search_history_v1.json"),
            r#"{"version":1,"queries":["Dune","Blade Runner"]}"#,
        )
        .unwrap();
        fs::write(
            dir.join("local_libraries_v1.json"),
            r#"{"version":1,"libraries":[{"id":"l1","name":"NAS","path":"D:\\Movies","addedAt":"2026-01-01T00:00:00Z"}]}"#,
        )
        .unwrap();
        fs::write(dir.join("device_id.txt"), "abc123device").unwrap();
        fs::write(
            dir.join("playback_settings_v1.json"),
            r#"{"maxStreamingBitrate":"mbps40","hardwareDecodingMode":"software","longPressSpeed":2.5,"themePreset":"monochromeCinema"}"#,
        )
        .unwrap();

        let mut store = PeekStorage::open_in_memory().unwrap();
        let report = import_legacy_dir(&mut store, &dir).unwrap();
        assert_eq!(report.cache_entries, 1);
        assert_eq!(report.search_queries, 2);
        assert_eq!(report.local_libraries, 1);
        assert!(report.imported_playback_settings);
        assert!(report.imported_device_id);
        assert!(!report.already_imported);

        assert_eq!(store.cache_count().unwrap(), 1);
        assert_eq!(
            store.list_search_history().unwrap(),
            vec!["Dune", "Blade Runner"]
        );
        assert_eq!(store.get_device_id().unwrap().as_deref(), Some("abc123device"));
        assert_eq!(
            store.load_playback_settings().unwrap().max_streaming_bitrate,
            PlaybackBitrate::Mbps40
        );

        let second = import_legacy_dir(&mut store, &dir).unwrap();
        assert!(second.already_imported);

        let _ = fs::remove_dir_all(&dir);
    }

    /// Reads real `%LOCALAPPDATA%\PEeK` into an IN-MEMORY SQLite DB (read-only, never modifies disk).
    #[test]
    fn dry_run_import_real_peek_legacy_data_into_memory() {
        let Some(dir) = PeekStorage::default_data_dir() else {
            return;
        };
        if !dir.exists() {
            return;
        }
        let mut store = PeekStorage::open_in_memory().unwrap();
        let report = import_legacy_dir(&mut store, &dir).unwrap();
        println!(
            "real_legacy_import_report: cache_entries={} search_queries={} local_libraries={} settings={} device_id={}",
            report.cache_entries,
            report.search_queries,
            report.local_libraries,
            report.imported_playback_settings,
            report.imported_device_id
        );
        assert!(report.cache_entries > 0);
    }
}
