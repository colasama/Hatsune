//! Turns a [`Unit`] into shaped text and painted decorations, in unit-relative coordinates.

use crate::state::display::{
    Decor, DisplayLine, PLACEHOLDER, Reveal, TextLine, Tone, Unit, UnitKind, code_lines,
    inline_line, source_line, text_lines,
};
use crate::state::editor_state::EditorState;
use crate::state::lines::Marker;
use crate::views::media::{Media, MediaCache, MediaKey, MediaState};
use crate::views::palette::Palette;
use gpui::{
    App, Bounds, Font, FontFallbacks, FontStyle, FontWeight, Hsla, Pixels, RenderImage,
    SharedString, StrikethroughStyle, TextRun, UnderlineStyle, Window, WrappedLine, font, point,
    px, size,
};
use hatsune_core::EditorMode;
use hatsune_markdown::TableAlign;
use hatsune_render::{ImageSource, Theme, resolve_image_source};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

/// Horizontal step per list level.
const LIST_STEP: f32 = 26.0;
/// Horizontal step per quote level.
const QUOTE_STEP: f32 = 18.0;
/// Padding inside code blocks.
const CODE_PAD: f32 = 16.0;

/// Fonts and sizes shared by all units.
pub struct TextStyle {
    /// Prose font.
    pub body: Font,
    /// Code font.
    pub mono: Font,
    /// Chinese has no italics; print sets emphasis in Kaiti instead.
    pub italic_fallbacks: FontFallbacks,
    /// Prose size.
    pub size: f32,
    /// Prose line height.
    pub line: f32,
    /// Code size.
    pub code_size: f32,
    /// Code line height.
    pub code_line: f32,
    /// Heading size multipliers.
    pub headings: [f32; 6],
    /// Foreground colour for formulas.
    pub foreground: String,
    /// Dark theme.
    pub dark: bool,
}

impl TextStyle {
    /// Resolve theme fonts against what is installed.
    pub fn new(theme: &Theme, zoom: f32, cx: &App) -> Self {
        let t = &theme.typography;
        let size = (t.base_font_size * zoom).round();
        let code_size = t.code_font_size * zoom;
        Self {
            body: resolve_font(&t.body_font, cx),
            mono: resolve_font(&t.mono_font, cx),
            italic_fallbacks: FontFallbacks::from_fonts(
                ["Kaiti SC", "KaiTi", "AR PL UKai CN"]
                    .map(Into::into)
                    .to_vec(),
            ),
            size,
            line: (size * t.line_height).round(),
            code_size,
            code_line: (code_size * 1.6).round(),
            headings: t.heading_scales,
            foreground: theme.colors.text.clone(),
            dark: theme.is_dark(),
        }
    }
}

/// Pick the first installed family of a CSS-like font stack.
pub fn resolve_font(stack: &str, cx: &App) -> Font {
    thread_local! {
        static RESOLVED: RefCell<HashMap<String, SharedString>> = RefCell::default();
    }
    let family = RESOLVED.with_borrow_mut(|cache| {
        cache
            .entry(stack.to_string())
            .or_insert_with(|| {
                let installed = cx.text_system().all_font_names();
                let has = |name: &str| installed.iter().any(|f| f == name);
                for name in stack.split(',').map(str::trim) {
                    match name {
                        "system-ui" | "sans-serif" => return ".SystemUIFont".into(),
                        "ui-monospace" | "monospace" => {
                            let known = [
                                "SF Mono",
                                "Menlo",
                                "Cascadia Code",
                                "Consolas",
                                "DejaVu Sans Mono",
                                "Liberation Mono",
                            ];
                            if let Some(name) = known.into_iter().find(|n| has(n)) {
                                return name.into();
                            }
                        }
                        name if has(name) => return name.to_string().into(),
                        _ => {}
                    }
                }
                ".SystemUIFont".into()
            })
            .clone()
    });
    font(family)
}

/// One visual row of a wrapped line.
#[derive(Debug, Clone)]
pub struct Row {
    /// Display byte range.
    pub range: Range<usize>,
    /// Extent in unwrapped coordinates.
    pub x0: f32,
    /// End in unwrapped coordinates.
    pub x1: f32,
}

/// A shaped line of text placed inside its unit.
pub struct Frag {
    /// Source offset of the line inside the unit.
    pub base: usize,
    /// Source length.
    pub len: usize,
    /// Display text and mapping.
    pub display: DisplayLine,
    /// Shaped text.
    pub shaped: WrappedLine,
    /// Visual rows.
    pub rows: Vec<Row>,
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Height of one row.
    pub line_height: f32,
    /// Font size.
    pub size: f32,
    /// Hanging heading marker and its width.
    pub hang: Option<(WrappedLine, f32)>,
    /// Whether the fragment is a table cell.
    pub cell: bool,
}

