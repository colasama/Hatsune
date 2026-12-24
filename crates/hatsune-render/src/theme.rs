//! Theme tokens shared between `hatsune-render` and `hatsune-ui`.

use serde::{Deserialize, Serialize};

/// Embedded light theme JSON.
pub const LIGHT_THEME_JSON: &str = include_str!("../../../assets/themes/light.json");
/// Embedded dark theme JSON.
pub const DARK_THEME_JSON: &str = include_str!("../../../assets/themes/dark.json");

/// Theme appearance mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Light mode.
    Light,
    /// Dark mode.
    Dark,
}

/// Syntax highlighting color tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyntaxColors {
    /// Keyword color (hex).
    pub keyword: String,
    /// String literal color.
    pub string: String,
    /// Comment color.
    pub comment: String,
    /// Function/method color.
    pub function: String,
    /// Type/struct/class color.
    pub r#type: String,
    /// Numeric literal color.
    pub number: String,
    /// Operator color.
    pub operator: String,
    /// Variable/identifier color.
    pub variable: String,
    /// Attribute/property color.
    pub attribute: String,
    /// Punctuation color.
    pub punctuation: String,
}

/// Color palette for UI and document rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeColors {
    /// Primary canvas background.
    pub background: String,
    /// Sidebar / secondary surface.
    pub surface: String,
    /// Hover surface.
    pub surface_hover: String,
    /// Active selection surface.
    pub surface_active: String,
    /// Subtle divider/border.
    pub border: String,
    /// Primary body text color.
    pub text: String,
    /// Secondary muted text color.
    pub text_muted: String,
    /// Subtle hint text color.
    pub text_subtle: String,
    /// Accent color.
    pub accent: String,
    /// Soft accent background.
    pub accent_muted: String,
    /// `==highlight==` background.
    pub highlight_bg: String,
    /// Code block & inline code background.
    pub code_bg: String,
    /// Code block border.
    pub code_border: String,
    /// Blockquote left border.
    pub blockquote_border: String,
    /// Blockquote text color.
    pub blockquote_text: String,
    /// Table header background.
    pub table_header_bg: String,
    /// Table alternating row background.
    pub table_stripe_bg: String,
    /// Hyperlink color.
    pub link: String,
    /// Saved status dot color.
    pub status_saved: String,
    /// Dirty/unsaved status dot color.
    pub status_dirty: String,
    /// Error status dot color.
    pub status_error: String,
    /// Conflict status dot color.
    pub status_conflict: String,
    /// External file badge color.
    pub external_badge: String,
    /// Code syntax colors.
    pub syntax: SyntaxColors,
    /// Fallback palette for tags without an explicit color.
    pub tag_palette: Vec<String>,
}

/// Typography tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Typography {
    /// Interface font stack.
    pub ui_font: String,
    /// Document body font stack.
    pub body_font: String,
    /// Monospace code font stack.
    pub mono_font: String,
    /// Base body font size in logical pixels.
    pub base_font_size: f32,
    /// Code block font size in logical pixels.
    pub code_font_size: f32,
    /// Body line height multiplier.
    pub line_height: f32,
    /// Scale multipliers for H1..H6.
    pub heading_scales: [f32; 6],
}

/// Spacing and geometry tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spacing {
    /// Maximum content column width.
    pub content_max_width: f32,
    /// Vertical gap between blocks.
    pub block_gap: f32,
    /// Corner radius for code blocks.
    pub code_radius: f32,
    /// Default sidebar width.
    pub sidebar_width: f32,
}

/// Complete Hatsune theme specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    /// Display name.
    pub name: String,
    /// Light or dark mode.
    pub mode: ThemeMode,
    /// Color palette.
    pub colors: ThemeColors,
    /// Typography settings.
    pub typography: Typography,
    /// Spacing tokens.
    pub spacing: Spacing,
}

impl Theme {
    /// Load the built-in light theme.
    pub fn light() -> Self {
        serde_json::from_str(LIGHT_THEME_JSON).expect("embedded light theme JSON must be valid")
    }

    /// Load the built-in dark theme.
    pub fn dark() -> Self {
        serde_json::from_str(DARK_THEME_JSON).expect("embedded dark theme JSON must be valid")
    }

    /// Parse a custom theme from JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// True when this is a dark theme.
    pub fn is_dark(&self) -> bool {
        self.mode == ThemeMode::Dark
    }
}

/// Parse a `#RRGGBB` or `#RRGGBBAA` hex color string into `(r, g, b, a)`.
pub fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some((r, g, b, 255))
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some((r, g, b, a))
        }
        _ => None,
    }
}
