//! Theme colours as GPUI values, plus the interpolation used to cross-fade between themes.

use gpui::{Hsla, Rgba};
use hatsune_render::{SyntaxToken, Theme, ThemeColors, parse_hex_color};

macro_rules! palette {
    ($($name:ident),* $(,)?) => {
        /// Resolved colours of the active theme.
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Palette {
            $(#[doc = concat!("`", stringify!($name), "` token.")] pub $name: Hsla,)*
            syntax: [Hsla; 10],
        }

        impl Palette {
            /// Convert a theme's hex tokens.
            pub fn new(theme: &Theme) -> Self {
                let c: &ThemeColors = &theme.colors;
                let s = &c.syntax;
                Self {
                    $($name: hex(&c.$name),)*
                    syntax: [
                        &s.keyword, &s.string, &s.comment, &s.function, &s.r#type,
                        &s.number, &s.operator, &s.variable, &s.attribute, &s.punctuation,
                    ].map(|h| hex(h)),
                }
            }

            /// Blend two palettes.
            pub fn mix(from: &Self, to: &Self, t: f32) -> Self {
                let mut syntax = to.syntax;
                for (out, a) in syntax.iter_mut().zip(from.syntax) {
                    *out = lerp(a, *out, t);
                }
                Self { $($name: lerp(from.$name, to.$name, t),)* syntax }
            }
        }
    };
}

palette!(
    background,
    surface,
    surface_hover,
    surface_active,
    border,
    text,
    text_muted,
    text_subtle,
    accent,
    accent_muted,
    highlight_bg,
    code_bg,
    code_border,
    blockquote_border,
    blockquote_text,
    table_header_bg,
    table_stripe_bg,
    link,
    status_saved,
    status_dirty,
    status_error,
    status_conflict,
    external_badge,
);

impl Palette {
    /// Colour of a syntax token.
    pub fn syntax(&self, token: SyntaxToken) -> Hsla {
        let i = match token {
            SyntaxToken::Keyword => 0,
            SyntaxToken::String => 1,
            SyntaxToken::Comment => 2,
            SyntaxToken::Function => 3,
            SyntaxToken::Type => 4,
            SyntaxToken::Number => 5,
            SyntaxToken::Operator => 6,
            SyntaxToken::Variable => 7,
            SyntaxToken::Attribute => 8,
            SyntaxToken::Punctuation => 9,
        };
        self.syntax[i]
    }

    /// Text selection background.
    pub fn selection(&self) -> Hsla {
        self.accent.opacity(0.24)
    }
}

/// Parse a hex colour, falling back to mid grey.
pub fn hex(value: &str) -> Hsla {
    let (r, g, b, a) = parse_hex_color(value).unwrap_or((128, 128, 128, 255));
    let f = |v: u8| f32::from(v) / 255.0;
    Rgba {
        r: f(r),
        g: f(g),
        b: f(b),
        a: f(a),
    }
    .into()
}

fn lerp(a: Hsla, b: Hsla, t: f32) -> Hsla {
    if t >= 1.0 {
        return b;
    }
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let m = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
    .into()
}