impl Frag {
    /// Total height.
    pub fn height(&self) -> f32 {
        self.line_height * self.rows.len() as f32
    }

    /// Row and x position of a source offset relative to the fragment's line.
    /// `upstream` keeps an offset at a wrap boundary on the earlier row.
    pub fn locate(&self, src: usize, upstream: bool) -> (usize, f32) {
        if let Some((hang, width)) = &self.hang
            && src < self.display.hang
        {
            let x: f32 = hang.unwrapped_layout.x_for_index(src).into();
            return (0, x - width);
        }
        self.locate_display(self.display.to_display(src), upstream)
    }

    fn locate_display(&self, at: usize, upstream: bool) -> (usize, f32) {
        let last = self.rows.len() - 1;
        let row = self
            .rows
            .iter()
            .position(|r| at < r.range.end || (upstream && at == r.range.end))
            .unwrap_or(last);
        let x: f32 = self.shaped.unwrapped_layout.x_for_index(at).into();
        (row, x - self.rows[row].x0)
    }

    /// Display offset closest to `x` on `row`, and whether it is an upstream position.
    pub fn display_at(&self, row: usize, x: f32) -> (usize, bool) {
        let r = &self.rows[row];
        let i = self
            .shaped
            .unwrapped_layout
            .closest_index_for_x(px(x.max(0.0) + r.x0))
            .clamp(r.range.start, r.range.end);
        (i, row + 1 < self.rows.len() && i == r.range.end)
    }

    /// Rectangles covering a display range.
    pub fn rects(&self, range: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut out = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            let (s, e) = (
                range.start.max(row.range.start),
                range.end.min(row.range.end),
            );
            if s >= e {
                continue;
            }
            let layout = &self.shaped.unwrapped_layout;
            let a: f32 = layout.x_for_index(s).into();
            let b: f32 = if e == row.range.end {
                row.x1
            } else {
                layout.x_for_index(e).into()
            };
            out.push(Bounds::new(
                point(
                    px(self.x + a - row.x0),
                    px(self.y + i as f32 * self.line_height),
                ),
                size(px(b - a), px(self.line_height)),
            ));
        }
        out
    }
}

/// Non-text painting.
pub enum Shape {
    /// Filled, optionally bordered rectangle.
    Quad {
        /// Area.
        rect: Bounds<Pixels>,
        /// Fill.
        fill: Hsla,
        /// Corner radius.
        radius: f32,
        /// Border colour.
        border: Option<Hsla>,
    },
    /// Shaped label such as a list number.
    Label {
        /// Text.
        text: WrappedLine,
        /// Position.
        at: (f32, f32),
        /// Row height.
        line_height: f32,
    },
    /// Task checkbox.
    Checkbox {
        /// Area.
        rect: Bounds<Pixels>,
        /// Checked state.
        done: bool,
        /// Source offset of the item inside the unit.
        base: usize,
    },
}

/// A picture placed inside a unit.
pub struct Picture {
    /// Image data.
    pub image: Arc<RenderImage>,
    /// Area.
    pub rect: Bounds<Pixels>,
    /// Corner radius.
    pub radius: f32,
}

/// Finished layout of a unit.
#[derive(Default)]
pub struct UnitLayout {
    /// Text.
    pub frags: Vec<Frag>,
    /// Painted beneath text and selection.
    pub shapes: Vec<Shape>,
    /// Pictures and formulas.
    pub pictures: Vec<Picture>,
    /// Links to headings as `(area, block index)`.
    pub jumps: Vec<(Bounds<Pixels>, usize)>,
    /// Total height.
    pub height: f32,
    /// Has no caret positions of its own; clicking enters at this unit-relative offset.
    pub atomic: Option<usize>,
    /// Waiting for media; must be rebuilt when it arrives.
    pub pending: bool,
}

