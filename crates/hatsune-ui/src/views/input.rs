//! Single-line text field used by the picker, the find bar, and inline renaming.

use crate::actions::{AppAction, EditCommand};
use crate::state::Motion;
use crate::state::lines::{next_grapheme, next_word, prev_grapheme, prev_word, word_at};
use crate::views::bindings::{Run, TEXT};
use crate::views::palette::Palette;
use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, ShapedLine, SharedString,
    Style, Styled, TextAlign, TextRun, UTF16Selection, Window, div, fill, point, px, relative,
    size,
};
use std::ops::Range;

/// Events emitted by a [`TextInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    /// The text changed.
    Changed,
    /// Enter was pressed; `true` with Shift.
    Submit(bool),
    /// Up or down was pressed.
    Step(i32),
    /// Tab was pressed.
    Tab,
}

/// Editable single line of text.
pub struct TextInput {
    text: String,
    anchor: usize,
    head: usize,
    marked: Option<Range<usize>>,
    placeholder: SharedString,
    focus: FocusHandle,
    /// Colours, refreshed by the owner.
    pub palette: Palette,
    line: Option<ShapedLine>,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
}

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    /// Create an empty field.
    pub fn new(placeholder: &'static str, palette: Palette, cx: &mut Context<Self>) -> Self {
        Self {
            text: String::new(),
            anchor: 0,
            head: 0,
            marked: None,
            placeholder: placeholder.into(),
            focus: cx.focus_handle(),
            palette,
            line: None,
            bounds: Bounds::default(),
            scroll: px(0.0),
        }
    }

    /// Current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the text and select `range` of it.
    pub fn set(&mut self, text: impl Into<String>, range: Range<usize>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.marked = None;
        self.anchor = range.start.min(self.text.len());
        self.head = range.end.min(self.text.len());
        cx.notify();
    }

    /// Select everything.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.head = self.text.len();
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let clean = text.replace(['\r', '\n'], " ");
        self.text.replace_range(range.clone(), &clean);
        self.head = range.start + clean.len();
        self.anchor = self.head;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn target(&self, motion: Motion) -> usize {
        match motion {
            Motion::Left => prev_grapheme(&self.text, self.head),
            Motion::Right => next_grapheme(&self.text, self.head),
            Motion::WordLeft => prev_word(&self.text, self.head),
            Motion::WordRight => next_word(&self.text, self.head),
            Motion::DocStart => 0,
            Motion::DocEnd => self.text.len(),
        }
    }

    fn move_to(&mut self, at: usize, select: bool, cx: &mut Context<Self>) {
        self.head = at;
        if !select {
            self.anchor = at;
        }
        cx.notify();
    }

    fn delete(&mut self, to: usize, cx: &mut Context<Self>) {
        let mut range = self.selection();
        if range.is_empty() {
            range = self.head.min(to)..self.head.max(to);
        }
        if !range.is_empty() {
            self.replace(range, "", cx);
        }
    }

    fn run(&mut self, Run(action): &Run, _: &mut Window, cx: &mut Context<Self>) {
        let AppAction::Edit(command) = *action else {
            cx.propagate();
            return;
        };
        let sel = self.selection();
        match command {
            EditCommand::Move(Motion::Left) if !sel.is_empty() => {
                self.move_to(sel.start, false, cx)
            }
            EditCommand::Move(Motion::Right) if !sel.is_empty() => self.move_to(sel.end, false, cx),
            EditCommand::Move(m) => self.move_to(self.target(m), false, cx),
            EditCommand::Select(m) => self.move_to(self.target(m), true, cx),
            EditCommand::MoveRowEdge(end) | EditCommand::SelectRowEdge(end) => {
                let select = matches!(command, EditCommand::SelectRowEdge(_));
                self.move_to(if end { self.text.len() } else { 0 }, select, cx);
            }
            EditCommand::MoveRows(n) => cx.emit(InputEvent::Step(n.into())),
            EditCommand::MovePage(n) => cx.emit(InputEvent::Step(i32::from(n) * 8)),
            EditCommand::SelectAll => self.select_all(cx),
            EditCommand::Newline => cx.emit(InputEvent::Submit(false)),
            EditCommand::SoftNewline => cx.emit(InputEvent::Submit(true)),
            EditCommand::Indent | EditCommand::Outdent => cx.emit(InputEvent::Tab),
            EditCommand::Backspace => self.delete(self.target(Motion::Left), cx),
            EditCommand::DeleteForward => self.delete(self.target(Motion::Right), cx),
            EditCommand::DeleteWordLeft => self.delete(self.target(Motion::WordLeft), cx),
            EditCommand::DeleteWordRight => self.delete(self.target(Motion::WordRight), cx),
            EditCommand::DeleteToLineStart => self.delete(0, cx),
            EditCommand::DeleteToLineEnd => self.delete(self.text.len(), cx),
            EditCommand::Copy | EditCommand::Cut => {
                if !sel.is_empty() {
                    let text = self.text[sel.clone()].to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    if command == EditCommand::Cut {
                        self.replace(sel, "", cx);
                    }
                }
            }
            EditCommand::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.replace(sel, text.trim_end_matches('\n'), cx);
                }
            }
            // Document formatting has no meaning here, and must not reach the editor behind.
            _ => {}
        }
    }

    fn index_at(&self, p: Point<Pixels>) -> usize {
        self.line.as_ref().map_or(0, |line| {
            line.closest_index_for_x(p.x - self.bounds.left() + self.scroll)
                .min(self.text.len())
        })
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = self.index_at(e.position);
        match e.click_count {
            2 => {
                let w = word_at(&self.text, at);
                (self.anchor, self.head) = (w.start, w.end);
                cx.notify();
            }
            n if n > 2 => self.select_all(cx),
            _ => self.move_to(at, e.modifiers.shift, cx),
        }
        cx.stop_propagation();
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if e.pressed_button == Some(MouseButton::Left) {
            self.move_to(self.index_at(e.position), true, cx);
        }
    }
}

