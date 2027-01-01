//! Token-safe async image disk cache & downsampled RGBA LRU cache.
//!
//! Cache filenames use SHA-256 of the image URL (never contains AccessToken).

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use iced::widget::image::Handle;
use image::imageops::FilterType;
use peek_api::EmbyClient;
use peek_domain::AuthenticatedServer;
use sha2::{Digest, Sha256};
use url::Url;

const MAX_MEMORY_IMAGES: usize = 360;
const MAX_DISK_IMAGES: usize = 600;
const MAX_DISK_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

/// Evicts cached poster files older than 30 days and keeps at most 600 most-recent entries.
pub fn prune_disk_cache(disk_dir: &Path, max_files: usize, max_age: Duration) -> usize {
    let Ok(read_dir) = fs::read_dir(disk_dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut kept: Vec<(PathBuf, SystemTime)> = Vec::new();
    let mut removed = 0usize;

    for entry in read_dir.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let expired = now
            .duration_since(modified)
            .map(|age| age > max_age)
            .unwrap_or(false);
        if expired {
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        } else {
            kept.push((path, modified));
        }
    }

    if kept.len() > max_files {
        kept.sort_by_key(|(_, m)| *m); // oldest first
        let excess = kept.len() - max_files;
        for (path, _) in kept.into_iter().take(excess) {
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

pub fn prune_default_disk_cache(disk_dir: &Path) -> usize {
    prune_disk_cache(disk_dir, MAX_DISK_IMAGES, MAX_DISK_AGE)
}

pub struct ImageCache {
    disk_dir: PathBuf,
    handles: HashMap<String, Handle>,
    accents: HashMap<String, [f32; 3]>,
    lru: VecDeque<String>,
    in_flight: HashSet<String>,
}

impl ImageCache {
    pub fn new(base_dir: &Path) -> Self {
        let disk_dir = base_dir.join("image_cache_v2");
        let _ = fs::create_dir_all(&disk_dir);
        Self {
            disk_dir,
            handles: HashMap::new(),
            accents: HashMap::new(),
            lru: VecDeque::new(),
            in_flight: HashSet::new(),
        }
    }

    pub fn begin_fetch(&mut self, key: &str) -> bool {
        if self.handles.contains_key(key) {
            self.touch_lru(key);
            return false;
        }
        if self.in_flight.contains(key) {
            return false;
        }
        self.in_flight.insert(key.to_string());
        true
    }

    pub fn finish_fetch(
        &mut self,
        key: String,
        handle: Option<Handle>,
        accent: Option<[f32; 3]>,
        pinned: &HashSet<String>,
    ) -> Vec<String> {
        self.in_flight.remove(&key);
        if let Some(rgb) = accent {
            self.accents.insert(key.clone(), rgb);
        }
        if let Some(h) = handle {
            self.insert(key, h, pinned)
        } else {
            Vec::new()
        }
    }

    pub fn accent_for(&self, key: &str) -> Option<[f32; 3]> {
        self.accents.get(key).copied()
    }

    pub fn clear_memory(&mut self) {
        self.handles.clear();
        self.accents.clear();
        self.lru.clear();
    }

    pub fn disk_dir(&self) -> &Path {
        &self.disk_dir
    }

    fn insert(&mut self, key: String, handle: Handle, pinned: &HashSet<String>) -> Vec<String> {
        self.handles.insert(key.clone(), handle);
        self.touch_lru(&key);
        let mut evicted = Vec::new();
        if self.lru.len() > MAX_MEMORY_IMAGES {
            let mut scan = 0usize;
            let limit = self.lru.len();
            while self.lru.len() > MAX_MEMORY_IMAGES && scan < limit {
                let Some(candidate) = self.lru.pop_front() else {
                    break;
                };
                if pinned.contains(&candidate) {
                    // Keep covers referenced by the current view alive; move to back.
                    self.lru.push_back(candidate);
                } else {
                    self.handles.remove(&candidate);
                    evicted.push(candidate);
                }
                scan += 1;
            }
        }
        evicted
    }

    pub fn touch_lru(&mut self, key: &str) {
        self.lru.retain(|k| k != key);
        self.lru.push_back(key.to_string());
    }
}

pub fn cache_key_for_url(url: &Url) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url.as_str().as_bytes());
    hex::encode(hasher.finalize())
}

/// Fetches (from disk cache or authenticated HTTP), decodes, downsamples, and extracts dominant RGB on a worker task.
pub async fn load_image_rgba(
    client: EmbyClient,
    session: Option<AuthenticatedServer>,
    disk_dir: PathBuf,
    url: Url,
    key: String,
    max_width: u32,
) -> Option<(Handle, [f32; 3])> {
    if url.scheme() == "file" {
        let path = url.to_file_path().ok()?;
        return tokio::task::spawn_blocking(move || decode_file(&path, max_width))
            .await
            .ok()
            .flatten();
    }

    let cached_path = disk_dir.join(&key);
    if let Ok(bytes) = tokio::fs::read(&cached_path).await {
        if let Ok(Some(res)) =
            tokio::task::spawn_blocking(move || decode_bytes(&bytes, max_width)).await
        {
            return Some(res);
        }
    }

    let session = session?;
    let bytes = client.fetch_image_bytes(&session, &url).await.ok()?;
    let to_write = bytes.clone();
    let _ = tokio::fs::write(&cached_path, to_write).await;
    tokio::task::spawn_blocking(move || decode_bytes(&bytes, max_width))
        .await
        .ok()
        .flatten()
}

fn decode_file(path: &Path, max_width: u32) -> Option<(Handle, [f32; 3])> {
    let bytes = fs::read(path).ok()?;
    decode_bytes(&bytes, max_width)
}

fn decode_bytes(bytes: &[u8], max_width: u32) -> Option<(Handle, [f32; 3])> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > max_width {
        let ratio = max_width as f32 / img.width() as f32;
        let new_h = ((img.height() as f32 * ratio).round() as u32).max(1);
        img.resize_exact(max_width, new_h, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    let raw = rgba.into_raw();
    let accent = crate::motion::extract_dominant_rgb(&raw, w, h);
    Some((Handle::from_rgba(w, h, raw), accent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_downsizes_all_supported_poster_formats() {
        use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
        use std::io::Cursor;

        let poster = DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 12, Rgb([210, 136, 46])));
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let mut bytes = Cursor::new(Vec::new());
            poster.write_to(&mut bytes, format).unwrap();
            let (handle, _) = decode_bytes(bytes.get_ref(), 4).unwrap();
            assert!(matches!(handle, Handle::Rgba { width: 4, height: 6, .. }), "{format:?}");
        }
    }

    #[test]
    fn cache_key_is_deterministic_hex_without_token() {
        let url = Url::parse("https://nas.example.com/Items/123/Images/Primary?tag=abc").unwrap();
        let k1 = cache_key_for_url(&url);
        let k2 = cache_key_for_url(&url);
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 64);
        assert!(!k1.contains("abc"));
        assert!(!k1.contains("token"));
    }

    #[test]
    fn prunes_disk_cache_to_max_files() {
        let dir = std::env::temp_dir().join(format!(
            "peek_img_prune_{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        for i in 0..5 {
            fs::write(dir.join(format!("img_{i}")), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(12));
        }
        let removed = prune_disk_cache(&dir, 3, Duration::from_secs(3600));
        assert_eq!(removed, 2);
        let remaining = fs::read_dir(&dir).unwrap().count();
        assert_eq!(remaining, 3);
        let _ = fs::remove_dir_all(&dir);
    }
}