/// Everything a unit layout depends on.
pub struct Builder<'a, 'b> {
    /// Document.
    pub ed: &'a EditorState,
    /// Colours.
    pub palette: &'a Palette,
    /// Fonts.
    pub style: &'a TextStyle,
    /// Column width.
    pub width: f32,
    /// Rendered media.
    pub media: &'a mut MediaCache,
    /// Workspace root for resolving images.
    pub root: Option<PathBuf>,
    /// Window used for shaping.
    pub window: &'b Window,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

impl Builder<'_, '_> {
    /// Lay out `unit`. `caret` is the caret offset inside the unit, if it is there.
    pub fn build(&mut self, unit: &Unit, caret: Option<usize>) -> UnitLayout {
        match &unit.kind {
            UnitKind::Text => self.text(unit, caret),
            UnitKind::Gap => {
                let mut out = self.text(unit, caret);
                let height = (self.style.line * 0.7).round();
                for frag in &mut out.frags {
                    frag.line_height = height;
                }
                out.height = height;
                out
            }
            UnitKind::Source => self.source(unit),
            UnitKind::Code { .. } | UnitKind::Raw => self.code(unit, caret.is_some()),
            UnitKind::Math(latex) => {
                let key = self.math_key(latex, true);
                self.preview(unit, caret.is_some(), key, latex.trim().is_empty(), None)
            }
            UnitKind::Diagram(kind, source) => {
                let key = MediaKey::Diagram {
                    kind: *kind,
                    source: source.clone(),
                    dark: self.style.dark,
                    width: self.width as u32,
                };
                self.preview(unit, caret.is_some(), key, source.trim().is_empty(), None)
            }
            UnitKind::HtmlImage { src, alt, width } => match self.image_key(src) {
                Some(key) => self.preview(unit, caret.is_some(), key, false, *width),
                None => {
                    let _ = alt;
                    self.code(unit, true)
                }
            },
            UnitKind::Table(aligns) => self.table(unit, aligns, caret),
            UnitKind::Rule => self.rule(unit, caret.is_some()),
            UnitKind::Toc => self.toc(unit, caret.is_some()),
        }
    }

    fn math_key(&self, latex: &str, display: bool) -> MediaKey {
        let size = self.style.size * if display { 1.12 } else { 1.04 };
        MediaKey::Math {
            latex: latex.trim().to_string(),
            display,
            size: (size * 10.0) as u32,
            color: self.style.foreground.clone(),
        }
    }

    fn image_key(&self, url: &str) -> Option<MediaKey> {
        let dir = self.ed.save.path.parent();
        match resolve_image_source(url, dir, self.root.as_deref()) {
            ImageSource::Local(path) if path.is_file() => Some(MediaKey::File(path)),
            _ => None,
        }
    }

    fn color(&self, tone: Tone, base: Hsla) -> Hsla {
        let p = self.palette;
        match tone {
            Tone::Text => base,
            Tone::Marker => p.text_subtle.opacity(0.8),
            Tone::Muted => p.text_muted,
            Tone::Link => p.link,
            Tone::Math => p.syntax(hatsune_render::SyntaxToken::Function),
            Tone::Placeholder => p.text.opacity(0.0),
            Tone::Syntax(t) => p.syntax(t),
        }
    }

    fn shape(
        &self,
        line: &DisplayLine,
        base_font: &Font,
        font_size: f32,
        base_color: Hsla,
        wrap: Option<f32>,
    ) -> WrappedLine {
        let runs: Vec<TextRun> = line
            .spans
            .iter()
            .map(|span| {
                let s = &span.style;
                let code = s.code || s.kbd || span.tone == Tone::Math;
                let mut font = if code {
                    self.style.mono.clone()
                } else {
                    base_font.clone()
                };
                if s.bold {
                    font.weight = FontWeight::BOLD;
                }
                if s.italic {
                    font.style = FontStyle::Italic;
                    // Fallback fonts ignore weight, and bold matters more than the slant.
                    if !s.bold {
                        font.fallbacks = Some(self.style.italic_fallbacks.clone());
                    }
                }
                let color = self.color(span.tone, base_color);
                TextRun {
                    len: span.len,
                    font,
                    color: if s.strikethrough {
                        color.opacity(0.6)
                    } else {
                        color
                    },
                    background_color: None,
                    underline: s.underline.then_some(UnderlineStyle {
                        thickness: px(1.0),
                        color: None,
                        wavy: false,
                    }),
                    strikethrough: s.strikethrough.then_some(StrikethroughStyle {
                        thickness: px(1.0),
                        color: None,
                    }),
                }
            })
            .collect();
        self.window
            .text_system()
            .shape_text(
                line.text.clone().into(),
                px(font_size),
                &runs,
                wrap.map(|w| px(w.max(24.0))),
                None,
            )
            .ok()
            .and_then(|mut lines| (!lines.is_empty()).then(|| lines.remove(0)))
            .unwrap_or_default()
    }

    fn label(&self, text: &str, font: &Font, font_size: f32, color: Hsla) -> WrappedLine {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        self.window
            .text_system()
            .shape_text(text.to_string().into(), px(font_size), &[run], None, None)
            .ok()
            .and_then(|mut lines| (!lines.is_empty()).then(|| lines.remove(0)))
            .unwrap_or_default()
    }

