//! Inline line icons on a 16-unit grid.

use gpui::{Hsla, IntoElement, Styled, Svg, px, svg};

/// Icon shapes used by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Folder tree.
    Files,
    /// Document outline.
    Outline,
    /// Collapsible panel.
    Sidebar,
    /// Disclosure arrow pointing right.
    ChevronRight,
    /// Disclosure arrow pointing down.
    ChevronDown,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Dismiss.
    Close,
    /// Add.
    Plus,
    /// Source mode.
    Code,
    /// Reading mode.
    Book,
    /// Magnifier.
    Search,
    /// Opens elsewhere.
    External,
    /// Checked menu item.
    Check,
    /// Lock.
    Lock,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Self::Files => {
                "M2.5 4.5v7a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1H8L6.5 3.5h-3a1 1 0 0 0-1 1z"
            }
            Self::Outline => "M3 4h10M5.5 8H13M5.5 12H13",
            Self::Sidebar => {
                "M3.5 3h9a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM6.5 3v10"
            }
            Self::ChevronRight => "M6.5 4.5 10 8l-3.5 3.5",
            Self::ChevronDown => "M4.5 6.5 8 10l3.5-3.5",
            Self::ArrowUp => "M8 13V3.5M4 7l4-3.5L12 7",
            Self::ArrowDown => "M8 3v9.5M4 9l4 3.5L12 9",
            Self::Close => "M4.5 4.5l7 7M11.5 4.5l-7 7",
            Self::Plus => "M8 3.5v9M3.5 8h9",
            Self::Code => "M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5",
            Self::Book => {
                "M8 4.5C6.8 3.6 5 3.2 2.5 3.2v9c2.5 0 4.3.4 5.5 1.3 1.2-.9 3-1.3 5.5-1.300v-9c-2.5 0-4.3.4-5.5 1.300zM8 4.500v9"
            }
            Self::Search => "M7 11.500a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.3 10.300l3.2 3.2",
            Self::External => "M6 4h6v6M12 4l-7.5 7.5",
            Self::Check => "M3.5 8.5 6.5 11.5 12.5 5",
            Self::Lock => "M4.5 7.500h7v5h-7zM6 7.500V5.500a2 2 0 0 1 4 0v2",
        }
    }
}

/// Draw `icon` at `size` logical pixels.
pub fn icon(icon: Icon, size: f32, color: Hsla) -> impl IntoElement {
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"><path d="{}"/></svg>"#,
        icon.path()
    );
    let svg: Svg = svg().data(data.as_bytes());
    svg.size(px(size)).flex_none().text_color(color)
}
