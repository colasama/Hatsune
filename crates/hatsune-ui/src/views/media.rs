//! Formulas, diagrams, and pictures, rendered off the UI thread and cached by content.

use gpui::RenderImage;
use hatsune_markdown::DiagramKind;
use hatsune_render::{
    Bitmap, MathRequest, RenderResult, RenderService, decode_local_image, render_math,
};
use image::{Frame, RgbaImage};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Something that can be rendered into an image.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// LaTeX formula.
    Math {
        /// Source.
        latex: String,
        /// Display style.
        display: bool,
        /// Font size in tenths of a pixel.
        size: u32,
        /// Foreground colour.
        color: String,
    },
    /// Diagram.
    Diagram {
        /// Dialect.
        kind: DiagramKind,
        /// Source.
        source: String,
        /// Dark palette.
        dark: bool,
        /// Maximum width in logical pixels.
        width: u32,
    },
    /// Picture on disk.
    File(PathBuf),
}

/// A finished render.
#[derive(Clone)]
pub struct Media {
    /// GPU-uploadable image.
    pub image: Arc<RenderImage>,
    /// Logical width.
    pub width: f32,
    /// Logical height.
    pub height: f32,
    /// Distance from the baseline to the bottom edge, for inline formulas.
    pub depth: f32,
}

/// Progress of a render.
#[derive(Clone)]
pub enum MediaState {
    /// Still being rendered.
    Pending,
    /// Available.
    Ready(Media),
    /// Failed with a message.
    Failed(String),
}

/// Cache of rendered media.
#[derive(Default)]
pub struct MediaCache {
    entries: HashMap<MediaKey, MediaState>,
    queue: Vec<MediaKey>,
    /// Bumped whenever an entry finishes.
    pub generation: u64,
}

impl MediaCache {
    /// Look up `key`, scheduling it on first use.
    pub fn get(&mut self, key: MediaKey) -> MediaState {
        if let Some(state) = self.entries.get(&key) {
            return state.clone();
        }
        self.entries.insert(key.clone(), MediaState::Pending);
        self.queue.push(key);
        MediaState::Pending
    }

    /// Take the renders requested since the last call.
    pub fn take_queue(&mut self) -> Vec<MediaKey> {
        std::mem::take(&mut self.queue)
    }

    /// Store a finished render.
    pub fn insert(&mut self, key: MediaKey, state: MediaState) {
        self.entries.insert(key, state);
        self.generation += 1;
    }

    /// Forget pictures so files changed on disk are read again.
    pub fn forget_files(&mut self) {
        self.entries.retain(|k, _| !matches!(k, MediaKey::File(_)));
        self.generation += 1;
    }

    /// Drop everything once typing in formulas has produced many stale renders.
    pub fn trim(&mut self) {
        if self.entries.len() > 600 {
            self.entries
                .retain(|_, state| matches!(state, MediaState::Pending));
            self.generation += 1;
        }
    }
}

/// Render `key`. Runs on a background thread.
pub fn render(key: &MediaKey, service: &RenderService, scale: f32) -> MediaState {
    match key {
        MediaKey::Math {
            latex,
            display,
            size,
            color,
        } => {
            let request = MathRequest {
                latex: latex.clone(),
                display: *display,
                font_size_px: *size as f32 / 10.0,
                scale,
                foreground: color.clone(),
                macros: HashMap::new(),
                max_width_px: None,
            };
            // Not taken from the service cache, which does not keep the baseline.
            match render_math(&request) {
                Ok(out) => ready(&out.bitmap, scale, out.baseline_depth_px),
                Err(e) => MediaState::Failed(e.to_string()),
            }
        }
        MediaKey::Diagram {
            kind,
            source,
            dark,
            width,
        } => {
            let max = (*width as f32 * scale) as u32;
            match service.render_diagram_cached(*kind, source, *dark, scale, Some(max)) {
                RenderResult::Ready(bitmap) => ready(&bitmap, scale, 0.0),
                RenderResult::Error(e) => MediaState::Failed(e),
            }
        }
        MediaKey::File(path) => match decode_local_image(path, scale, None) {
            Ok(bitmap) => {
                let is_svg = path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
                ready(&bitmap, if is_svg { scale } else { 1.0 }, 0.0)
            }
            Err(e) => MediaState::Failed(e.to_string()),
        },
    }
}

fn ready(bitmap: &Bitmap, scale: f32, depth: f32) -> MediaState {
    let mut bgra = bitmap.rgba.clone();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let Some(buffer) = RgbaImage::from_raw(bitmap.width, bitmap.height, bgra) else {
        return MediaState::Failed("empty image".to_string());
    };
    MediaState::Ready(Media {
        image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
        width: bitmap.width as f32 / scale,
        height: bitmap.height as f32 / scale,
        depth,
    })
}
