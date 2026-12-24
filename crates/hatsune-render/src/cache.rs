//! Content-addressed memory LRU + disk PNG cache for rendered math, diagrams, and SVGs.

use crate::svg::Bitmap;
use lru::LruCache;
use sha2::{Digest, Sha256};
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Default in-memory LRU capacity (64 bitmaps).
pub const DEFAULT_MEMORY_CACHE_CAPACITY: usize = 64;
/// Default on-disk cache size limit (200 MB).
pub const DEFAULT_DISK_CACHE_LIMIT_BYTES: u64 = 200 * 1024 * 1024;

/// Deterministic content-addressed cache key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderCacheKey(String);

impl RenderCacheKey {
    /// Compute a SHA-256 hex cache key from all rendering inputs.
    pub fn compute(
        renderer_version: &str,
        kind: &str,
        source: &str,
        display: bool,
        font_size_bucket: u32,
        scale_bucket: u32,
        foreground: &str,
    ) -> Self {
        let mut h = Sha256::new();
        h.update(renderer_version.as_bytes());
        h.update(b"|");
        h.update(kind.as_bytes());
        h.update(b"|");
        h.update(if display {
            b"display".as_slice()
        } else {
            b"inline".as_slice()
        });
        h.update(b"|");
        h.update(font_size_bucket.to_le_bytes());
        h.update(scale_bucket.to_le_bytes());
        h.update(foreground.as_bytes());
        h.update(b"|");
        h.update(source.as_bytes());
        let digest = h.finalize();
        Self(hatsune_core::paths::hex_encode(&digest[..16]))
    }

    /// Borrow the hex key string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Thread-safe two-tier (memory LRU + optional disk PNG) render cache.
pub struct RenderCache {
    mem: Mutex<LruCache<String, Arc<Bitmap>>>,
    disk_dir: Option<PathBuf>,
    disk_limit_bytes: u64,
}

impl RenderCache {
    /// Create a memory-only render cache.
    pub fn memory_only(capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(1)).unwrap();
        Self {
            mem: Mutex::new(LruCache::new(cap)),
            disk_dir: None,
            disk_limit_bytes: DEFAULT_DISK_CACHE_LIMIT_BYTES,
        }
    }

    /// Create a render cache backed by `.hatsune/cache/render/`.
    pub fn with_disk(disk_dir: PathBuf, capacity: usize) -> Self {
        let cap = NonZeroUsize::new(capacity.max(1)).unwrap();
        Self {
            mem: Mutex::new(LruCache::new(cap)),
            disk_dir: Some(disk_dir),
            disk_limit_bytes: DEFAULT_DISK_CACHE_LIMIT_BYTES,
        }
    }

    /// Look up a bitmap by cache key (checks memory first, then disk).
    pub fn get(&self, key: &RenderCacheKey) -> Option<Arc<Bitmap>> {
        if let Ok(mut guard) = self.mem.lock()
            && let Some(hit) = guard.get(key.as_str())
        {
            return Some(Arc::clone(hit));
        }

        if let Some(ref dir) = self.disk_dir {
            let path = dir.join(format!("{}.png", key.as_str()));
            if let Ok(bytes) = fs::read(&path)
                && let Ok(bmp) = Bitmap::from_png_bytes(&bytes)
            {
                let arc = Arc::new(bmp);
                if let Ok(mut guard) = self.mem.lock() {
                    guard.put(key.as_str().to_string(), Arc::clone(&arc));
                }
                return Some(arc);
            }
        }
        None
    }

    /// Insert a rendered bitmap into memory and (if configured) persist PNG to disk.
    pub fn put(&self, key: &RenderCacheKey, bitmap: Arc<Bitmap>) {
        if let Ok(mut guard) = self.mem.lock() {
            guard.put(key.as_str().to_string(), Arc::clone(&bitmap));
        }
        if let Some(ref dir) = self.disk_dir
            && fs::create_dir_all(dir).is_ok()
            && let Ok(png) = bitmap.to_png_bytes()
        {
            let path = dir.join(format!("{}.png", key.as_str()));
            let _ = hatsune_core::atomic_write(&path, &png);
            self.evict_disk_if_needed(dir);
        }
    }

    fn evict_disk_if_needed(&self, dir: &PathBuf) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
        let mut total = 0u64;
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                total += len;
                files.push((entry.path(), len, mtime));
            }
        }
        if total <= self.disk_limit_bytes {
            return;
        }
        files.sort_by_key(|(_, _, mtime)| *mtime);
        for (path, len, _) in files {
            if total <= self.disk_limit_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
}