    /// Width of one placeholder character at the body size.
    fn placeholder_width(&self) -> f32 {
        let text = PLACEHOLDER.to_string().repeat(10);
        let line = self.label(&text, &self.style.body, self.style.size, self.palette.text);
        f32::from(line.unwrapped_layout.width) / 10.0
    }

    /// Place a display line, adding inline backgrounds, formulas, and images below it.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        out: &mut UnitLayout,
        base: usize,
        len: usize,
        mut display: DisplayLine,
        font: &Font,
        font_size: f32,
        color: Hsla,
        x: f32,
        width: f32,
        mut line_height: f32,
    ) -> f32 {
        let y = out.height;
        let mut hang = None;
        if display.hang > 0 {
            let marker = "#".repeat(display.hang - 1) + " ";
            let shaped = self.label(
                &marker,
                font,
                font_size,
                self.palette.text_subtle.opacity(0.6),
            );
            let w = f32::from(shaped.unwrapped_layout.width);
            hang = Some((shaped, w));
        }
        let shaped = self.shape(&display, font, font_size, color, Some(width));
        let rows = rows_of(&shaped);

        let mut formulas: Vec<(Range<usize>, Media)> = Vec::new();
        for (range, latex) in std::mem::take(&mut display.math) {
            let key = self.math_key(&latex, false);
            if let MediaState::Ready(m) = self.media.get(key) {
                line_height = line_height.max(m.height + 4.0);
                formulas.push((range, m));
            }
        }
        // A line holding nothing but an untouched image takes no text row.
        let bare = display.text.is_empty() && !display.images.is_empty();
        let images = std::mem::take(&mut display.images);
        let frag = Frag {
            base,
            len,
            display,
            shaped,
            rows,
            x,
            y,
            line_height: if bare { 0.0 } else { line_height },
            size: font_size,
            hang,
            cell: false,
        };

        let mut at = 0;
        for span in &frag.display.spans {
            let range = at..at + span.len;
            at = range.end;
            let s = &span.style;
            let (fill, border) = if s.kbd {
                (self.palette.surface, Some(self.palette.border))
            } else if s.code {
                (self.palette.code_bg, None)
            } else if s.highlight {
                (self.palette.highlight_bg, None)
            } else {
                continue;
            };
            let inset = ((line_height - font_size * 1.45) / 2.0).max(1.0);
            for r in frag.rects(range) {
                let grow = if s.highlight { 1.0 } else { 3.0 };
                out.shapes.push(Shape::Quad {
                    rect: rect(
                        f32::from(r.origin.x) - grow,
                        f32::from(r.origin.y) + inset,
                        f32::from(r.size.width) + grow * 2.0,
                        line_height - inset * 2.0,
                    ),
                    fill,
                    radius: 4.0,
                    border,
                });
            }
        }
        let layout = &frag.shaped.unwrapped_layout;
        let (ascent, descent) = (f32::from(layout.ascent), f32::from(layout.descent));
        for (range, m) in formulas {
            if let Some(r) = frag.rects(range).first() {
                let baseline =
                    f32::from(r.origin.y) + (line_height - ascent - descent) / 2.0 + ascent;
                let slack = (f32::from(r.size.width) - m.width) / 2.0;
                out.pictures.push(Picture {
                    image: m.image,
                    rect: rect(
                        f32::from(r.origin.x) + slack,
                        baseline + m.depth - m.height,
                        m.width,
                        m.height,
                    ),
                    radius: 0.0,
                });
            }
        }
        out.height += frag.height();
        out.frags.push(frag);
        for (url, alt) in images {
            self.image(out, &url, &alt, x, width, bare);
        }
        y
    }

    fn image(
        &mut self,
        out: &mut UnitLayout,
        url: &str,
        alt: &str,
        x: f32,
        width: f32,
        bare: bool,
    ) {
        let state = self.image_key(url).map(|key| self.media.get(key));
        match state {
            Some(MediaState::Ready(m)) => {
                let scale = (width / m.width).min(560.0 / m.height).min(1.0);
                out.height += 6.0;
                out.pictures.push(Picture {
                    image: m.image,
                    rect: rect(x, out.height, m.width * scale, m.height * scale),
                    radius: 6.0,
                });
                out.height += m.height * scale + 6.0;
            }
            Some(MediaState::Pending) => {
                out.pending = true;
                out.height += self.style.line * 4.0;
            }
            _ if bare => {
                // Missing or remote: a quiet frame holding the alternative text.
                let text = if alt.is_empty() { url } else { alt };
                let text = self.label(
                    text,
                    &self.style.body,
                    self.style.size * 0.92,
                    self.palette.text_subtle,
                );
                let w = (f32::from(text.unwrapped_layout.width) + 32.0).min(width);
                out.height += 4.0;
                out.shapes.push(Shape::Quad {
                    rect: rect(x, out.height, w, 40.0),
                    fill: self.palette.surface,
                    radius: 6.0,
                    border: Some(self.palette.border),
                });
                out.shapes.push(Shape::Label {
                    text,
                    at: (x + 16.0, out.height),
                    line_height: 40.0,
                });
                out.height += 44.0;
            }
            _ => {}
        }
    }

