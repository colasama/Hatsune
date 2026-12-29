//! SVG rasterization via `resvg` and platform-agnostic RGBA bitmap representation.

use image::{ImageBuffer, Rgba};
use resvg::tiny_skia;
use resvg::usvg::{self, fontdb};
use std::io::Cursor;
use std::sync::{Arc, OnceLock};
use thiserror::Error;

/// Rasterization error for SVG and bitmap conversion.
#[derive(Debug, Error)]
pub enum SvgError {
    /// Failed to parse SVG markup.
    #[error("SVG parse error: {0}")]
    Parse(String),
    /// Output dimensions are invalid or zero.
    #[error("invalid SVG dimensions: {0}x{1}")]
    InvalidDimensions(u32, u32),
    /// Image encoding error.
    #[error("image encoding error: {0}")]
    Encode(String),
}

/// Premultiplied/straight RGBA8 bitmap produced by `hatsune-render` (GPUI-independent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// RGBA8 pixel buffer (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

impl Bitmap {
    /// Create a solid-color bitmap (useful for placeholders and tests).
    pub fn solid(width: u32, height: u32, rgba_pixel: [u8; 4]) -> Self {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            rgba.extend_from_slice(&rgba_pixel);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// Encode this bitmap as PNG bytes.
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, SvgError> {
        let img: ImageBuffer<Rgba<u8>, _> =
            ImageBuffer::from_raw(self.width, self.height, self.rgba.clone())
                .ok_or(SvgError::InvalidDimensions(self.width, self.height))?;
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png)
            .map_err(|e| SvgError::Encode(e.to_string()))?;
        Ok(buf.into_inner())
    }

    /// Decode a PNG byte buffer into a `Bitmap`.
    pub fn from_png_bytes(bytes: &[u8]) -> Result<Self, SvgError> {
        let img = image::load_from_memory(bytes)
            .map_err(|e| SvgError::Encode(e.to_string()))?
            .to_rgba8();
        let (width, height) = img.dimensions();
        Ok(Self {
            width,
            height,
            rgba: img.into_raw(),
        })
    }

    /// Fraction of pixels with non-zero alpha (`0.0..=1.0`), used by render tests to confirm
    /// non-blank output.
    pub fn non_transparent_ratio(&self) -> f32 {
        let total = (self.width as usize) * (self.height as usize);
        if total == 0 {
            return 0.0;
        }
        let visible = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        (visible as f32) / (total as f32)
    }
}

/// Parser options with system and KaTeX fonts. Scanning system fonts is slow, so it happens once.
fn options() -> &'static usvg::Options<'static> {
    static OPTIONS: OnceLock<usvg::Options<'static>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut opt = usvg::Options::default();
        let db = opt.fontdb_mut();
        db.load_system_fonts();
        for file in katex_native::FONTS {
            // The files all claim to be upright, so their real style has to be declared here;
            // otherwise digits and operators come out italic.
            let italic = file.font.italic;
            db.push_face_info(fontdb::FaceInfo {
                id: fontdb::ID::dummy(),
                source: fontdb::Source::Binary(Arc::new(file.data)),
                index: 0,
                families: vec![(
                    file.font.family.name().to_owned(),
                    fontdb::Language::English_UnitedStates,
                )],
                post_script_name: file.postscript_name(),
                style: if italic {
                    fontdb::Style::Italic
                } else {
                    fontdb::Style::Normal
                },
                weight: if file.font.bold {
                    fontdb::Weight::BOLD
                } else {
                    fontdb::Weight::NORMAL
                },
                stretch: fontdb::Stretch::Normal,
                monospaced: false,
            });
        }
        opt
    })
}

/// Rasterize an SVG document string into a [`Bitmap`] at `scale` (clamped if `max_width` is set).
pub fn rasterize_svg(
    svg_str: &str,
    scale: f32,
    max_width: Option<u32>,
) -> Result<Bitmap, SvgError> {
    let tree =
        usvg::Tree::from_str(svg_str, options()).map_err(|e| SvgError::Parse(e.to_string()))?;
    let orig_size = tree.size();
    let mut eff_scale = scale.max(0.25);

    if let Some(max_w) = max_width {
        let scaled_w = orig_size.width() * eff_scale;
        if scaled_w > max_w as f32 && orig_size.width() > 0.0 {
            eff_scale = (max_w as f32) / orig_size.width();
        }
    }

    let width = (orig_size.width() * eff_scale).ceil().max(1.0) as u32;
    let height = (orig_size.height() * eff_scale).ceil().max(1.0) as u32;

    let mut pixmap =
        tiny_skia::Pixmap::new(width, height).ok_or(SvgError::InvalidDimensions(width, height))?;
    let transform = tiny_skia::Transform::from_scale(eff_scale, eff_scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA from tiny_skia to straight RGBA8
    let mut rgba = pixmap.take();
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = a as f32 / 255.0;
            px[0] = ((px[0] as f32 / af).min(255.0)) as u8;
            px[1] = ((px[1] as f32 / af).min(255.0)) as u8;
            px[2] = ((px[2] as f32 / af).min(255.0)) as u8;
        }
    }

    Ok(Bitmap {
        width,
        height,
        rgba,
    })
}
