//! The document editor: a virtualised, custom-painted element with its own scrolling and caret.

pub mod element;
pub mod layout;

use crate::state::display::{Unit, UnitKind, units};
use crate::state::editor_state::EditorState;
use crate::views::media::MediaCache;
use crate::views::motion::{CARET, PANEL, SCROLL};
use crate::views::palette::Palette;
use gpui::{Bounds, Pixels, Window, point, px, size};
use hatsune_core::{CursorPosition, EditorMode};
use layout::{Builder, Shape, TextStyle, UnitLayout};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Space above the first line.
const PAD_TOP: f32 = 36.0;
/// Units laid out beyond the viewport edge.
const OVERSCAN: f32 = 240.0;

/// A unit with its cached layout.
pub struct Slot {
    /// What it shows.
    pub unit: Unit,
    /// Finished layout, if it has been on screen.
    pub layout: Option<Rc<UnitLayout>>,
    content: u64,
    key: u64,
    height: f32,
    measured: bool,
    /// Focus-mode dimming.
    pub dim: f32,
}

/// How a drag extends the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drag {
    /// By character from the pressed position.
    Chars,
    /// By word, starting with this one.
    Words(Range<usize>),
    /// By line, starting with this one.
    Lines(Range<usize>),
}

/// Where the viewport should go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chase {
    /// Stay.
    Nothing,
    /// Keep the caret in view.
    Caret,
    /// Centre the caret.
    Center,
    /// Put the caret's line near the top.
    Top,
}

/// Caret position in document coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretBox {
    /// Left edge relative to the text column.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Height.
    pub h: f32,
}

/// Per-document view state.
pub struct Pane {
    slots: Vec<Slot>,
    built: Option<(u64, EditorMode)>,
    /// Scroll offset in pixels.
    pub scroll: f32,
    chase: Chase,
    /// `(block, offset)` from the saved session, applied on first layout.
    pub restore: Option<(usize, f32)>,
    /// Column kept while moving vertically.
    goal_x: Option<f32>,
    /// The caret sits at the end of a wrapped row instead of the start of the next.
    pub upstream: bool,
    reveal: usize,
    /// Pointer selection in progress.
    pub drag: Option<Drag>,
    /// Screen position the caret must keep through the next layout.
    pin: Option<f32>,
    caret: Option<CaretBox>,
    seen: CursorPosition,
    /// Last keystroke or caret movement.
    pub activity: Instant,
    /// Last scroll.
    pub scrolled: Instant,
    /// Scrollbar opacity.
    pub bar: f32,
    /// Grab offset while dragging the scrollbar.
    pub bar_grab: Option<f32>,
    /// Fade-in progress after opening.
    pub appear: f32,
    /// Element bounds of the last frame.
    pub bounds: Bounds<Pixels>,
    column: f32,
    width: f32,
    content_height: f32,
}

impl Pane {
    /// View state for a freshly opened document.
    pub fn new(ed: &EditorState) -> Self {
        let now = Instant::now();
        Self {
            slots: Vec::new(),
            built: None,
            scroll: 0.0,
            chase: Chase::Nothing,
            restore: Some((ed.scroll.block, ed.scroll.offset)),
            goal_x: None,
            upstream: false,
            reveal: ed.cursor.head,
            drag: None,
            pin: None,
            caret: None,
            seen: ed.cursor,
            activity: now,
            scrolled: now,
            bar: 0.0,
            bar_grab: None,
            appear: 0.0,
            bounds: Bounds::default(),
            column: 0.0,
            width: 0.0,
            content_height: 0.0,
        }
    }

    /// First visible top-level block and the offset into it, for the session file.
    pub fn anchor(&self) -> (usize, f32) {
        let mut y = PAD_TOP;
        for slot in &self.slots {
            if y + slot.height > self.scroll
                && let Some(block) = slot.unit.block
            {
                return (
                    block,
                    if self.scroll < PAD_TOP {
                        0.0
                    } else {
                        self.scroll - y
                    },
                );
            }
            y += slot.height;
        }
        (0, 0.0)
    }

