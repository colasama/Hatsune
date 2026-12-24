//! Local and remote image resolution and decoding (PNG/JPEG/GIF/WebP/BMP/SVG).

use crate::svg::{Bitmap, rasterize_svg};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Image resolution/decoding errors.
#[derive(Debug, Error)]
pub enum ImageError {
    /// I/O error reading local image file.
    #[error("failed to read image: {0}")]
    Io(#[from] std::io::Error),
    /// Unsupported or corrupt image format.
    #[error("image decode error: {0}")]
    Decode(String),
    /// Remote images are disabled by policy.
    #[error("remote images are disabled: {0}")]
    RemoteDisabled(String),
}

/// Resolved source for a Markdown image URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// Local filesystem path.
    Local(PathBuf),
    /// Remote HTTP(S) URL.
    Remote(String),
    /// Inline `data:` URI.
    DataUri(String),
}

/// Resolve a Markdown image target in Typora order:
/// relative to document dir -> relative to workspace root -> absolute path.
/// Performs URL percent-decoding; never expands `~` for safety.
pub fn resolve_image_source(
    url: &str,
    doc_dir: Option<&Path>,
    workspace_root: Option<&Path>,
) -> ImageSource {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return ImageSource::Remote(trimmed.to_string());
    }
    if trimmed.starts_with("data:") {
        return ImageSource::DataUri(trimmed.to_string());
    }

    let decoded = urlencoding::decode(trimmed)
        .map(|cow| cow.into_owned())
        .unwrap_or_else(|_| trimmed.to_string());
    let candidate = PathBuf::from(&decoded);

    if candidate.is_absolute() {
        return ImageSource::Local(candidate);
    }
    if let Some(dir) = doc_dir {
        let rel_doc = dir.join(&candidate);
        if rel_doc.is_file() {
            return ImageSource::Local(rel_doc);
        }
    }
    if let Some(root) = workspace_root {
        let rel_ws = root.join(&candidate);
        if rel_ws.is_file() {
            return ImageSource::Local(rel_ws);
        }
    }
    if let Some(dir) = doc_dir {
        ImageSource::Local(dir.join(&candidate))
    } else {
        ImageSource::Local(candidate)
    }
}

/// Decode a local raster or SVG image file into a [`Bitmap`].
pub fn decode_local_image(
    path: &Path,
    scale: f32,
    max_width: Option<u32>,
) -> Result<Bitmap, ImageError> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "svg" {
        let svg_str = fs::read_to_string(path)?;
        return rasterize_svg(&svg_str, scale, max_width)
            .map_err(|e| ImageError::Decode(e.to_string()));
    }

    let bytes = fs::read(path)?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| ImageError::Decode(e.to_string()))?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Ok(Bitmap {
        width,
        height,
        rgba: img.into_raw(),
    })
}
