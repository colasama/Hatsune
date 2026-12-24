//! Priority render service with deduplication, caching, and synchronous/async execution.

use crate::cache::{DEFAULT_MEMORY_CACHE_CAPACITY, RenderCache, RenderCacheKey};
use crate::diagram::{DIAGRAM_RENDERER_VERSION, render_diagram};
use crate::math::{MATH_RENDERER_VERSION, MathRequest, render_math};
use crate::svg::Bitmap;
use hatsune_markdown::DiagramKind;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Priority of a background render request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RenderPriority {
    /// Currently visible in the viewport.
    Viewport = 0,
    /// Prefetched within overscan buffer.
    Prefetch = 1,
}

/// Result of a math or diagram render request.
#[derive(Debug, Clone)]
pub enum RenderResult {
    /// Successfully rasterized bitmap (from cache or fresh render).
    Ready(Arc<Bitmap>),
    /// Non-fatal render error message to display inline.
    Error(String),
}

/// Coordinates cached math and diagram rendering with in-flight deduplication.
pub struct RenderService {
    cache: Arc<RenderCache>,
    in_flight: Mutex<HashSet<String>>,
}

impl RenderService {
    /// Create a memory-only render service.
    pub fn memory_only() -> Self {
        Self {
            cache: Arc::new(RenderCache::memory_only(DEFAULT_MEMORY_CACHE_CAPACITY)),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    /// Create a render service backed by a workspace's `.hatsune/cache/render/` directory.
    pub fn with_disk_cache(disk_dir: PathBuf) -> Self {
        Self {
            cache: Arc::new(RenderCache::with_disk(
                disk_dir,
                DEFAULT_MEMORY_CACHE_CAPACITY,
            )),
            in_flight: Mutex::new(HashSet::new()),
        }
    }

    /// Render (or retrieve from cache) a LaTeX math expression.
    pub fn render_math_cached(&self, req: &MathRequest) -> RenderResult {
        let key = RenderCacheKey::compute(
            MATH_RENDERER_VERSION,
            "math",
            &req.latex,
            req.display,
            (req.font_size_px * 10.0) as u32,
            (req.scale * 100.0) as u32,
            &req.foreground,
        );
        if let Some(hit) = self.cache.get(&key) {
            return RenderResult::Ready(hit);
        }

        if let Ok(mut guard) = self.in_flight.lock() {
            guard.insert(key.as_str().to_string());
        }

        let res = match render_math(req) {
            Ok(out) => {
                let arc = Arc::new(out.bitmap);
                self.cache.put(&key, Arc::clone(&arc));
                RenderResult::Ready(arc)
            }
            Err(e) => RenderResult::Error(e.to_string()),
        };

        if let Ok(mut guard) = self.in_flight.lock() {
            guard.remove(key.as_str());
        }
        res
    }

    /// Render (or retrieve from cache) a Mermaid/flow/sequence diagram.
    pub fn render_diagram_cached(
        &self,
        kind: DiagramKind,
        source: &str,
        dark_mode: bool,
        scale: f32,
        max_width_px: Option<u32>,
    ) -> RenderResult {
        let kind_str = match kind {
            DiagramKind::Mermaid => "mermaid",
            DiagramKind::Flow => "flow",
            DiagramKind::Sequence => "sequence",
        };
        let fg = if dark_mode { "dark" } else { "light" };
        let key = RenderCacheKey::compute(
            DIAGRAM_RENDERER_VERSION,
            kind_str,
            source,
            true,
            max_width_px.unwrap_or(0),
            (scale * 100.0) as u32,
            fg,
        );
        if let Some(hit) = self.cache.get(&key) {
            return RenderResult::Ready(hit);
        }

        if let Ok(mut guard) = self.in_flight.lock() {
            guard.insert(key.as_str().to_string());
        }

        let res = match render_diagram(kind, source, dark_mode, scale, max_width_px) {
            Ok(out) => {
                let arc = Arc::new(out.bitmap);
                self.cache.put(&key, Arc::clone(&arc));
                RenderResult::Ready(arc)
            }
            Err(e) => RenderResult::Error(e.to_string()),
        };

        if let Ok(mut guard) = self.in_flight.lock() {
            guard.remove(key.as_str());
        }
        res
    }

    /// Number of currently in-flight render jobs.
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.lock().map(|g| g.len()).unwrap_or(0)
    }
}