    /// Scroll by a pointer delta.
    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll_to(self.scroll + dy);
    }

    /// Jump to an offset.
    pub fn scroll_to(&mut self, y: f32) {
        self.scroll = y.clamp(0.0, self.max_scroll());
        self.chase = Chase::Nothing;
        self.scrolled = Instant::now();
    }

    /// Request a scroll on the next frame.
    pub fn chase(&mut self, chase: Chase) {
        self.chase = chase;
    }

    /// Mark keyboard activity, keeping the caret solid.
    pub fn touch(&mut self) {
        self.activity = Instant::now();
    }

    fn viewport(&self) -> f32 {
        self.bounds.size.height.into()
    }

    fn max_scroll(&self) -> f32 {
        (self.content_height + PAD_TOP + self.viewport() * 0.4 - self.viewport()).max(0.0)
    }

    /// Scrollbar thumb in window coordinates, or `None` if everything fits.
    pub fn thumb(&self) -> Option<Bounds<Pixels>> {
        let view = self.viewport();
        let max = self.max_scroll();
        if max <= 1.0 || view <= 0.0 {
            return None;
        }
        let len = (view * view / (max + view)).max(36.0);
        let y = (view - len) * (self.scroll / max);
        Some(Bounds::new(
            point(self.bounds.right() - px(10.0), self.bounds.top() + px(y)),
            size(px(6.0), px(len)),
        ))
    }

    /// Scroll so the thumb's top is at `y` (window coordinates).
    pub fn drag_thumb(&mut self, y: f32) {
        if let Some(thumb) = self.thumb() {
            let track = self.viewport() - f32::from(thumb.size.height);
            let ratio = (y - f32::from(self.bounds.top())) / track.max(1.0);
            self.scroll_to(ratio * self.max_scroll());
        }
    }

    /// Convert a window position to document coordinates.
    pub fn to_doc(&self, p: gpui::Point<Pixels>) -> (f32, f32) {
        (
            f32::from(p.x - self.bounds.left()) - self.column,
            f32::from(p.y - self.bounds.top()) + self.scroll,
        )
    }
}

/// The active editor together with everything needed to lay it out.
pub struct EditorCx<'a> {
    /// Document.
    pub ed: &'a mut EditorState,
    /// View state.
    pub pane: &'a mut Pane,
    /// Rendered media.
    pub media: &'a mut MediaCache,
    /// Colours.
    pub palette: &'a Palette,
    /// Fonts.
    pub style: &'a TextStyle,
    /// Bumped when colours or fonts change.
    pub style_gen: u64,
    /// Workspace root.
    pub root: Option<PathBuf>,
    /// Preferred column width.
    pub column: f32,
    /// Keep the caret centred.
    pub typewriter: bool,
    /// Dim inactive blocks.
    pub focus_mode: bool,
    /// Skip animations.
    pub reduce_motion: bool,
}