    fn text(&mut self, unit: &Unit, caret: Option<usize>) -> UnitLayout {
        let mut out = UnitLayout::default();
        let reveal = caret.map_or(Reveal::Nothing, Reveal::At);
        let ph = self.placeholder_width().max(1.0);
        let mut widths: HashMap<String, Option<usize>> = HashMap::new();
        let lines = self.with_math(&mut out, &mut widths, ph, |ed, math| {
            text_lines(ed, unit, reveal, math)
        });
        let first_unit = unit.lines.start == 0;
        let count = lines.len();
        for (i, TextLine { base, decor, line }) in lines.into_iter().enumerate() {
            let len = self.ed.line_range(unit.lines.start + i).len();
            self.text_line(
                &mut out,
                base,
                len,
                decor,
                line,
                i == 0 && first_unit,
                count,
            );
        }
        out
    }

    /// Run `build` with formula widths, queueing the formulas it asks for.
    fn with_math<R>(
        &mut self,
        out: &mut UnitLayout,
        widths: &mut HashMap<String, Option<usize>>,
        ph: f32,
        build: impl FnOnce(&EditorState, &dyn Fn(&str) -> Option<usize>) -> R,
    ) -> R {
        let ed = self.ed;
        let cell = RefCell::new((&mut *self, widths, false));
        let result = build(ed, &|latex| {
            let mut guard = cell.borrow_mut();
            let (this, widths, pending) = &mut *guard;
            if let Some(w) = widths.get(latex) {
                return *w;
            }
            let key = this.math_key(latex, false);
            let n = match this.media.get(key) {
                MediaState::Ready(m) => Some(((m.width + 2.0) / ph).ceil() as usize),
                MediaState::Pending => {
                    *pending = true;
                    None
                }
                MediaState::Failed(_) => None,
            };
            widths.insert(latex.to_string(), n);
            n
        });
        out.pending |= cell.into_inner().2;
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn text_line(
        &mut self,
        out: &mut UnitLayout,
        base: usize,
        len: usize,
        decor: Decor,
        line: DisplayLine,
        first: bool,
        count: usize,
    ) {
        let style = self.style;
        let p = self.palette;
        let indent = decor.quotes as f32 * QUOTE_STEP + decor.depth as f32 * LIST_STEP;
        // Nested code sits in a box of its own, so its text needs some room on the left.
        let indent = indent + if decor.raw { CODE_PAD } else { 0.0 };
        let mut font = style.body.clone();
        let mut color = if decor.quotes > 0 {
            p.blockquote_text
        } else {
            p.text
        };
        let (mut font_size, mut lh) = (style.size, style.line);
        if let Some(level) = decor.heading {
            let i = usize::from(level.clamp(1, 6)) - 1;
            font_size = (style.size * style.headings[i]).round();
            lh = (font_size * 1.35).round().max(style.line);
            font.weight = FontWeight::SEMIBOLD;
            if level == 6 {
                color = p.text_muted;
            }
            if !first && count <= 2 {
                out.height += (font_size * 0.45).round();
            }
        }
        if decor.raw {
            font = style.mono.clone();
            font_size = style.code_size;
            lh = style.code_line;
        }
        if decor.task == Some(true) {
            color = p.text_subtle;
        }
        let top = out.height;
        self.place(
            out,
            base,
            len,
            line,
            &font,
            font_size,
            color,
            indent,
            self.width - indent,
            lh,
        );
        let height = out.height - top;
        if decor.heading.is_some() {
            out.height += (style.line * 0.25).round();
        }
        let row = out.frags.last().map_or(lh, |f| f.line_height);

        for q in 0..decor.quotes {
            out.shapes.push(Shape::Quad {
                rect: rect(q as f32 * QUOTE_STEP + 2.0, top, 3.0, height),
                fill: p.blockquote_border,
                radius: 0.0,
                border: None,
            });
        }
        if decor.raw {
            let x = indent - CODE_PAD;
            out.shapes.insert(
                0,
                Shape::Quad {
                    rect: rect(x, top, self.width - x, height),
                    fill: p.code_bg,
                    radius: 0.0,
                    border: None,
                },
            );
        }
        let mid = top + row / 2.0;
        match (decor.task, decor.marker) {
            (Some(done), _) => {
                let side = (style.size * 1.02).round();
                out.shapes.push(Shape::Checkbox {
                    rect: rect(indent - side - 7.0, (mid - side / 2.0).round(), side, side),
                    done,
                    base,
                });
            }
            (None, Some(Marker::Bullet(_))) => {
                let hollow = decor.depth % 2 == 0;
                let d = (style.size * 0.34).round();
                out.shapes.push(Shape::Quad {
                    rect: rect(indent - 11.0 - d / 2.0, (mid - d / 2.0).round(), d, d),
                    fill: if hollow {
                        p.background.opacity(0.0)
                    } else {
                        p.text_muted
                    },
                    radius: d / 2.0,
                    border: hollow.then_some(p.text_muted),
                });
            }
            (None, Some(Marker::Ordered(n, d))) => {
                let text = self.label(&format!("{n}{d}"), &style.body, style.size, p.text_muted);
                let w = f32::from(text.unwrapped_layout.width);
                out.shapes.push(Shape::Label {
                    text,
                    at: (indent - 7.0 - w, top),
                    line_height: row,
                });
            }
            (None, None) => {}
        }
    }

    fn source(&mut self, unit: &Unit) -> UnitLayout {
        let mut out = UnitLayout::default();
        let TextLine { base, decor, line } = source_line(self.ed, unit);
        let mut font = self.style.mono.clone();
        if decor.heading.is_some() {
            font.weight = FontWeight::BOLD;
        }
        let (font_size, lh, color) = (
            self.style.code_size,
            (self.style.code_size * 1.7).round(),
            self.palette.text,
        );
        // Inline code keeps its colour but not its box: everything is code here.
        let mut line = line;
        line.images.clear();
        for span in &mut line.spans {
            span.style.code = false;
            span.style.kbd = false;
            span.style.highlight = false;
        }
        self.place(
            &mut out,
            base,
            unit.span.len(),
            line,
            &font,
            font_size,
            color,
            0.0,
            self.width,
            lh,
        );
        out
    }

    fn code(&mut self, unit: &Unit, active: bool) -> UnitLayout {
        let mut out = UnitLayout::default();
        let is_code = matches!(unit.kind, UnitKind::Code { fenced: true, .. });
        let color = if is_code || self.ed.mode == EditorMode::Source {
            self.palette.text
        } else {
            self.palette.text_muted
        };
        if !is_code {
            out.height = 10.0;
        }
        let mono = self.style.mono.clone();
        for (i, TextLine { base, line, .. }) in
            code_lines(self.ed, unit, active).into_iter().enumerate()
        {
            let len = self.ed.line_range(unit.lines.start + i).len();
            self.place(
                &mut out,
                base,
                len,
                line,
                &mono,
                self.style.code_size,
                color,
                CODE_PAD,
                self.width - CODE_PAD * 2.0,
                self.style.code_line,
            );
        }
        if !is_code {
            out.height += 10.0;
        }
        out.shapes.insert(
            0,
            Shape::Quad {
                rect: rect(0.0, 0.0, self.width, out.height),
                fill: self.palette.code_bg,
                radius: 8.0,
                border: None,
            },
        );
        out
    }

    /// A block shown as an image, with its source on top while it is being edited.
    fn preview(
        &mut self,
        unit: &Unit,
        active: bool,
        key: MediaKey,
        empty: bool,
        want: Option<u32>,
    ) -> UnitLayout {
        let state = if empty {
            MediaState::Pending
        } else {
            self.media.get(key)
        };
        let show_source = active || empty || matches!(state, MediaState::Failed(_));
        let mut out = if show_source {
            self.code(unit, active)
        } else {
            UnitLayout {
                atomic: Some(self.entry(unit)),
                ..UnitLayout::default()
            }
        };
        match state {
            MediaState::Ready(m) => {
                let mut scale = (self.width / m.width).min(1.0);
                if let Some(w) = want {
                    scale = (w as f32).min(self.width) / m.width;
                }
                let (w, h) = (m.width * scale, m.height * scale);
                out.height += 12.0;
                out.pictures.push(Picture {
                    image: m.image,
                    rect: rect(((self.width - w) / 2.0).round(), out.height, w, h),
                    radius: 0.0,
                });
                out.height += h + 12.0;
            }
            MediaState::Pending if !empty => {
                out.pending = true;
                if !show_source {
                    out.height = self.style.line * unit.lines.len().max(2) as f32;
                }
            }
            MediaState::Failed(message) => {
                let message = message.lines().next().unwrap_or_default().to_string();
                let line = DisplayLine::literal(&message, Tone::Text, Default::default());
                let text = self.shape(
                    &line,
                    &self.style.body,
                    self.style.size * 0.88,
                    self.palette.status_error,
                    Some(self.width),
                );
                let rows = text.wrap_boundaries.len() + 1;
                out.height += 4.0;
                out.shapes.push(Shape::Label {
                    text,
                    at: (2.0, out.height),
                    line_height: self.style.line,
                });
                out.height += self.style.line * rows as f32;
            }
            MediaState::Pending => {}
        }
        out
    }

    /// Where the caret lands when an atomic unit is clicked: the end of its first body line.
    fn entry(&self, unit: &Unit) -> usize {
        let line = (unit.lines.start + 1).min(unit.lines.end - 1);
        self.ed.line_range(line).end - unit.span.start
    }

    fn table(&mut self, unit: &Unit, aligns: &[TableAlign], caret: Option<usize>) -> UnitLayout {
        const PAD_X: f32 = 13.0;
        const PAD_Y: f32 = 7.0;
        let mut out = UnitLayout {
            height: 4.0,
            ..UnitLayout::default()
        };
        let Some(block) = unit.block.map(|i| &self.ed.parsed.blocks[i]) else {
            return self.code(unit, true);
        };
        let cells = self.ed.table_cells(block);
        let cols = cells.rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let ph = self.placeholder_width().max(1.0);
        let reveal = caret.map_or(Reveal::Nothing, Reveal::At);
        let source = self.ed.source().clone();

        let mut lines: Vec<Vec<(Range<usize>, DisplayLine)>> = Vec::new();
        let mut natural = vec![36.0f32; cols];
        for (r, row) in cells.rows.iter().enumerate() {
            let mut line_row = Vec::new();
            for (c, cell) in row.iter().enumerate() {
                let rel = cell.start - unit.span.start..cell.end - unit.span.start;
                let reveal = reveal.within(&rel);
                let mut widths = HashMap::new();
                let line = self.with_math(&mut out, &mut widths, ph, |ed, math| {
                    inline_line(&source[cell.clone()], 0, reveal, &ed.refs, math)
                });
                let font = self.cell_font(r);
                let shaped = self.shape(&line, &font, self.style.size, self.palette.text, None);
                natural[c] = natural[c].max(f32::from(shaped.unwrapped_layout.width).ceil() + 1.0);
                line_row.push((rel, line));
            }
            lines.push(line_row);
        }
        let widths = fit_columns(&natural, self.width - cols as f32 * PAD_X * 2.0);
        let total: f32 = widths.iter().sum::<f32>() + cols as f32 * PAD_X * 2.0;
        let top = out.height;
        let rows = lines.len();
        let mut row_tops = vec![top];
        for (r, row) in lines.into_iter().enumerate() {
            let row_top = out.height;
            let mut row_height = self.style.line;
            let font = self.cell_font(r);
            let mut x = PAD_X;
            let mut shapes_from = out.shapes.len();
            if r % 2 == 0 {
                let fill = if r == 0 {
                    self.palette.table_header_bg
                } else {
                    self.palette.table_stripe_bg
                };
                out.shapes.push(Shape::Quad {
                    rect: rect(0.0, row_top, total, 0.0),
                    fill,
                    radius: 0.0,
                    border: None,
                });
                shapes_from += 1;
            }
            for (c, (rel, line)) in row.into_iter().enumerate() {
                out.height = row_top + PAD_Y;
                let shape_from = out.shapes.len();
                let picture_from = out.pictures.len();
                self.place(
                    &mut out,
                    rel.start,
                    rel.len(),
                    line,
                    &font,
                    self.style.size,
                    self.palette.text,
                    x,
                    widths[c],
                    self.style.line,
                );
                row_height = row_height.max(out.height - row_top - PAD_Y);
                if let Some(frag) = out.frags.last_mut() {
                    frag.cell = true;
                    let used = frag.rows.iter().map(|r| r.x1 - r.x0).fold(0.0, f32::max);
                    let free = (widths[c] - used).max(0.0);
                    let shift = match aligns.get(c) {
                        Some(TableAlign::Center) => free / 2.0,
                        Some(TableAlign::Right) => free,
                        _ => 0.0,
                    };
                    frag.x += shift;
                    for s in &mut out.shapes[shape_from..] {
                        if let Shape::Quad { rect, .. } = s {
                            rect.origin.x += px(shift);
                        }
                    }
                    for pic in &mut out.pictures[picture_from..] {
                        pic.rect.origin.x += px(shift);
                    }
                }
                x += widths[c] + PAD_X * 2.0;
            }
            let height = row_height + PAD_Y * 2.0;
            if r % 2 == 0
                && let Some(Shape::Quad { rect, .. }) = out.shapes.get_mut(shapes_from - 1)
            {
                rect.size.height = px(height);
            }
            out.height = row_top + height;
            row_tops.push(out.height);
        }
        let height = out.height - top;
        let line = |r| Shape::Quad {
            rect: r,
            fill: self.palette.border,
            radius: 0.0,
            border: None,
        };
        for y in &row_tops[1..rows] {
            out.shapes.push(line(rect(0.0, *y, total, 1.0)));
        }
        let mut x = 0.0;
        for w in &widths[..cols - 1] {
            x += w + PAD_X * 2.0;
            out.shapes.push(line(rect(x, top, 1.0, height)));
        }
        out.shapes.push(Shape::Quad {
            rect: rect(0.0, top, total, height),
            fill: self.palette.background.opacity(0.0),
            radius: 0.0,
            border: Some(self.palette.border),
        });
        out.height += 4.0;
        out
    }

    fn cell_font(&self, row: usize) -> Font {
        let mut font = self.style.body.clone();
        if row == 0 {
            font.weight = FontWeight::SEMIBOLD;
        }
        font
    }

    fn rule(&mut self, unit: &Unit, active: bool) -> UnitLayout {
        let mut out = UnitLayout::default();
        let tone = if active {
            Tone::Marker
        } else {
            Tone::Placeholder
        };
        let text = &self.ed.source()[unit.span.clone()];
        let line = DisplayLine::literal(text, tone, Default::default());
        let body = self.style.body.clone();
        self.place(
            &mut out,
            0,
            unit.span.len(),
            line,
            &body,
            self.style.size,
            self.palette.text,
            0.0,
            self.width,
            self.style.line,
        );
        if !active {
            out.shapes.push(Shape::Quad {
                rect: rect(0.0, (out.height / 2.0).round(), self.width, 1.0),
                fill: self.palette.border,
                radius: 0.0,
                border: None,
            });
        }
        out
    }

    fn toc(&mut self, unit: &Unit, active: bool) -> UnitLayout {
        if active || self.ed.parsed.outline.is_empty() {
            return self.text(unit, Some(0));
        }
        let mut out = UnitLayout {
            atomic: Some(unit.span.len()),
            ..UnitLayout::default()
        };
        let base = self.ed.parsed.outline.iter().map(|h| h.level).min();
        for h in &self.ed.parsed.outline {
            let x = f32::from(h.level - base.unwrap_or(1)) * 20.0;
            let text = self.label(
                &h.text.replace('\n', " "),
                &self.style.body,
                self.style.size,
                self.palette.link,
            );
            let w = f32::from(text.unwrapped_layout.width);
            out.jumps
                .push((rect(x, out.height, w, self.style.line), h.block_index));
            out.shapes.push(Shape::Label {
                text,
                at: (x, out.height),
                line_height: self.style.line,
            });
            out.height += self.style.line;
        }
        out
    }
}

fn rows_of(shaped: &WrappedLine) -> Vec<Row> {
    let layout = &shaped.unwrapped_layout;
    let mut rows = Vec::with_capacity(shaped.wrap_boundaries.len() + 1);
    let (mut start, mut x0) = (0, 0.0);
    for b in &shaped.wrap_boundaries {
        let glyph = &layout.runs[b.run_ix].glyphs[b.glyph_ix];
        let x: f32 = glyph.position.x.into();
        rows.push(Row {
            range: start..glyph.index,
            x0,
            x1: x,
        });
        (start, x0) = (glyph.index, x);
    }
    rows.push(Row {
        range: start..layout.len,
        x0,
        x1: layout.width.into(),
    });
    rows
}

/// Shrink the widest columns first until the table fits.
fn fit_columns(natural: &[f32], available: f32) -> Vec<f32> {
    let mut widths = natural.to_vec();
    if widths.iter().sum::<f32>() <= available {
        return widths;
    }
    // Find the cap `c` such that Σ min(width, c) = available.
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = available;
    let mut cap = 0.0;
    for (i, w) in sorted.iter().enumerate() {
        cap = left / (sorted.len() - i) as f32;
        if *w > cap {
            break;
        }
        left -= w;
    }
    for w in &mut widths {
        *w = w.min(cap.max(36.0));
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::fit_columns;

    #[test]
    fn narrow_columns_keep_their_width() {
        assert_eq!(fit_columns(&[50.0, 60.0], 200.0), [50.0, 60.0]);
        assert_eq!(
            fit_columns(&[50.0, 400.0, 300.0], 350.0),
            [50.0, 150.0, 150.0]
        );
    }
}
