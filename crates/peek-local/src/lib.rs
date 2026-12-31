//! Safe single-level local media & STRM library browser.
//!
//! Enforces strict canonical root-boundary checks on every browse and resolve call.

use std::fs;
use std::path::{Path, PathBuf};

use peek_domain::{LocalMediaLibrary, MediaItem, MediaItemKind, MediaItemSource, MediaLibraryError};
use url::Url;

pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "m2ts", "mpg", "mpeg",
];
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "m4a", "aac", "ogg", "opus"];
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrmTarget {
    RemoteUrl(Url),
    LocalPath(PathBuf),
}

/// Validates that `candidate` exists and lies strictly within `root` after canonicalization.
pub fn validate_within_root(root: &Path, candidate: &Path) -> Result<PathBuf, MediaLibraryError> {
    let canon_root = root
        .canonicalize()
        .map_err(|_| MediaLibraryError::InvalidPath(root.display().to_string()))?;
    let canon_target = candidate
        .canonicalize()
        .map_err(|_| MediaLibraryError::InvalidPath(candidate.display().to_string()))?;

    if !canon_target.starts_with(&canon_root) {
        return Err(MediaLibraryError::InvalidPath(format!(
            "target escapes library root: {}",
            candidate.display()
        )));
    }
    Ok(canon_target)
}

/// Enumerates a single directory level inside `library` (never walks recursively).
pub fn browse_directory(
    library: &LocalMediaLibrary,
    subdir: Option<&Path>,
) -> Result<Vec<MediaItem>, MediaLibraryError> {
    let root = Path::new(&library.path);
    let target = match subdir {
        Some(p) => validate_within_root(root, p)?,
        None => validate_within_root(root, root)?,
    };

    let read_dir = fs::read_dir(&target)
        .map_err(|_| MediaLibraryError::InvalidPath(target.display().to_string()))?;

    let mut folders = Vec::new();
    let mut files = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with('.') {
            continue;
        }

        if meta.is_dir() {
            let cover = find_directory_cover(&path);
            folders.push(MediaItem {
                id: format!("local::{}", path.display()),
                name: file_name,
                kind: MediaItemKind::Folder,
                source: MediaItemSource::Local,
                source_path: Some(path.display().to_string()),
                image_uri: cover.and_then(|p| Url::from_file_path(p).ok()),
                parent_id: Some(library.id.clone()),
                ..Default::default()
            });
            continue;
        }

        if !meta.is_file() {
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        let kind = if ext == "strm" || VIDEO_EXTENSIONS.contains(&ext.as_str()) {
            MediaItemKind::Video
        } else if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            MediaItemKind::Audio
        } else {
            continue;
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&file_name)
            .to_string();

        let cover = find_sibling_cover(&path).or_else(|| find_directory_cover(&target));
        files.push(MediaItem {
            id: format!("local::{}", path.display()),
            name: stem,
            kind,
            container: Some(ext),
            source: MediaItemSource::Local,
            source_path: Some(path.display().to_string()),
            file_size: Some(meta.len()),
            image_uri: cover.and_then(|p| Url::from_file_path(p).ok()),
            parent_id: Some(library.id.clone()),
            ..Default::default()
        });
    }

    folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    folders.extend(files);
    Ok(folders)
}

/// Resolves the first non-empty, non-comment target line in a `.strm` file.
pub fn parse_strm_file(library: &LocalMediaLibrary, strm_path: &Path) -> Result<StrmTarget, MediaLibraryError> {
    let safe_path = validate_within_root(Path::new(&library.path), strm_path)?;
    let raw = fs::read_to_string(&safe_path)
        .map_err(|_| MediaLibraryError::InvalidPath(safe_path.display().to_string()))?;

    let first = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .ok_or_else(|| MediaLibraryError::Parse("STRM file contains no valid target".into()))?;

    if let Ok(url) = Url::parse(first) {
        if matches!(url.scheme(), "http" | "https" | "rtsp" | "rtmp") {
            return Ok(StrmTarget::RemoteUrl(url));
        }
    }

    let p = PathBuf::from(first);
    let resolved = if p.is_absolute() {
        p
    } else {
        safe_path
            .parent()
            .unwrap_or_else(|| Path::new(&library.path))
            .join(p)
    };
    let safe_target = validate_within_root(Path::new(&library.path), &resolved)?;
    Ok(StrmTarget::LocalPath(safe_target))
}

fn find_sibling_cover(media_path: &Path) -> Option<PathBuf> {
    let parent = media_path.parent()?;
    let stem = media_path.file_stem()?.to_str()?;
    for ext in IMAGE_EXTENSIONS {
        let candidate = parent.join(format!("{stem}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_directory_cover(dir: &Path) -> Option<PathBuf> {
    for base in ["poster", "folder", "cover"] {
        for ext in IMAGE_EXTENSIONS {
            let candidate = dir.join(format!("{base}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("peek_local_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn browse_single_level_filters_and_matches_covers() {
        let root = make_temp_dir("browse");
        let sub = root.join("Season 1");
        fs::create_dir_all(&sub).unwrap();
        fs::write(root.join("movie.mkv"), b"fake").unwrap();
        fs::write(root.join("movie.jpg"), b"img").unwrap();
        fs::write(root.join("clip.strm"), b"# comment\nhttps://example.com/v.mp4\n").unwrap();
        fs::write(root.join("notes.txt"), b"ignore").unwrap();
        fs::write(sub.join("ep1.mp4"), b"nested").unwrap();
        fs::write(sub.join("poster.png"), b"dirimg").unwrap();

        let lib = LocalMediaLibrary {
            id: "lib1".into(),
            name: "Local".into(),
            path: root.display().to_string(),
            added_at: "2026-12-31T00:00:00Z".into(),
        };

        let items = browse_directory(&lib, None).unwrap();
        assert_eq!(items.len(), 3); // Season 1 folder, clip.strm, movie.mkv (notes.txt ignored)
        assert_eq!(items[0].kind, MediaItemKind::Folder);
        assert_eq!(items[0].name, "Season 1");
        assert!(items[0].image_uri.is_some());
        assert_eq!(items[1].name, "clip");
        assert_eq!(items[2].name, "movie");
        assert!(items[2].image_uri.is_some());

        let target = parse_strm_file(&lib, &root.join("clip.strm")).unwrap();
        assert_eq!(
            target,
            StrmTarget::RemoteUrl(Url::parse("https://example.com/v.mp4").unwrap())
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_path_escape_outside_library_root() {
        let root = make_temp_dir("root");
        let outside = make_temp_dir("outside");
        let secret = outside.join("secret.mkv");
        fs::write(&secret, b"nope").unwrap();

        let lib = LocalMediaLibrary {
            id: "lib1".into(),
            name: "Local".into(),
            path: root.display().to_string(),
            added_at: "2026-12-31T00:00:00Z".into(),
        };

        assert!(browse_directory(&lib, Some(&outside)).is_err());
        assert!(validate_within_root(&root, &secret).is_err());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
