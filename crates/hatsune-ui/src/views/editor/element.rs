//! Paints the active editor and feeds it pointer and text input.

use crate::views::editor::Target;
use crate::views::editor::layout::Shape;
use crate::views::window::HatsuneWindow;
use gpui::{
    App, Bounds, ContentMask, CursorStyle, DispatchPhase, Element, ElementId, ElementInputHandler,
    Entity, GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, Style, TextAlign,
    Window, fill, point, px, quad, relative, size,
};
use hatsune_core::EditorMode;
use std::time::Duration;

/// Element drawing the active document of a [`HatsuneWindow`].
pub struct EditorElement {
    /// Owning window view.
    pub view: Entity<HatsuneWindow>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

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
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.view.update(cx, |this, cx| {
            let dt = this.editor_clock.tick(std::time::Instant::now());
            let busy = this
                .editor()
                .is_some_and(|mut e| e.frame(bounds, dt, window));
            if busy {
                window.request_animation_frame();
            }
            this.spawn_media(window, cx);
        });
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.view.read(cx).editor_focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        let mask = ContentMask { bounds };
        window.with_content_mask(Some(mask), |window| {
            self.view.update(cx, |this, cx| {
                paint_document(this, bounds, window, cx);
            });
        });
        self.set_cursor(hitbox, window, cx);
        self.listen(hitbox, window);
    }
}

