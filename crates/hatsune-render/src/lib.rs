//! Rendering pipeline for Hatsune: theme tokens, block layout, KaTeX math, Mermaid/flow/sequence
//! diagrams, tree-sitter syntax highlighting, SVG rasterization, image loading, and caching.

pub mod cache;
pub mod code;
pub mod diagram;
pub mod image;
pub mod layout;
pub mod math;
pub mod service;
pub mod svg;
pub mod theme;

pub use cache::{RenderCache, RenderCacheKey};
pub use code::{HighlightSpan, SyntaxToken, highlight_code};
pub use diagram::{
    DiagramRenderError, DiagramRenderOutput, render_diagram, transpile_flow_to_mermaid,
    transpile_sequence_to_mermaid,
};
pub use image::{ImageError, ImageSource, decode_local_image, resolve_image_source};
pub use layout::{LayoutBlock, layout_document, visible_block_range};
pub use math::{MathRenderError, MathRenderOutput, MathRequest, render_math};
pub use service::{RenderPriority, RenderResult, RenderService};
pub use svg::{Bitmap, SvgError, rasterize_svg};
pub use theme::{Theme, ThemeColors, ThemeMode, parse_hex_color};
