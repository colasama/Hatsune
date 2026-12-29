//! LaTeX math rendering via `katex-native` + `resvg`, with exact baseline depth and error reporting.

use crate::svg::{Bitmap, rasterize_svg};
use katex_native::katex::KatexContext;
use std::collections::HashMap;
use std::sync::OnceLock;
use thiserror::Error;

/// Renderer version baked into cache keys.
pub const MATH_RENDERER_VERSION: &str = "katex-native-0.1-b";

static KATEX_CTX: OnceLock<KatexContext> = OnceLock::new();

fn katex_context() -> &'static KatexContext {
    KATEX_CTX.get_or_init(KatexContext::default)
}

/// Math rendering errors (non-fatal; UI falls back to source with error underline).
#[derive(Debug, Error)]
pub enum MathRenderError {
    /// LaTeX parse or layout failure.
    #[error("KaTeX render error: {0}")]
    Katex(String),
    /// SVG rasterization failure.
    #[error("math SVG raster error: {0}")]
    Svg(String),
}

/// Parameters for rendering a single math expression.
#[derive(Debug, Clone)]
pub struct MathRequest {
    /// Raw LaTeX expression.
    pub latex: String,
    /// `true` for display math (`$$...$$`), `false` for inline (`$...$`).
    pub display: bool,
    /// Base font size in logical pixels.
    pub font_size_px: f32,
    /// Device pixel ratio (`1.0..=3.0`).
    pub scale: f32,
    /// Hex foreground color (e.g. `#1f2328`).
    pub foreground: String,
    /// Optional custom macros (`\R` -> `\mathbb{R}`).
    pub macros: HashMap<String, String>,
    /// Optional max width in physical pixels (for auto-scaling long equations).
    pub max_width_px: Option<u32>,
}

impl Default for MathRequest {
    fn default() -> Self {
        Self {
            latex: String::new(),
            display: false,
            font_size_px: 15.0,
            scale: 1.0,
            foreground: "#1f2328".to_string(),
            macros: HashMap::new(),
            max_width_px: None,
        }
    }
}

/// Output of rendering a LaTeX expression.
#[derive(Debug, Clone)]
pub struct MathRenderOutput {
    /// Generated SVG string.
    pub svg: String,
    /// Rasterized RGBA8 bitmap.
    pub bitmap: Bitmap,
    /// Exact baseline depth below the text baseline in logical pixels (from KaTeX layout metrics).
    pub baseline_depth_px: f32,
}

/// Render a LaTeX math expression into SVG + RGBA bitmap.
pub fn render_math(req: &MathRequest) -> Result<MathRenderOutput, MathRenderError> {
    let expanded = expand_simple_macros(&req.latex, &req.macros);
    let ctx = katex_context();

    let layout = katex_native::layout(ctx, &expanded, req.display)
        .map_err(|e| MathRenderError::Katex(e.to_string()))?;

    let px_per_em = f64::from(req.font_size_px.max(8.0));
    let svg = if req.display && layout.tag.is_some() {
        // The tag sits against the right edge of the text column; widths here are in ems.
        let column_px = req
            .max_width_px
            .map_or(720.0, |w| f64::from(w) / f64::from(req.scale.max(0.5)));
        let ems = column_px / px_per_em;
        katex_native::svg::to_svg_display(&layout, px_per_em, &req.foreground, ems)
    } else {
        katex_native::svg::to_svg(&layout, px_per_em, &req.foreground)
    };

    let bitmap = rasterize_svg(&svg, req.scale.max(0.5), req.max_width_px)
        .map_err(|e| MathRenderError::Svg(e.to_string()))?;

    let baseline_depth_px = (layout.depth * px_per_em) as f32;

    Ok(MathRenderOutput {
        svg,
        bitmap,
        baseline_depth_px,
    })
}

fn expand_simple_macros(latex: &str, macros: &HashMap<String, String>) -> String {
    if macros.is_empty() {
        return latex.to_string();
    }
    let mut out = latex.to_string();
    for (k, v) in macros {
        if !k.is_empty() {
            out = out.replace(k, v);
        }
    }
    out
}