fn paint_document(
    this: &mut HatsuneWindow,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui::Context<HatsuneWindow>,
) {
    let focused = this.editor_focus.is_focused(window) && window.is_window_active();
    let matches = this.find.matches().to_vec();
    let current = this.find.current_range();
    let Some(e) = this.editor() else {
        return;
    };
    let palette = *e.palette;
    let origin = |x: f32, y: f32| {
        point(
            (bounds.left() + px(x)).round(),
            (bounds.top() + px(y - e.pane.scroll)).round(),
        )
    };
    let column = e.pane.column;
    let selection = e.ed.selection();
    let preedit = e.ed.ime.as_ref().map(|i| i.range());
    let reading = e.ed.mode == EditorMode::Reading;
    let line = e.style.line;

    for (top, slot) in e.visible() {
        let Some(layout) = &slot.layout else {
            continue;
        };
        let place = |b: Bounds<Pixels>| {
            let o = origin(column + f32::from(b.origin.x), top + f32::from(b.origin.y));
            Bounds::new(o, b.size)
        };
        for shape in &layout.shapes {
            match shape {
                Shape::Quad {
                    rect,
                    fill,
                    radius,
                    border,
                } => window.paint_quad(quad(
                    place(*rect),
                    px(*radius),
                    *fill,
                    px(if border.is_some() { 1.0 } else { 0.0 }),
                    border.unwrap_or(*fill),
                    gpui::BorderStyle::Solid,
                )),
                Shape::Label {
                    text,
                    at,
                    line_height,
                } => {
                    let o = origin(column + at.0, top + at.1);
                    let _ = text.paint(o, px(*line_height), TextAlign::Left, None, window, cx);
                }
                Shape::Checkbox { rect, done, .. } => {
                    let r = place(*rect);
                    let (bg, border) = if *done {
                        (palette.accent, palette.accent)
                    } else {
                        (palette.background, palette.text_subtle.opacity(0.7))
                    };
                    window.paint_quad(quad(
                        r,
                        px(4.0),
                        bg,
                        px(1.5),
                        border,
                        gpui::BorderStyle::Solid,
                    ));
                    if *done {
                        paint_tick(r, palette.background, window);
                    }
                }
            }
        }

        let span = &slot.unit.span;
        for frag in &layout.frags {
            let base = span.start + frag.base;
            let end = base + frag.len;
            let shown = |r: &std::ops::Range<usize>| {
                let s = r.start.clamp(base, end) - base;
                let e = r.end.clamp(base, end) - base;
                frag.display.to_display(s)..frag.display.to_display(e)
            };
            let from = matches.partition_point(|m| m.end <= base);
            for m in matches[from..].iter().take_while(|m| m.start < end) {
                let strong = current.as_ref() == Some(m);
                for r in frag.rects(shown(m)) {
                    let color = if strong {
                        palette.status_dirty.opacity(0.6)
                    } else {
                        palette.status_dirty.opacity(0.28)
                    };
                    window.paint_quad(fill(inset(place(r), 2.0), color).corner_radii(px(3.0)));
                }
            }
            // The visited match is selected too; one colour is enough to show it.
            let covered = current.as_ref() == Some(&selection);
            if selection.start < end.max(base + 1)
                && selection.end >= base
                && !selection.is_empty()
                && !covered
            {
                let mut rects = frag.rects(shown(&selection));
                // Show that the line break itself is selected.
                if selection.start <= end && selection.end > end && !frag.cell {
                    let (row, x) = frag.locate(frag.len, false);
                    rects.push(Bounds::new(
                        point(px(frag.x + x), px(frag.y + row as f32 * frag.line_height)),
                        size(px(line * 0.28), px(frag.line_height)),
                    ));
                }
                for r in rects {
                    window.paint_quad(fill(place(r), palette.selection()));
                }
            }
            let o = origin(column + frag.x, top + frag.y);
            let lh = px(frag.line_height);
            if frag.line_height > 0.0 {
                if let Some((hang, width)) = &frag.hang {
                    let at = point(o.x - px(*width), o.y);
                    let _ = hang.paint(at, lh, TextAlign::Left, None, window, cx);
                }
                let _ = frag.shaped.paint(o, lh, TextAlign::Left, None, window, cx);
            }
            if let Some(p) = &preedit
                && p.start < end + 1
                && p.end > base
            {
                for r in frag.rects(shown(p)) {
                    let r = place(r);
                    let y = r.bottom() - (lh - px(frag.size * 1.35)) / 2.0;
                    let under = Bounds::new(point(r.left(), y), size(r.size.width, px(1.5)));
                    window.paint_quad(fill(under, palette.accent));
                }
            }
        }
        for pic in &layout.pictures {
            let r = place(pic.rect);
            let radius = px(pic.radius).into();
            let _ = window.paint_image(r, r, radius, pic.image.clone(), 0, false);
        }
        if layout.atomic.is_some()
            && !selection.is_empty()
            && selection.start < span.end
            && selection.end > span.start
        {
            let all = Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(e.pane.width), px(layout.height)),
            );
            window.paint_quad(fill(place(all), palette.selection()).corner_radii(px(6.0)));
        }
        if slot.dim > 0.01 {
            let area = Bounds::new(
                point(bounds.left(), origin(0.0, top).y),
                size(bounds.size.width, px(layout.height)),
            );
            window.paint_quad(fill(area, palette.background.opacity(slot.dim)));
        }
    }

    let idle = e.pane.activity.elapsed();
    let caret = e.pane.caret.filter(|_| focused && !reading);
    if let Some(c) = caret {
        let (alpha, wake) = blink(idle, e.reduce_motion);
        let at = point(
            bounds.left() + px(column + c.x - 1.0),
            bounds.top() + px(c.y - e.pane.scroll),
        );
        let bar = Bounds::new(at, size(px(2.0), px(c.h)));
        window.paint_quad(fill(bar, palette.accent.opacity(alpha)).corner_radii(px(1.0)));
        let thumb = e.pane.thumb().map(|t| (t, e.pane.bar));
        let appear = e.pane.appear;
        paint_overlay(bounds, thumb, appear, &palette, window);
        match wake {
            Some(delay) if delay.is_zero() => window.request_animation_frame(),
            Some(delay) => this.wake_after(delay, cx),
            None => {}
        }
    } else {
        let thumb = e.pane.thumb().map(|t| (t, e.pane.bar));
        paint_overlay(bounds, thumb, e.pane.appear, &palette, window);
    }
}

fn paint_overlay(
    bounds: Bounds<Pixels>,
    thumb: Option<(Bounds<Pixels>, f32)>,
    appear: f32,
    palette: &crate::views::palette::Palette,
    window: &mut Window,
) {
    if appear < 1.0 {
        window.paint_quad(fill(bounds, palette.background.opacity(1.0 - appear)));
    }
    if let Some((thumb, alpha)) = thumb
        && alpha > 0.01
    {
        let color = palette.text_subtle.opacity(0.5 * alpha);
        window.paint_quad(fill(thumb, color).corner_radii(px(3.0)));
    }
}

fn inset(b: Bounds<Pixels>, y: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(b.left(), b.top() + px(y)),
        size(b.size.width, b.size.height - px(y * 2.0)),
    )
}