fn hash_of(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl EditorCx<'_> {
    /// Rebuild the unit list after an edit, keeping layouts of untouched units.
    pub fn sync(&mut self) {
        let now = (self.ed.revision, self.ed.mode);
        if self.pane.built == Some(now) {
            return;
        }
        let same_mode = self.pane.built.is_some_and(|(_, mode)| mode == now.1);
        if !same_mode && self.pane.built.is_some() {
            self.pin_caret();
            self.pane.appear = 0.0;
        }
        self.pane.built = Some(now);
        let source = self.ed.source().clone();
        let refs: u64 = self.ed.refs.iter().map(hash_of).fold(0, u64::wrapping_add);
        let outline = hash_of(
            self.ed
                .parsed
                .outline
                .iter()
                .map(|h| &h.text)
                .collect::<Vec<_>>(),
        );
        let fresh: Vec<(Unit, u64)> = units(self.ed)
            .into_iter()
            .map(|u| {
                let toc = if u.kind == UnitKind::Toc { outline } else { 0 };
                let kind = std::mem::discriminant(&u.kind);
                let content = hash_of((&source[u.span.clone()], kind, refs, toc));
                (u, content)
            })
            .collect();
        let mut old = std::mem::take(&mut self.pane.slots);
        let head = old
            .iter()
            .zip(&fresh)
            .take_while(|(s, (_, c))| s.content == *c)
            .count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(fresh[head..].iter().rev())
            .take_while(|(s, (_, c))| s.content == *c)
            .count();
        let new_tail = fresh.len() - tail;
        let mut middle = old.split_off(head);
        let mut kept_tail = middle.split_off(middle.len() - tail).into_iter();
        let mut kept_head = old.into_iter();
        let mut middle = middle.into_iter();
        self.pane.slots = fresh
            .into_iter()
            .enumerate()
            .map(|(i, (unit, content))| {
                let previous = if i < head {
                    kept_head.next()
                } else if i >= new_tail {
                    kept_tail.next()
                } else {
                    middle.next()
                };
                match previous {
                    Some(slot) if slot.content == content => Slot { unit, ..slot },
                    // An edited unit keeps its height until it is measured again.
                    Some(slot) if same_mode => Slot {
                        unit,
                        content,
                        layout: None,
                        key: 0,
                        ..slot
                    },
                    _ => {
                        let height = self.estimate(&unit);
                        Slot {
                            unit,
                            content,
                            layout: None,
                            key: 0,
                            height,
                            measured: false,
                            dim: 0.0,
                        }
                    }
                }
            })
            .collect();
    }

    fn estimate(&self, unit: &Unit) -> f32 {
        let s = self.style;
        let lines = unit.lines.len() as f32;
        match unit.kind {
            UnitKind::Gap => s.line * 0.7,
            UnitKind::Math(_) => 90.0,
            UnitKind::Diagram(..) | UnitKind::HtmlImage { .. } => 280.0,
            UnitKind::Table(_) => (lines - 1.0) * (s.line + 14.0) + 8.0,
            UnitKind::Code { .. } | UnitKind::Raw => lines * s.code_line,
            _ => {
                let per_row = (self.pane.width / (s.size * 0.6)).max(10.0);
                let rows: f32 = unit
                    .lines
                    .clone()
                    .map(|l| {
                        (self.ed.line_range(l).len() as f32 / per_row)
                            .ceil()
                            .max(1.0)
                    })
                    .sum();
                rows * s.line
            }
        }
    }

    fn caret_in(&self, i: usize) -> Option<usize> {
        let span = &self.pane.slots[i].unit.span;
        let at = self.pane.reveal;
        (self.ed.mode == EditorMode::Wysiwyg && span.start <= at && at <= span.end)
            .then(|| at - span.start)
    }

    /// Lay out slot `i` if anything it depends on changed. Returns the height change.
    fn ensure(&mut self, i: usize, window: &Window) -> f32 {
        let caret = self.caret_in(i);
        let slot = &self.pane.slots[i];
        let pending = slot.layout.as_ref().is_some_and(|l| l.pending);
        let key = hash_of((
            slot.content,
            caret,
            self.pane.width.to_bits(),
            self.style_gen,
            self.ed.mode as u8,
            slot.unit.lines.start == 0,
            if pending { self.media.generation } else { 0 },
        ));
        if slot.layout.is_some() && slot.key == key {
            return 0.0;
        }
        let unit = slot.unit.clone();
        let layout = Builder {
            ed: self.ed,
            palette: self.palette,
            style: self.style,
            width: self.pane.width,
            media: self.media,
            root: self.root.clone(),
            window,
        }
        .build(&unit, caret);
        let slot = &mut self.pane.slots[i];
        let grown = layout.height - slot.height;
        slot.height = layout.height;
        slot.measured = true;
        // A layout that just became pending is keyed on the generation it saw.
        slot.key = if layout.pending && !pending { 0 } else { key };
        slot.layout = Some(Rc::new(layout));
        grown
    }

    fn top_of(&self, i: usize) -> f32 {
        PAD_TOP + self.pane.slots[..i].iter().map(|s| s.height).sum::<f32>()
    }

    fn slot_at(&self, offset: usize) -> usize {
        self.pane
            .slots
            .partition_point(|s| s.unit.span.end < offset)
            .min(self.pane.slots.len().saturating_sub(1))
    }

    /// Lay out everything on screen, keeping visible content still while estimates resolve.
    fn layout_visible(&mut self, window: &Window) {
        let mut y = PAD_TOP;
        let mut i = 0;
        while i < self.pane.slots.len() {
            let (h, measured) = (self.pane.slots[i].height, self.pane.slots[i].measured);
            let bottom = self.pane.scroll + self.pane.viewport() + OVERSCAN;
            if y > bottom {
                break;
            }
            if y + h >= self.pane.scroll - OVERSCAN {
                let grown = self.ensure(i, window);
                if (!measured && y < self.pane.scroll) || y + h <= self.pane.scroll {
                    self.pane.scroll += grown;
                    if let Some(caret) = &mut self.pane.caret
                        && caret.y >= y + h
                    {
                        caret.y += grown;
                    }
                }
            }
            y += self.pane.slots[i].height;
            i += 1;
        }
        self.pane.content_height = self.pane.slots.iter().map(|s| s.height).sum();
    }

    /// Caret box for a source offset.
    pub fn locate(&mut self, offset: usize, upstream: bool, window: &Window) -> Option<CaretBox> {
        if self.pane.slots.is_empty() {
            return None;
        }
        let i = self.slot_at(offset);
        self.ensure(i, window);
        let top = self.top_of(i);
        let slot = &self.pane.slots[i];
        let layout = slot.layout.as_ref()?;
        let rel = offset.saturating_sub(slot.unit.span.start);
        let frag = layout
            .frags
            .iter()
            .find(|f| f.base <= rel && rel <= f.base + f.len)
            .or_else(|| layout.frags.iter().rev().find(|f| f.base <= rel));
        let Some(frag) = frag else {
            return Some(CaretBox {
                x: 0.0,
                y: top,
                h: self.style.line,
            });
        };
        let (row, x) = frag.locate((rel - frag.base).min(frag.len), upstream);
        let h = (frag.size * 1.3).round();
        Some(CaretBox {
            x: frag.x + x,
            y: top + frag.y + row as f32 * frag.line_height + (frag.line_height - h) / 2.0,
            h,
        })
    }

    /// Source offset under a document position.
    pub fn hit(&mut self, x: f32, y: f32, window: &Window) -> (usize, bool) {
        let mut top = PAD_TOP;
        let last = self.pane.slots.len().saturating_sub(1);
        for i in 0..self.pane.slots.len() {
            self.ensure_if_near(i, top, window);
            let slot = &self.pane.slots[i];
            if y < top + slot.height || i == last {
                let start = slot.unit.span.start;
                let Some(layout) = &slot.layout else {
                    return (start, false);
                };
                if y >= top + slot.height && i == last && layout.atomic.is_some() {
                    return (slot.unit.span.end, false);
                }
                if let Some(entry) = layout.atomic {
                    return (start + entry, false);
                }
                return Self::hit_unit(start, layout, x, y - top);
            }
            top += slot.height;
        }
        (0, false)
    }

    fn ensure_if_near(&mut self, i: usize, top: f32, window: &Window) {
        let h = self.pane.slots[i].height;
        if top + h >= self.pane.scroll - OVERSCAN
            && top <= self.pane.scroll + self.pane.viewport() + OVERSCAN
        {
            self.ensure(i, window);
        }
    }

    fn hit_unit(start: usize, layout: &UnitLayout, x: f32, y: f32) -> (usize, bool) {
        let distance = |a: f32, b: f32, v: f32| (a - v).max(v - b).max(0.0);
        let nearest = layout.frags.iter().min_by(|a, b| {
            let key = |f: &layout::Frag| {
                let pad = if f.cell { 8.0 } else { 0.0 };
                let right = f.x + f.rows.iter().map(|r| r.x1 - r.x0).fold(0.0, f32::max);
                (
                    distance(f.y - pad, f.y + f.height() + pad, y),
                    distance(f.x, right, x),
                )
            };
            let (ka, kb) = (key(a), key(b));
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        });
        let Some(frag) = nearest else {
            return (start, false);
        };
        let row = if frag.line_height > 0.0 {
            ((y - frag.y) / frag.line_height).floor().max(0.0) as usize
        } else {
            0
        }
        .min(frag.rows.len() - 1);
        if let Some((hang, width)) = &frag.hang
            && row == 0
            && x < frag.x
        {
            let i = hang
                .unwrapped_layout
                .closest_index_for_x(px((x - frag.x + width).max(0.0)));
            return (start + frag.base + i.min(frag.display.hang), false);
        }
        let (disp, upstream) = frag.display_at(row, x - frag.x);
        (start + frag.base + frag.display.to_source(disp), upstream)
    }

    /// Move the caret by visual rows.
    pub fn move_rows(&mut self, rows: i32, select: bool, window: &Window) {
        self.ed.finish_ime();
        self.pane.reveal = self.ed.cursor.head;
        let sel = self.ed.selection();
        if !select && !sel.is_empty() {
            let edge = if rows < 0 { sel.start } else { sel.end };
            self.ed.set_cursor(edge, edge);
        }
        let anchor = self.ed.cursor.anchor;
        for _ in 0..rows.unsigned_abs() {
            let head = self.ed.cursor.head;
            let Some(caret) = self.locate(head, self.pane.upstream, window) else {
                return;
            };
            let goal = *self.pane.goal_x.get_or_insert(caret.x);
            let (to, upstream) = self
                .next_row(head, caret, goal, rows > 0, window)
                .unwrap_or_else(|| {
                    let end = if rows > 0 { self.ed.source().len() } else { 0 };
                    (self.ed.snap_nearest(end), false)
                });
            self.ed.set_cursor(if select { anchor } else { to }, to);
            self.pane.upstream = upstream;
            self.pane.reveal = to;
        }
    }

    /// Offset on the closest visual row above or below `caret`.
    fn next_row(
        &mut self,
        head: usize,
        caret: CaretBox,
        goal: f32,
        down: bool,
        window: &Window,
    ) -> Option<(usize, bool)> {
        let mut i = self.slot_at(head);
        let mid = caret.y + caret.h / 2.0;
        loop {
            self.ensure(i, window);
            let top = self.top_of(i);
            let slot = &self.pane.slots[i];
            let start = slot.unit.span.start;
            let layout = slot.layout.clone()?;
            let is_home = start <= head && head <= slot.unit.span.end;
            if layout.atomic.is_some() && !is_home {
                // Enter from the side the caret comes from.
                let line = if down {
                    slot.unit.lines.start
                } else {
                    slot.unit.lines.end - 1
                };
                return Some((self.ed.line_range(line).start, false));
            }
            let rows = layout.frags.iter().flat_map(|f| {
                (0..f.rows.len()).map(move |r| {
                    let center = top + f.y + (r as f32 + 0.5) * f.line_height;
                    (f, r, center)
                })
            });
            let beyond = |c: f32| {
                if is_home {
                    if down { c > mid + 2.0 } else { c < mid - 2.0 }
                } else {
                    true
                }
            };
            let best = rows
                .filter(|(f, _, c)| f.line_height > 0.0 && beyond(*c))
                .min_by(|a, b| {
                    let gap = |c: f32| (c - mid).abs();
                    // Cells of one table row share a centre; the goal column decides.
                    let side = |f: &layout::Frag| {
                        let right = f.x + f.rows.iter().map(|r| r.x1 - r.x0).fold(0.0, f32::max);
                        (f.x - goal).max(goal - right).max(0.0)
                    };
                    gap(a.2)
                        .total_cmp(&gap(b.2))
                        .then(side(a.0).total_cmp(&side(b.0)))
                });
            if let Some((frag, row, _)) = best {
                let (disp, upstream) = frag.display_at(row, goal - frag.x);
                let to = start + frag.base + frag.display.to_source(disp);
                return Some((self.ed.snap_nearest(to), upstream));
            }
            if down {
                i += 1;
                if i >= self.pane.slots.len() {
                    return None;
                }
            } else {
                i = i.checked_sub(1)?;
            }
        }
    }

    /// Start or end of the visual row holding the caret.
    pub fn row_edge(&mut self, end: bool, window: &Window) -> Option<(usize, bool)> {
        let head = self.ed.cursor.head;
        let i = self.slot_at(head);
        self.ensure(i, window);
        let slot = &self.pane.slots[i];
        let layout = slot.layout.as_ref()?;
        let rel = head - slot.unit.span.start;
        let frag = layout
            .frags
            .iter()
            .find(|f| f.base <= rel && rel <= f.base + f.len)?;
        let (row, _) = frag.locate(rel - frag.base, self.pane.upstream);
        let base = slot.unit.span.start + frag.base;
        let range = &frag.rows[row].range;
        if end {
            if row + 1 == frag.rows.len() {
                return Some((base + frag.len, false));
            }
            Some((base + frag.display.to_source(range.end), true))
        } else if row == 0 {
            // First to the text, then over a hanging heading marker.
            let content = base + frag.display.hang.max(frag.display.to_source(0));
            let content = if frag.display.text.is_empty() {
                self.ed.line_content_start(head)
            } else {
                content
            };
            Some((if head == content { base } else { content }, false))
                .map(|(o, u)| (self.ed.snap_nearest(o), u))
        } else {
            Some((base + frag.display.to_source(range.start), false))
        }
    }

    /// Remember the caret's place on screen so the next layout cannot move it.
    pub fn pin_caret(&mut self) {
        if let Some(caret) = self.pane.caret {
            let y = caret.y - self.pane.scroll;
            if (0.0..self.pane.viewport()).contains(&y) {
                self.pane.pin = Some(y);
            }
        }
    }

    /// Keep the pressed spot under the pointer through the next layout.
    pub fn pin_at(&mut self, y: f32) {
        self.pane.pin = Some(y);
    }

    /// Update layout, scrolling, and caret for one frame. Returns `true` while animating.
    pub fn frame(&mut self, bounds: Bounds<Pixels>, dt: f32, window: &Window) -> bool {
        let w: f32 = bounds.size.width.into();
        let side = if w < 560.0 { 36.0 } else { 64.0 };
        let width = (w - side * 2.0).min(self.column).max(120.0).floor();
        self.pane.bounds = bounds;
        if (self.pane.width - width).abs() > 0.5 && self.pane.width > 0.0 {
            self.pin_caret();
        }
        self.pane.width = width;
        self.pane.column = ((w - width) / 2.0).round();
        self.sync();

        if self.pane.drag.is_none() {
            self.pane.reveal = self.ed.cursor.head;
        }
        let moved = self.pane.seen != self.ed.cursor;
        if moved {
            self.pane.seen = self.ed.cursor;
            self.pane.activity = Instant::now();
        }
        if let Some((block, offset)) = self.pane.restore.take()
            && (block > 0 || offset > 0.0)
            && let Some(i) = self
                .pane
                .slots
                .iter()
                .position(|s| s.unit.block == Some(block))
        {
            self.pane.scroll = self.top_of(i) + offset;
        }
        self.layout_visible(window);

        let head = self.ed.cursor.head;
        let mut target = self.locate(head, self.pane.upstream, window);
        if let (Some(pin), Some(caret)) = (self.pane.pin.take(), target) {
            let shift = caret.y - pin - self.pane.scroll;
            if shift.abs() > 0.5 {
                self.pane.scroll += shift;
                self.pane.caret = Some(caret);
                self.layout_visible(window);
            }
        }

        let mut busy = false;
        let view = self.pane.viewport();
        if let Some(caret) = target
            && self.pane.chase != Chase::Nothing
        {
            let y = self.pane.scroll;
            let margin = (view * 0.12).min(72.0);
            let goal = match self.pane.chase {
                Chase::Caret if !self.typewriter => {
                    if caret.y < y + margin {
                        caret.y - margin
                    } else if caret.y + caret.h > y + view - margin {
                        caret.y + caret.h + margin - view
                    } else {
                        y
                    }
                }
                Chase::Top => caret.y - 28.0,
                _ => caret.y + caret.h / 2.0 - view * 0.45,
            };
            self.pane.content_height = self.pane.slots.iter().map(|s| s.height).sum();
            let goal = goal.clamp(0.0, self.pane.max_scroll());
            let far = (goal - y).abs() > view * 4.0;
            if self.reduce_motion {
                self.pane.scroll = goal;
            } else if far {
                // Travel the last stretch only; a long blur carries no information.
                self.pane.scroll = goal - (goal - y).signum() * view * 0.8;
            }
            if SCROLL.step(&mut self.pane.scroll, goal, dt, 0.5) {
                busy = true;
            } else {
                self.pane.chase = Chase::Nothing;
            }
            self.layout_visible(window);
            target = self.locate(head, self.pane.upstream, window);
        }
        self.pane.scroll = self.pane.scroll.clamp(0.0, self.pane.max_scroll());

        match (target, &mut self.pane.caret) {
            (Some(to), Some(at)) => {
                let far = (to.y - at.y).abs() > view * 0.7;
                if far || self.reduce_motion || self.pane.drag.is_some() {
                    *at = to;
                } else {
                    busy |= CARET.step(&mut at.x, to.x, dt, 0.3);
                    busy |= CARET.step(&mut at.y, to.y, dt, 0.3);
                    busy |= CARET.step(&mut at.h, to.h, dt, 0.3);
                }
            }
            (to, at) => *at = to,
        }

        let active = self.slot_at(head);
        for (i, slot) in self.pane.slots.iter_mut().enumerate() {
            let goal = if self.focus_mode && i != active {
                0.68
            } else {
                0.0
            };
            if slot.layout.is_none() || self.reduce_motion {
                slot.dim = goal;
            } else {
                busy |= PANEL.step(&mut slot.dim, goal, dt, 0.01);
            }
        }
        if self.reduce_motion {
            self.pane.appear = 1.0;
        }
        busy |= PANEL.step(&mut self.pane.appear, 1.0, dt, 0.01);

        let idle = self.pane.scrolled.elapsed().as_secs_f32();
        let show = idle < 0.9 || self.pane.bar_grab.is_some();
        busy |= PANEL.step(&mut self.pane.bar, f32::from(u8::from(show)), dt, 0.02);
        busy || (show && self.pane.bar_grab.is_none())
    }

    /// Slots on screen with their tops in document coordinates.
    pub fn visible(&self) -> Vec<(f32, &Slot)> {
        let mut y = PAD_TOP;
        let mut out = Vec::new();
        for slot in &self.pane.slots {
            if y > self.pane.scroll + self.pane.viewport() {
                break;
            }
            if y + slot.height >= self.pane.scroll {
                out.push((y, slot));
            }
            y += slot.height;
        }
        out
    }

    /// Checkbox (as a source offset) or heading link under a document position.
    pub fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        let p = |top: f32| point(px(x), px(y - top));
        self.visible().into_iter().find_map(|(top, slot)| {
            let layout = slot.layout.as_ref()?;
            let start = slot.unit.span.start;
            let grown = |r: &Bounds<Pixels>| r.dilate(px(3.0)).contains(&p(top));
            layout
                .shapes
                .iter()
                .find_map(|s| match s {
                    Shape::Checkbox { rect, base, .. } if grown(rect) => {
                        Some(Target::Checkbox(start + base))
                    }
                    _ => None,
                })
                .or_else(|| {
                    layout
                        .jumps
                        .iter()
                        .find(|(r, _)| r.contains(&p(top)))
                        .map(|(_, block)| Target::Heading(*block))
                })
        })
    }

    /// Whether the point is on visible linked text, and the link.
    pub fn link_under(&self, x: f32, y: f32) -> Option<String> {
        self.visible().into_iter().find_map(|(top, slot)| {
            let layout = slot.layout.as_ref()?;
            layout.frags.iter().find_map(|f| {
                let row = ((y - top - f.y) / f.line_height.max(1.0)).floor();
                if row < 0.0 || row as usize >= f.rows.len() {
                    return None;
                }
                let r = &f.rows[row as usize];
                let local = x - f.x;
                if local < 0.0 || local > r.x1 - r.x0 {
                    return None;
                }
                let i = f.shaped.unwrapped_layout.index_for_x(px(local + r.x0))?;
                f.display.link_at(i).map(|l| l.to_string())
            })
        })
    }
}

/// Clickable things that are not text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Task checkbox at a source offset.
    Checkbox(usize),
    /// Table-of-contents entry for a block.
    Heading(usize),
}