/// UTF-16 offset → byte offset.
pub fn from_utf16(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= offset {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// Byte offset → UTF-16 offset.
pub fn to_utf16(text: &str, offset: usize) -> usize {
    text[..offset].chars().map(char::len_utf16).sum()
}

/// Byte range → UTF-16 range.
pub fn range_to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = to_utf16(text, range.start);
    start
        ..start
            + text[range.clone()]
                .chars()
                .map(char::len_utf16)
                .sum::<usize>()
}

/// UTF-16 range → byte range.
pub fn range_from_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    from_utf16(text, range.start)..from_utf16(text, range.end)
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = range_from_utf16(&self.text, &range);
        *actual = Some(range_to_utf16(&self.text, &range));
        Some(self.text[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: range_to_utf16(&self.text, &self.selection()),
            reversed: self.head < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| range_to_utf16(&self.text, r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| range_from_utf16(&self.text, &r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        self.marked = None;
        self.replace(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| range_from_utf16(&self.text, &r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        let start = range.start;
        self.replace(range, text, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(sel) = selected {
            let sel = range_from_utf16(text, &sel);
            (self.anchor, self.head) = (start + sel.start, start + sel.end);
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.line.as_ref()?;
        let range = range_from_utf16(&self.text, &range);
        let x = |i| bounds.left() + line.x_for_index(i) - self.scroll;
        Some(Bounds::from_corners(
            point(x(range.start), bounds.top()),
            point(x(range.end), bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(to_utf16(&self.text, self.index_at(p)))
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context(TEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::run))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .cursor(CursorStyle::IBeam)
            .w_full()
            .child(InputLine { input: cx.entity() })
    }
}

struct InputLine {
    input: Entity<TextInput>,
}

impl Element for InputLine {
    type RequestLayoutState = ();
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ShapedLine> {
        let input = self.input.read(cx);
        let style = window.text_style();
        let empty = input.text.is_empty();
        let shown: SharedString = if empty {
            input.placeholder.clone()
        } else {
            input.text.clone().into()
        };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color: if empty {
                input.palette.text_subtle
            } else {
                input.palette.text
            },
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = style.font_size.to_pixels(window.rem_size());
        Some(window.text_system().shape_line(shown, size, &[run], None))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        line: &mut Option<ShapedLine>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(line) = line.take() else {
            return;
        };
        let focus = self.input.read(cx).focus.clone();
        let focused = focus.is_focused(window);
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let (sel, head, marked, palette, scroll) = self.input.update(cx, |input, _| {
            let caret = if input.text.is_empty() {
                px(0.0)
            } else {
                line.x_for_index(input.head)
            };
            let room = bounds.size.width - px(2.0);
            if caret - input.scroll > room {
                input.scroll = caret - room;
            }
            input.scroll = input.scroll.min(caret).max(px(0.0));
            (
                input.selection(),
                caret,
                input.marked.clone(),
                input.palette,
                input.scroll,
            )
        });
        let origin = point(bounds.left() - scroll, bounds.top());
        let height = bounds.size.height;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if focused && !sel.is_empty() {
                let (a, b) = (line.x_for_index(sel.start), line.x_for_index(sel.end));
                let area = Bounds::new(point(origin.x + a, origin.y), size(b - a, height));
                window.paint_quad(fill(area, palette.selection()));
            }
            let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
            if let Some(m) = marked {
                let (a, b) = (line.x_for_index(m.start), line.x_for_index(m.end));
                let at = point(origin.x + a, bounds.bottom() - px(2.0));
                window.paint_quad(fill(Bounds::new(at, size(b - a, px(1.0))), palette.accent));
            }
            if focused && window.is_window_active() {
                let at = point(origin.x + head, origin.y + px(1.0));
                let caret = Bounds::new(at, size(px(1.5), height - px(2.0)));
                window.paint_quad(fill(caret, palette.accent));
            }
        });
        self.input.update(cx, |input, _| {
            input.line = (!input.text.is_empty()).then_some(line);
            input.bounds = bounds;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_round_trips() {
        let s = "a中😀b";
        for (i, _) in s.char_indices() {
            assert_eq!(from_utf16(s, to_utf16(s, i)), i);
        }
        assert_eq!(range_to_utf16(s, &(1..8)), 1..4);
    }
}