fn paint_tick(r: Bounds<Pixels>, color: gpui::Hsla, window: &mut Window) {
    let at = |x: f32, y: f32| point(r.left() + r.size.width * x, r.top() + r.size.height * y);
    let mut path = gpui::PathBuilder::stroke(px(1.8));
    path.move_to(at(0.26, 0.53));
    path.line_to(at(0.43, 0.70));
    path.line_to(at(0.75, 0.33));
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Caret opacity after `idle` time, and when to look again (`ZERO` for the next frame).
fn blink(idle: Duration, steady: bool) -> (f32, Option<Duration>) {
    const HOLD: f32 = 0.55;
    const PERIOD: f32 = 1.1;
    const FADE: f32 = 0.14;
    let t = idle.as_secs_f32();
    // Stop after a while so an abandoned window costs nothing.
    if steady || t > 20.0 {
        return (1.0, None);
    }
    let phase = t % PERIOD;
    let after = |s: f32| Some(Duration::from_secs_f32(s.max(0.002)));
    if phase < HOLD {
        (1.0, after(HOLD - phase))
    } else if phase < HOLD + FADE {
        (1.0 - (phase - HOLD) / FADE, Some(Duration::ZERO))
    } else if phase < PERIOD - FADE {
        (0.0, after(PERIOD - FADE - phase))
    } else {
        ((phase - PERIOD + FADE) / FADE, Some(Duration::ZERO))
    }
}

impl EditorElement {
    fn set_cursor(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
        let pos = window.mouse_position();
        let follow = window.modifiers().secondary(cx);
        let style = self.view.update(cx, |this, _| {
            let e = this.editor()?;
            if e.pane.bar_grab.is_some() || e.pane.over_bar(pos) {
                return Some(CursorStyle::Arrow);
            }
            let (x, y) = e.pane.to_doc(pos);
            let reading = e.ed.mode == EditorMode::Reading;
            let link = (follow || reading) && e.link_under(x, y).is_some();
            let pointer = link || e.target_at(x, y).is_some();
            Some(if pointer {
                CursorStyle::PointingHand
            } else if reading {
                CursorStyle::Arrow
            } else {
                CursorStyle::IBeam
            })
        });
        window.set_cursor_style(style.unwrap_or(CursorStyle::Arrow), hitbox);
    }

    fn listen(&self, hitbox: &Hitbox, window: &mut Window) {
        let (view, area) = (self.view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.is_hovered(window) {
                view.update(cx, |this, cx| this.editor_mouse_down(event, window, cx));
            }
        });
        let (view, area) = (self.view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let hovered = area.is_hovered(window);
                view.update(cx, |this, cx| {
                    this.editor_mouse_move(event, hovered, window, cx)
                });
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                view.update(cx, |this, cx| this.editor_mouse_up(cx));
            }
        });
        let (view, area) = (self.view.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
                view.update(cx, |this, cx| {
                    if let Some(e) = this.editor() {
                        let delta = event.delta.pixel_delta(px(e.style.line * 1.6));
                        e.pane.scroll_by(-f32::from(delta.y));
                        cx.notify();
                    }
                });
            }
        });
    }
}

impl crate::views::editor::Pane {
    /// Whether a window position is over the scrollbar track.
    pub fn over_bar(&self, p: Point<Pixels>) -> bool {
        self.bar > 0.1 && self.bounds.contains(&p) && p.x > self.bounds.right() - px(14.0)
    }
}

