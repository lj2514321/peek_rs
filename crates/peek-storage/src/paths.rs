use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::{Connection, OpenFlags};
use tempfile::NamedTempFile;

use crate::StorageError;

const DATABASE: &str = "peek_rs.sqlite";

/// The Windows user profile used by previous builds and the read-only fallback.
pub fn app_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("PEeK"))
}

/// Select one directory for all persistent app files for the lifetime of the process.
pub fn data_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let exe = std::env::current_exe().ok();
        let profile = app_data_dir();
        select_dir(exe.as_deref().and_then(Path::parent), profile.as_deref())
    })
    .as_deref()
}

fn select_dir(exe_dir: Option<&Path>, profile: Option<&Path>) -> Option<PathBuf> {
    if let Some(exe_dir) = exe_dir {
        let local = exe_dir.join("Data");
        match prepare_data_dir(&local, profile) {
            Ok(()) => return Some(local),
            Err(err) => {
                eprintln!("[peek-storage] could not prepare local Data directory: {err}")
            }
        }
    }
    profile.map(Path::to_path_buf)
}

fn prepare_data_dir(dir: &Path, profile: Option<&Path>) -> Result<(), StorageError> {
    fs::create_dir_all(dir)?;
    let db = dir.join(DATABASE);
    // Also check writability when the database already exists.
    let snapshot = NamedTempFile::new_in(dir)?.into_temp_path();
    if db.try_exists()? {
        fs::OpenOptions::new().write(true).open(&db)?;
        return Ok(());
    }
    // Earlier portable launchers redirected LOCALAPPDATA inside Data.
    let old_portable = dir.join("PEeK");
    let mut source = None;
    for candidate in std::iter::once(old_portable.as_path()).chain(profile) {
        let candidate = candidate.join(DATABASE);
        if candidate.try_exists()? {
            source = Some(candidate);
            break;
        }
    }
    let Some(source) = source else { return Ok(()) };

    // A SQLite snapshot includes committed changes from the WAL even while the old app is open.
    let conn = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot_path = snapshot.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid database snapshot path",
        )
    })?;
    conn.execute("VACUUM INTO ?1", [snapshot_path])?;
    match snapshot.persist_noclobber(&db) {
        Ok(()) => Ok(()),
        Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err.error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PeekStorage;

    #[test]
    fn portable_storage_preserves_legacy_database_and_existing_config() {
        let root = tempfile::tempdir().unwrap();
        let exe_dir = root.path().join("app");
        let profile = root.path().join("profile");
        let legacy = PeekStorage::open(&profile.join(DATABASE)).unwrap();
        legacy.set_device_id("legacy-device").unwrap();

        let dir = select_dir(Some(&exe_dir), Some(&profile)).unwrap();
        assert_eq!(dir, exe_dir.join("Data"));
        let migrated = PeekStorage::open(&dir.join(DATABASE)).unwrap();
        assert_eq!(
            migrated.get_device_id().unwrap().as_deref(),
            Some("legacy-device")
        );

        migrated.set_device_id("portable-device").unwrap();
        assert_eq!(
            select_dir(Some(&exe_dir), Some(&profile)),
            Some(dir.clone())
        );
        let migrated = PeekStorage::open(&dir.join(DATABASE)).unwrap();
        assert_eq!(
            migrated.get_device_id().unwrap().as_deref(),
            Some("portable-device")
        );
        assert_eq!(
            legacy.get_device_id().unwrap().as_deref(),
            Some("legacy-device")
        );
    }

    #[test]
    fn installed_app_prefers_local_data_and_falls_back_when_blocked() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profile");
        let installed = root.path().join("installed");
        let blocked = root.path().join("blocked");
        fs::create_dir(&installed).unwrap();
        fs::create_dir(&blocked).unwrap();
        fs::write(installed.join("unins000.exe"), []).unwrap();
        assert_eq!(
            select_dir(Some(&installed), Some(&profile)),
            Some(installed.join("Data"))
        );
        fs::write(blocked.join("unins000.exe"), []).unwrap();
        fs::write(blocked.join("Data"), b"existing file").unwrap();
        assert_eq!(select_dir(Some(&blocked), Some(&profile)), Some(profile));
    }
}