impl HatsuneWindow {
    fn editor_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        window.focus(&self.editor_focus.clone(), cx);
        cx.notify();
        let screen_y = f32::from(event.position.y);
        let Some(mut e) = self.editor() else {
            return;
        };
        if event.button == MouseButton::Left && e.pane.over_bar(event.position) {
            if let Some(thumb) = e.pane.thumb() {
                let inside = event.position.y >= thumb.top() && event.position.y <= thumb.bottom();
                let grab = if inside {
                    f32::from(event.position.y - thumb.top())
                } else {
                    f32::from(thumb.size.height) / 2.0
                };
                e.pane.bar_grab = Some(grab);
                e.pane.drag_thumb(screen_y - grab);
            }
            return;
        }
        let (x, y) = e.pane.to_doc(event.position);
        let reading = e.ed.mode == EditorMode::Reading;
        if event.button == MouseButton::Right {
            let (at, _) = e.hit(x, y, window);
            let sel = e.ed.selection();
            if sel.is_empty() || at < sel.start || at > sel.end {
                e.ed.finish_ime();
                let at = e.ed.snap_nearest(at);
                e.ed.set_cursor(at, at);
            }
            self.open_editor_menu(event.position, cx);
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        match e.target_at(x, y) {
            Some(Target::Checkbox(at)) => {
                if !e.ed.save.read_only {
                    e.ed.toggle_task_at(at);
                }
                return;
            }
            Some(Target::Heading(block)) => {
                self.jump_to_block(block, cx);
                return;
            }
            None => {}
        }
        if (event.modifiers.secondary(cx) || reading)
            && let Some(link) = e.link_under(x, y)
        {
            self.open_link(&link, window, cx);
            return;
        }

        e.ed.finish_ime();
        let (hit, upstream) = e.hit(x, y, window);
        let at = e.ed.snap_nearest(hit);
        let anchor = if event.modifiers.shift {
            e.ed.cursor.anchor
        } else {
            at
        };
        match event.click_count {
            0 | 1 => {
                e.ed.set_cursor(anchor, at);
                e.pane.start_drag(super::Drag::Chars, upstream);
            }
            2 => {
                let word = e.ed.select_word(at);
                e.pane.start_drag(super::Drag::Words(word), false);
            }
            _ => {
                let line = e.ed.select_line(at);
                e.pane.start_drag(super::Drag::Lines(line), false);
            }
        }
    }

    fn editor_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        hovered: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(e) = self.editor() else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            let ended = e.pane.drag.take().is_some() | e.pane.bar_grab.take().is_some();
            let near = hovered && event.position.x > e.pane.bounds.right() - px(14.0);
            if near {
                e.pane.scrolled = std::time::Instant::now();
            }
            // The pointer shape depends on what is underneath.
            if ended || near || hovered {
                cx.notify();
            }
            return;
        }
        if let Some(grab) = e.pane.bar_grab {
            e.pane.drag_thumb(f32::from(event.position.y) - grab);
            cx.notify();
            return;
        }
        let Some(drag) = e.pane.drag.clone() else {
            return;
        };
        let b = e.pane.bounds;
        let over = if event.position.y < b.top() {
            f32::from(event.position.y - b.top())
        } else if event.position.y > b.bottom() {
            f32::from(event.position.y - b.bottom())
        } else {
            0.0
        };
        if over != 0.0 {
            e.pane.scroll_by(over.clamp(-60.0, 60.0) * 0.4);
            self.autoscroll(event.clone(), window, cx);
        }
        let Some(mut e) = self.editor() else {
            return;
        };
        let (x, y) = e.pane.to_doc(event.position);
        let (hit, upstream) = e.hit(x, y, window);
        let at = e.ed.snap_nearest(hit);
        match drag {
            super::Drag::Chars => {
                let anchor = e.ed.cursor.anchor;
                e.ed.set_cursor(anchor, at);
            }
            super::Drag::Words(first) => {
                let word = e.ed.select_word(at);
                if at < first.start {
                    e.ed.set_cursor(first.end, word.start);
                } else {
                    e.ed.set_cursor(first.start, word.end.max(first.end));
                }
            }
            super::Drag::Lines(first) => {
                let line = e.ed.select_line(at);
                if at < first.start {
                    e.ed.set_cursor(first.end, line.start);
                } else {
                    e.ed.set_cursor(first.start, line.end.max(first.end));
                }
            }
        }
        e.pane.upstream = upstream;
        cx.notify();
    }

    fn editor_mouse_up(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(mut e) = self.editor() {
            e.pane.bar_grab = None;
            if e.pane.drag.take().is_some() {
                // Uncovering syntax must not move the text under the pointer.
                e.pin_caret();
                cx.notify();
            }
        }
    }

    /// Keep scrolling while the pointer rests outside the viewport.
    fn autoscroll(
        &mut self,
        event: MouseMoveEvent,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let position = event.position;
        cx.on_next_frame(window, move |this, window, cx| {
            let dragging = this.editor().is_some_and(|e| e.pane.drag.is_some());
            if dragging && window.mouse_position() == position {
                this.editor_mouse_move(&event, false, window, cx);
            }
        });
    }
}

impl super::Pane {
    fn start_drag(&mut self, drag: super::Drag, upstream: bool) {
        self.drag = Some(drag);
        self.upstream = upstream;
        self.goal_x = None;
        self.chase = super::Chase::Nothing;
        self.touch();
    }

    /// Forget the vertical-movement column.
    pub fn clear_goal(&mut self) {
        self.goal_x = None;
        self.upstream = false;
    }
}
