//! Root view: owns the application state, runs commands, and composes the shell.

use crate::actions::{AppAction, EditCommand};
use crate::app::{ActiveOverlay, AppState};
use crate::state::EditorState;
use crate::state::editor_state::SaveVisualState;
use crate::theme::resolve_theme;
use crate::views::bindings::{Dismiss, Run, TEXT};
use crate::views::editor::element::EditorElement;
use crate::views::editor::layout::{TextStyle, resolve_font};
use crate::views::editor::{Chase, EditorCx, Pane};
use crate::views::find_bar::FindBar;
use crate::views::input::{TextInput, from_utf16, range_from_utf16, range_to_utf16, to_utf16};
use crate::views::media::{MediaCache, render};
use crate::views::menu::ContextMenu;
use crate::views::motion::{Clock, PANEL};
use crate::views::palette::Palette;
use crate::views::picker::Picker;
use crate::views::sidebar::{Rename, SidebarTab, expand_parents};
use gpui::{
    AnyElement, App, AppContext, Bounds, ClipboardEntry, ClipboardItem, Context, Entity,
    EntityInputHandler, ExternalPaths, FocusHandle, Focusable, FontWeight, ImageFormat,
    InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Pixels, Point, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, UTF16Selection, Window,
    WindowAppearance, WindowBounds, div, point, px, size,
};
use hatsune_core::{
    AttachmentMode, ConvertMode, DocumentOrigin, EditorMode, RelPath, TrashedEntry, WindowGeometry,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Height of the title/tab strip.
pub const BAR: f32 = 42.0;

/// Transient message, optionally undoing a deletion.
pub struct Toast {
    text: String,
    undo: Option<TrashedEntry>,
    until: Instant,
}

/// Root GPUI view wrapping [`AppState`].
pub struct HatsuneWindow {
    /// Application state.
    pub state: AppState,
    /// Focus of the document editor.
    pub editor_focus: FocusHandle,
    /// Frame clock of the editor element.
    pub editor_clock: Clock,
    /// Find and replace.
    pub find: FindBar,
    /// Interface colours, mid-transition while a theme fades.
    pub palette: Palette,
    /// Current sidebar page.
    pub sidebar_tab: SidebarTab,
    /// Entry being renamed.
    pub rename: Option<Rename>,
    /// Open picker (command palette, quick open, search).
    pub picker: Option<Picker>,
    /// Open context menu.
    pub menu: Option<ContextMenu>,
    /// Sidebar reveal progress.
    pub sidebar_t: f32,
    /// Sidebar list scroll position.
    pub tree_scroll: gpui::UniformListScrollHandle,
    /// Outline scroll position.
    pub outline_scroll: gpui::ScrollHandle,
    /// Scroll position of the tab strip.
    pub tabs_scroll: gpui::ScrollHandle,
    toast: Option<Toast>,
    toast_t: f32,
    panes: HashMap<DocumentOrigin, Pane>,
    media: MediaCache,
    fade: (Palette, Palette, f32),
    style: TextStyle,
    style_key: (f32, bool),
    style_gen: u64,
    clock: Clock,
    wake: Option<Task<()>>,
    reduce_motion: bool,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for HatsuneWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.editor_focus.clone()
    }
}

impl HatsuneWindow {
    /// Create a new root window view from an initialized [`AppState`].
    pub fn new(mut state: AppState, window: &mut Window, cx: &mut Context<Self>) -> Self {
        state.system_dark = is_dark(window.appearance());
        state.theme = resolve_theme(state.theme_pref, state.system_dark);
        let palette = Palette::new(&state.theme);
        let editor_focus = cx.focus_handle();
        window.focus(&editor_focus, cx);

        let find = FindBar::new(palette, cx);
        let subscriptions = vec![
            cx.subscribe_in(find.query(), window, Self::on_find_query),
            cx.subscribe_in(find.replacement(), window, Self::on_find_replacement),
            cx.observe_window_appearance(window, |this, window, cx| {
                this.state.system_dark = is_dark(window.appearance());
                this.state.theme = resolve_theme(this.state.theme_pref, this.state.system_dark);
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.media.forget_files();
                } else {
                    this.state.tabs.flush_all();
                }
                this.touch_caret();
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                this.record_geometry(window);
                cx.notify();
            }),
        ];
        let tick = cx.spawn(async move |this, cx| {
            let mut ticks = 0_u32;
            loop {
                ticks = ticks.wrapping_add(1);
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if this.state.tick(Instant::now()) {
                        this.media.forget_files();
                        cx.notify();
                    }
                    // Every few seconds is enough for something only a crash would need.
                    if ticks.is_multiple_of(12) {
                        this.remember_scroll();
                        this.state.save_session_if_changed();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        });
        let zoom = state.font_scale;
        let style = TextStyle::new(&state.theme, zoom, cx);
        let dark = state.theme.is_dark();
        let sidebar = state
            .workspace_state
            .as_ref()
            .is_some_and(|w| w.sidebar_visible);
        let mut this = Self {
            state,
            editor_focus,
            editor_clock: Clock::default(),
            find,
            palette,
            sidebar_tab: SidebarTab::Files,
            rename: None,
            picker: None,
            menu: None,
            sidebar_t: f32::from(u8::from(sidebar)),
            tree_scroll: gpui::UniformListScrollHandle::new(),
            outline_scroll: gpui::ScrollHandle::new(),
            tabs_scroll: gpui::ScrollHandle::new(),
            toast: None,
            toast_t: 0.0,
            panes: HashMap::new(),
            media: MediaCache::default(),
            fade: (palette, palette, 1.0),
            style,
            style_key: (zoom, dark),
            style_gen: 1,
            clock: Clock::default(),
            wake: None,
            reduce_motion: false,
            _tick: tick,
            _subscriptions: subscriptions,
        };
        this.enter_tab(window, cx);
        this
    }

    /// The active document with everything needed to lay it out.
    pub fn editor(&mut self) -> Option<EditorCx<'_>> {
        let root = self
            .state
            .workspace_state
            .as_ref()
            .map(|w| w.workspace.root().to_path_buf());
        let tab = self.state.tabs.active_tab_mut()?;
        let pane = self
            .panes
            .entry(tab.origin.clone())
            .or_insert_with(|| Pane::new(&tab.editor));
        Some(EditorCx {
            ed: &mut tab.editor,
            pane,
            media: &mut self.media,
            palette: &self.palette,
            style: &self.style,
            style_gen: self.style_gen,
            root,
            column: self.state.content_width * self.state.font_scale.max(1.0),
            typewriter: self.state.typewriter_mode,
            focus_mode: self.state.focus_mode,
            reduce_motion: self.reduce_motion,
        })
    }

    /// Render media requested during layout on background threads.
    pub fn spawn_media(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.media.trim();
        for key in self.media.take_queue() {
            let service = self.state.render_service.clone();
            let scale = window.scale_factor();
            cx.spawn(async move |this, cx| {
                let job = key.clone();
                let state = cx
                    .background_spawn(async move { render(&job, &service, scale) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.media.insert(key, state);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Redraw after `delay`, replacing any earlier request.
    pub fn wake_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.wake = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
    }

    fn touch_caret(&mut self) {
        if let Some(e) = self.editor() {
            e.pane.touch();
        }
    }

    fn record_geometry(&mut self, window: &Window) {
        let bounds = window.window_bounds();
        let maximized = matches!(bounds, WindowBounds::Maximized(_));
        let b = bounds.get_bounds();
        if let Some(ws) = &mut self.state.workspace_state {
            ws.workspace.session_mut().window = WindowGeometry {
                width: f32::from(b.size.width) as u32,
                height: f32::from(b.size.height) as u32,
                x: f32::from(b.origin.x) as i32,
                y: f32::from(b.origin.y) as i32,
                maximized,
            };
        }
    }

    /// Save everything, including scroll positions.
    pub fn persist(&mut self) {
        for tab in &mut self.state.tabs.tabs {
            tab.editor.finish_ime();
        }
        self.remember_scroll();
        self.state.config.theme = self.state.theme_pref;
        self.state.config.font_scale = self.state.font_scale;
        self.state.config.editor.typewriter_mode = self.state.typewriter_mode;
        let _ = self.state.config.save(&self.state.config_path);
        self.state.save_session_and_flush();
    }

    /// Copy the scroll position of every pane into its document, where the session reads it.
    fn remember_scroll(&mut self) {
        for tab in &mut self.state.tabs.tabs {
            if let Some(pane) = self.panes.get(&tab.origin)
                && pane.restore.is_none()
            {
                (tab.editor.scroll.block, tab.editor.scroll.offset) = pane.anchor();
            }
        }
    }

    /// Show a transient message.
    pub fn say(
        &mut self,
        text: impl Into<String>,
        undo: Option<TrashedEntry>,
        cx: &mut Context<Self>,
    ) {
        let hold = if undo.is_some() { 7 } else { 4 };
        self.toast = Some(Toast {
            text: text.into(),
            undo,
            until: Instant::now() + Duration::from_secs(hold),
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(hold) + Duration::from_millis(30))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn report<T>(&mut self, result: hatsune_core::Result<T>, cx: &mut Context<Self>) -> Option<T> {
        match result {
            Ok(v) => Some(v),
            Err(e) => {
                self.say(error_text(&e), None, cx);
                None
            }
        }
    }

    // --- commands -------------------------------------------------------------------------

    fn on_run(&mut self, Run(action): &Run, window: &mut Window, cx: &mut Context<Self>) {
        self.run(*action, window, cx);
    }

    /// Execute a command.
    pub fn run(&mut self, action: AppAction, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        match action {
            AppAction::Edit(command) => self.edit(command, window, cx),
            AppAction::Undo | AppAction::Redo => {
                if self.editor().is_some_and(|e| !e.ed.is_locked()) {
                    self.state.dispatch(action);
                    self.after_edit(window);
                }
            }
            AppAction::TableAddRow | AppAction::TableAddColumn => {
                self.state.dispatch(action);
                self.after_edit(window);
            }
            AppAction::Quit => {
                self.persist();
                cx.quit();
            }
            AppAction::OpenWorkspace => self.prompt_open(true, window, cx),
            AppAction::OpenExternalFile => self.prompt_open(false, window, cx),
            AppAction::NewFile => self.new_file(self.state.target_dir(), window, cx),
            AppAction::NewFolder => self.new_folder(self.state.target_dir(), window, cx),
            AppAction::RenameFile => {
                // The highlighted entry, which may be a folder, else the open document.
                let selected = self
                    .state
                    .workspace_state
                    .as_ref()
                    .filter(|w| w.sidebar_visible && self.sidebar_tab == SidebarTab::Files)
                    .and_then(|w| RelPath::new(w.selected_path.as_ref()?).ok());
                if let Some(rel) = selected.or_else(|| self.active_rel()) {
                    self.begin_rename(rel, window, cx);
                }
            }
            AppAction::DeleteFile => {
                if let Some(rel) = self.active_rel() {
                    self.trash(&rel, window, cx);
                }
            }
            AppAction::RevealFile => {
                if let Some(tab) = self.state.tabs.active_tab() {
                    cx.reveal_path(&tab.editor.save.path);
                }
            }
            AppAction::SaveNow => {
                let result = self
                    .state
                    .tabs
                    .active_tab_mut()
                    .map(|t| t.editor.flush_save());
                if let Some(result) = result {
                    self.report(result, cx);
                }
            }
            AppAction::CloseTab => {
                if self.state.tabs.tabs.is_empty() {
                    self.persist();
                    window.remove_window();
                } else {
                    self.close_tab(self.state.tabs.active, window, cx);
                }
            }
            AppAction::ReopenTab
            | AppAction::NextTab
            | AppAction::PrevTab
            | AppAction::ActivateTab(_) => {
                self.leave_tab();
                self.state.dispatch(action);
                self.enter_tab(window, cx);
            }
            AppAction::ToggleSourceMode => self.toggle_mode(EditorMode::Source, window, cx),
            AppAction::ToggleReadingMode => self.toggle_mode(EditorMode::Reading, window, cx),
            AppAction::ShowFiles => self.show_sidebar(SidebarTab::Files),
            AppAction::ShowOutline => self.show_sidebar(SidebarTab::Outline),
            AppAction::OpenCommandPalette => {
                self.open_picker(ActiveOverlay::CommandPalette, window, cx);
            }
            AppAction::QuickOpen => self.open_picker(ActiveOverlay::QuickOpen, window, cx),
            AppAction::EditTags => {
                if let Some(rel) = self.active_rel() {
                    self.open_tags(rel, window, cx);
                }
            }
            AppAction::SearchWorkspace => self.open_picker(ActiveOverlay::Search, window, cx),
            AppAction::Find => self.open_find(false, window, cx),
            AppAction::Replace => self.open_find(true, window, cx),
            AppAction::FindNext => self.step_match(true, cx),
            AppAction::FindPrev => self.step_match(false, cx),
            AppAction::ConvertExternalToInternal | AppAction::CopyExternalToInternal => {
                let mode = if action == AppAction::ConvertExternalToInternal {
                    ConvertMode::Move
                } else {
                    ConvertMode::Copy
                };
                let result = self.state.convert_active_external(mode);
                self.report(result, cx);
            }
            AppAction::ToggleTypewriterMode => {
                self.state.dispatch(action);
                if let Some(e) = self.editor() {
                    e.pane.chase(Chase::Caret);
                }
            }
            AppAction::ZoomIn | AppAction::ZoomOut | AppAction::ZoomReset => {
                if let Some(mut e) = self.editor() {
                    e.pin_caret();
                }
                self.state.dispatch(action);
            }
            AppAction::CycleTheme | AppAction::ToggleSidebar | AppAction::ToggleFocusMode => {
                self.state.dispatch(action);
            }
        }
    }

    fn edit(&mut self, command: EditCommand, window: &mut Window, cx: &mut Context<Self>) {
        use EditCommand as E;
        if matches!(command, E::Paste) {
            self.paste(window, cx);
            return;
        }
        let Some(mut e) = self.editor() else {
            return;
        };
        // Commands may refer to rows laid out for an older revision.
        e.sync();
        let vertical = matches!(
            command,
            E::MoveRows(_) | E::SelectRows(_) | E::MovePage(_) | E::SelectPage(_)
        );
        let page = {
            let view = f32::from(e.pane.bounds.size.height);
            ((view * 0.85) / e.style.line).max(1.0) as i32
        };
        let upstream = e.pane.upstream;
        if !vertical {
            e.pane.clear_goal();
        }
        let reading = e.ed.mode == EditorMode::Reading;
        if reading {
            match command {
                E::MoveRows(n) => e.pane.scroll_by(f32::from(n) * e.style.line * 2.0),
                E::MovePage(n) => e.pane.scroll_by(f32::from(n) * page as f32 * e.style.line),
                E::Move(crate::state::Motion::DocStart) => e.pane.scroll_to(0.0),
                E::Move(crate::state::Motion::DocEnd) => e.pane.scroll_to(f32::MAX),
                E::SelectAll => e.ed.select_all(),
                E::Copy => copy(e.ed, cx),
                _ => {}
            }
            return;
        }
        match command {
            E::Move(m) => e.ed.move_caret(m, false),
            E::Select(m) => e.ed.move_caret(m, true),
            E::MoveRows(n) => e.move_rows(n.into(), false, window),
            E::SelectRows(n) => e.move_rows(n.into(), true, window),
            E::MovePage(n) => e.move_rows(i32::from(n) * page, false, window),
            E::SelectPage(n) => e.move_rows(i32::from(n) * page, true, window),
            E::MoveRowEdge(end) | E::SelectRowEdge(end) => {
                e.pane.upstream = upstream;
                if let Some((to, up)) = e.row_edge(end, window) {
                    let select = matches!(command, E::SelectRowEdge(_));
                    let anchor = if select { e.ed.cursor.anchor } else { to };
                    e.ed.finish_ime();
                    e.ed.set_cursor(anchor, to);
                    e.pane.upstream = up;
                }
            }
            E::SelectAll => {
                e.ed.select_all();
                e.pane.touch();
                return;
            }
            E::Newline => drop_bool(e.ed.newline()),
            E::SoftNewline => {
                let sel = e.ed.selection();
                e.ed.replace_range(sel, "\n");
            }
            E::Indent => drop_bool(e.ed.indent(false)),
            E::Outdent => drop_bool(e.ed.indent(true)),
            E::Backspace => drop_bool(e.ed.backspace()),
            E::DeleteForward => drop_bool(e.ed.delete_forward()),
            E::DeleteWordLeft => drop_bool(e.ed.delete_to(crate::state::Motion::WordLeft)),
            E::DeleteWordRight => drop_bool(e.ed.delete_to(crate::state::Motion::WordRight)),
            E::DeleteToLineStart => drop_bool(e.ed.delete_to_line_edge(false)),
            E::DeleteToLineEnd => drop_bool(e.ed.delete_to_line_edge(true)),
            E::Copy => {
                copy(e.ed, cx);
                return;
            }
            E::Cut => {
                copy(e.ed, cx);
                if !e.ed.delete_selection() {
                    e.ed.delete_lines();
                }
            }
            E::MoveLinesUp => drop_bool(e.ed.move_lines(false)),
            E::MoveLinesDown => drop_bool(e.ed.move_lines(true)),
            E::DuplicateLines => drop_bool(e.ed.duplicate_lines()),
            E::DeleteLines => drop_bool(e.ed.delete_lines()),
            E::Inline(f) => drop_bool(e.ed.toggle_inline(f)),
            E::Block(f) => drop_bool(e.ed.toggle_block(f)),
            E::Link => {
                let url = clipboard_url(cx);
                e.ed.insert_link(url.as_deref());
            }
            E::CodeBlock => drop_bool(e.ed.insert_code_block()),
            E::Table => drop_bool(e.ed.insert_table()),
            E::Paste => {}
        }
        self.after_edit(window);
    }

    /// Bring the caret back into view and refresh dependants after an edit or caret move.
    fn after_edit(&mut self, window: &mut Window) {
        let focus = self.editor_focus.clone();
        if let Some(e) = self.editor() {
            e.pane.chase(Chase::Caret);
            e.pane.touch();
        }
        window.notify_text_selection_changed(&focus);
        self.refresh_matches();
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        if self.editor().is_none_or(|e| e.ed.is_locked()) {
            return;
        }
        if let Some(text) = item.text() {
            let text = text.replace("\r\n", "\n");
            if let Some(e) = self.editor() {
                e.pane.clear_goal();
                let sel = e.ed.selected_text();
                let is_url = !sel.is_empty() && !sel.contains('\n') && looks_like_url(&text);
                if is_url {
                    e.ed.insert_link(Some(text.trim()));
                } else if e.ed.table_at(e.ed.cursor.head).is_some() || text == "\n" {
                    e.ed.insert_text(&text);
                } else {
                    e.ed.finish_ime();
                    let sel = e.ed.selection();
                    e.ed.replace_range(sel, &text);
                }
            }
            self.after_edit(window);
            return;
        }
        for entry in item.entries {
            match entry {
                ClipboardEntry::Image(image) => {
                    let ext = extension(image.format);
                    let result = self.store_attachment(None, ext, &image.bytes);
                    if let Some(link) = self.report(result, cx) {
                        self.insert_image(&link, window);
                    }
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.drop_paths(paths.paths(), window, cx);
                }
                ClipboardEntry::String(_) => {}
            }
        }
    }

    fn insert_image(&mut self, link: &str, window: &mut Window) {
        if let Some(e) = self.editor() {
            let sel = e.ed.selection();
            let link = link.replace(' ', "%20");
            e.ed.replace_range(sel, &format!("![]({link})"));
        }
        self.after_edit(window);
    }

    /// Write bytes next to the document (or into the shared assets folder); returns the link.
    fn store_attachment(
        &self,
        name: Option<&str>,
        ext: &str,
        bytes: &[u8],
    ) -> hatsune_core::Result<String> {
        let missing = || hatsune_core::CoreError::NotFound(PathBuf::from("document"));
        let tab = self.state.tabs.active_tab().ok_or_else(missing)?;
        let doc = &tab.editor.save.path;
        let doc_dir = doc.parent().ok_or_else(missing)?;
        let shared = match (
            &self.state.workspace_state,
            self.state.config.attachment_mode,
        ) {
            (Some(ws), AttachmentMode::WorkspaceAssets) if !tab.origin.is_external() => {
                Some(ws.workspace.root().join("assets"))
            }
            _ => None,
        };
        let dir = shared.unwrap_or_else(|| {
            let stem = doc.file_stem().unwrap_or_default().to_string_lossy();
            doc_dir.join(format!("{stem}.assets"))
        });
        std::fs::create_dir_all(&dir)?;
        let name = name.map_or_else(|| format!("image.{ext}"), str::to_string);
        let name = hatsune_core::external::deduplicate_name(&dir, &name);
        let path = dir.join(name);
        std::fs::write(&path, bytes)?;
        Ok(
            hatsune_core::external::relative_path_between(doc_dir, &path)
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
        )
    }

    fn drop_paths(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        for path in paths {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if path.is_dir() {
                self.open_folder(path, window, cx);
            } else if matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp"
            ) {
                if self.editor().is_none_or(|e| e.ed.is_locked()) {
                    continue;
                }
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                let result = std::fs::read(path)
                    .map_err(Into::into)
                    .and_then(|b| self.store_attachment(name.as_deref(), &ext, &b));
                if let Some(link) = self.report(result, cx) {
                    self.insert_image(&link, window);
                }
            } else if matches!(ext.as_str(), "md" | "markdown" | "txt") {
                self.open_path(path, window, cx);
            }
        }
    }

    /// Open what the system hands over, such as a file double-clicked in Finder.
    pub fn open_from_system(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if self.rename.is_some() {
            self.finish_rename(false, window, cx);
        }
        if self.picker.as_ref().is_some_and(|p| !p.closing) {
            self.close_picker(window, cx);
        }
        for path in paths {
            if path.is_dir() {
                self.open_folder(path, window, cx);
            } else {
                self.open_path(path, window, cx);
            }
        }
        window.activate_window();
    }

    // --- documents ------------------------------------------------------------------------

    fn active_rel(&self) -> Option<RelPath> {
        match &self.state.tabs.active_tab()?.origin {
            DocumentOrigin::Internal(rel) => Some(rel.clone()),
            DocumentOrigin::External(_) => None,
        }
    }

    fn leave_tab(&mut self) {
        if let Some(e) = self.editor() {
            e.ed.finish_ime();
            e.pane.drag = None;
        }
    }

    /// Focus the now active tab and sync everything that follows it.
    pub fn enter_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.editor_focus.clone(), cx);
        if let Some(rel) = self.active_rel()
            && let Some(ws) = &mut self.state.workspace_state
        {
            expand_parents(ws, &rel);
            ws.selected_path = Some(rel.as_str().to_string());
        }
        if let Some(e) = self.editor() {
            e.pane.appear = 0.0;
            e.pane.touch();
        }
        self.reveal_selected();
        self.tabs_scroll.scroll_to_item(self.state.tabs.active);
        self.refresh_matches();
        cx.notify();
    }

    /// Open a document in a tab.
    pub fn open_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_tab();
        let result = self.state.open_file(path);
        if self.report(result, cx).is_some() {
            self.enter_tab(window, cx);
        }
    }

    /// Open a workspace document in a tab.
    pub fn open_rel(&mut self, rel: &RelPath, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_tab();
        let result = self
            .state
            .open_origin(DocumentOrigin::Internal(rel.clone()));
        if self.report(result, cx).is_some() {
            self.enter_tab(window, cx);
        }
    }

    /// Switch to a tab.
    pub fn activate_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index != self.state.tabs.active {
            self.leave_tab();
            self.state.tabs.active = index;
            self.enter_tab(window, cx);
        }
    }

    /// Close a tab.
    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_tab();
        let was_active = index == self.state.tabs.active;
        if let Some(tab) = self.state.tabs.tabs.get(index) {
            self.panes.remove(&tab.origin);
        }
        self.state.close_tab(index);
        if was_active {
            self.enter_tab(window, cx);
        }
        cx.notify();
    }

    /// Open a folder as the workspace.
    pub fn open_folder(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.persist();
        let result = self.state.open_workspace(path);
        if self.report(result, cx).is_some() {
            self.panes.clear();
            self.sidebar_tab = SidebarTab::Files;
            self.enter_tab(window, cx);
        }
    }

    fn prompt_open(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    for path in &paths {
                        if folder {
                            this.open_folder(path, window, cx);
                        } else {
                            this.open_path(path, window, cx);
                        }
                    }
                });
            }
        })
        .detach();
    }

    /// Create a note and open it.
    pub fn new_file(&mut self, dir: Option<RelPath>, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.workspace_state.is_none() {
            self.prompt_open(true, window, cx);
            return;
        }
        self.leave_tab();
        let result = self.state.new_file_in_workspace(dir.as_ref());
        if self.report(result, cx).is_some() {
            self.enter_tab(window, cx);
        }
    }

    /// Create a folder and start naming it.
    pub fn new_folder(
        &mut self,
        dir: Option<RelPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = self.state.new_folder_in_workspace(dir.as_ref());
        if let Some(rel) = self.report(result, cx) {
            if let Some(ws) = &mut self.state.workspace_state {
                if let Some(dir) = dir {
                    ws.expanded_dirs.insert(dir.as_str().to_string());
                }
                ws.selected_path = Some(rel.as_str().to_string());
            }
            self.begin_rename(rel, window, cx);
        }
    }

    /// Commit an inline rename.
    pub fn finish_rename(&mut self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        window.focus(&self.editor_focus.clone(), cx);
        cx.notify();
        let name = rename.input.read(cx).text().to_string();
        if !commit || name.trim().is_empty() || name == rename.shown {
            return;
        }
        let old: Vec<_> = self
            .state
            .tabs
            .tabs
            .iter()
            .map(|t| t.origin.clone())
            .collect();
        let result = self.state.rename_to(&rename.rel, &name);
        if self.report(result, cx).is_some() {
            for (old, tab) in old.into_iter().zip(&self.state.tabs.tabs) {
                if old != tab.origin
                    && let Some(pane) = self.panes.remove(&old)
                {
                    self.panes.insert(tab.origin.clone(), pane);
                }
            }
        }
    }

    /// Move an entry to the trash, offering undo.
    pub fn trash(&mut self, rel: &RelPath, window: &mut Window, cx: &mut Context<Self>) {
        let name = display_name(rel);
        let result = self.state.trash_entry(rel);
        if let Some(entry) = self.report(result, cx) {
            self.enter_tab(window, cx);
            self.say(format!("已删除 {name}"), Some(entry), cx);
        }
    }

    fn undo_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.toast.take().and_then(|t| t.undo) else {
            return;
        };
        let result = self.state.restore_entry(entry);
        if let Some(rel) = self.report(result, cx)
            && rel.is_markdown()
        {
            self.open_rel(&rel, window, cx);
        }
        cx.notify();
    }

    fn toggle_mode(&mut self, mode: EditorMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.editor() {
            e.ed.finish_ime();
            e.ed.mode = if e.ed.mode == mode {
                EditorMode::Wysiwyg
            } else {
                mode
            };
            let at = e.ed.snap_nearest(e.ed.cursor.head);
            e.ed.set_cursor(at, at);
        }
        window.focus(&self.editor_focus.clone(), cx);
    }

    /// Scroll to a top-level block and put the caret there.
    pub fn jump_to_block(&mut self, block: usize, cx: &mut Context<Self>) {
        if let Some(e) = self.editor()
            && let Some(b) = e.ed.parsed.blocks.get(block)
        {
            let line = e.ed.line_of(b.span.start);
            let at = e.ed.line_range(line).end;
            e.ed.set_cursor(at, at);
            e.pane.clear_goal();
            e.pane.chase(Chase::Top);
            e.pane.touch();
        }
        cx.notify();
    }

    /// Select a range and centre it.
    pub fn jump_to_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if let Some(e) = self.editor() {
            e.ed.set_cursor(range.start, range.end);
            e.pane.restore = None;
            e.pane.clear_goal();
            e.pane.chase(Chase::Center);
            e.pane.touch();
        }
        cx.notify();
    }

    /// Follow a link from a document.
    pub fn open_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = link.strip_prefix('^') {
            let target = self.editor().and_then(|e| {
                let key = format!("[^{note}]:");
                let at = e.ed.source().find(&key)?;
                Some(at + key.len()..at + key.len())
            });
            if let Some(range) = target {
                self.jump_to_range(range, cx);
            }
            return;
        }
        if link.starts_with("http://")
            || link.starts_with("https://")
            || link.starts_with("mailto:")
        {
            cx.open_url(link);
            return;
        }
        let (path, anchor) = link.split_once('#').unwrap_or((link, ""));
        if !path.is_empty() {
            let path = percent_decode(path);
            let base = self
                .state
                .tabs
                .active_tab()
                .and_then(|t| t.editor.save.path.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let mut target = base.join(&path);
            if !target.exists()
                && let Some(ws) = &self.state.workspace_state
            {
                target = ws.workspace.root().join(&path);
            }
            let known = target
                .extension()
                .is_some_and(|e| e == "md" || e == "markdown");
            if !target.is_file() {
                self.say(format!("找不到 {path}"), None, cx);
                return;
            }
            if !known {
                // Never launch arbitrary files from a document; show them instead.
                cx.reveal_path(&target);
                return;
            }
            self.open_path(&target, window, cx);
        }
        if !anchor.is_empty() {
            let block = self.editor().and_then(|e| {
                let slug = percent_decode(anchor);
                let heading = e.ed.parsed.outline.iter().find(|h| h.slug == slug)?;
                Some(heading.block_index)
            });
            if let Some(block) = block {
                self.jump_to_block(block, cx);
            }
        }
    }

    // --- motion ---------------------------------------------------------------------------

    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reduce_motion = cx.reduce_motion();
        let dt = self.clock.tick(Instant::now());
        let dt = if self.reduce_motion { 10.0 } else { dt };

        let goal = Palette::new(&self.state.theme);
        if goal != self.fade.1 {
            self.fade = (self.palette, goal, 0.0);
        }
        let mut busy = PANEL.step(&mut self.fade.2, 1.0, dt, 0.01);
        let palette = Palette::mix(&self.fade.0, &self.fade.1, self.fade.2);
        let key = (self.state.font_scale, self.state.theme.is_dark());
        if palette != self.palette || key != self.style_key {
            self.palette = palette;
            self.style = TextStyle::new(&self.state.theme, self.state.font_scale, cx);
            self.style_key = key;
            self.style_gen += 1;
            self.find.set_palette(palette, cx);
            for input in [
                self.picker.as_ref().map(|p| p.input.clone()),
                self.rename.as_ref().map(|r| r.input.clone()),
            ]
            .into_iter()
            .flatten()
            {
                input.update(cx, |i, _| i.palette = palette);
            }
        }

        let shown = self
            .state
            .workspace_state
            .as_ref()
            .is_some_and(|w| w.sidebar_visible);
        busy |= PANEL.step(&mut self.sidebar_t, f32::from(u8::from(shown)), dt, 0.004);
        busy |= self.find.animate(dt);
        if let Some(picker) = &mut self.picker {
            busy |= picker.animate(dt);
            if picker.is_gone() {
                self.picker = None;
            }
        }
        if let Some(menu) = &mut self.menu {
            busy |= PANEL.step(&mut menu.t, 1.0, dt, 0.01);
        }
        let live = self
            .toast
            .as_ref()
            .is_some_and(|t| Instant::now() < t.until);
        busy |= PANEL.step(&mut self.toast_t, f32::from(u8::from(live)), dt, 0.01);
        if !live && self.toast_t == 0.0 {
            self.toast = None;
        }
        if busy {
            window.request_animation_frame();
        }
    }

    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.menu.take().is_some() {
            return;
        }
        if self.picker.as_ref().is_some_and(|p| !p.closing) {
            self.close_picker(window, cx);
        } else if self.rename.is_some() {
            self.finish_rename(false, window, cx);
        } else if self.find.open {
            self.close_find(window, cx);
        } else if let Some(e) = self.editor() {
            let head = e.ed.cursor.head;
            e.ed.finish_ime();
            e.ed.set_cursor(head, head);
        }
    }

    // --- shell ----------------------------------------------------------------------------

    fn banner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette;
        let tab = self.state.tabs.active_tab()?;
        let conflict = tab.editor.save_state == SaveVisualState::Conflict;
        let message = tab.editor.status_message.clone()?;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(p.background)
                .border_1()
                .border_color(p.border)
                .hover(|s| s.bg(p.surface_hover))
                .active(|s| s.bg(p.surface_active))
                .cursor_pointer()
                .child(label)
        };
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(6.0))
            .bg(if conflict {
                p.status_conflict.opacity(0.14)
            } else {
                p.accent_muted.opacity(0.5)
            })
            .child(div().flex_1().child(message));
        if conflict {
            row = row
                .child(
                    button("keep-mine", "保留我的").on_click(cx.listener(|this, _, _, cx| {
                        let result = this
                            .state
                            .tabs
                            .active_tab_mut()
                            .map(|t| t.editor.keep_mine());
                        if let Some(result) = result {
                            this.report(result, cx);
                        }
                        cx.notify();
                    })),
                )
                .child(
                    button("load-disk", "载入磁盘").on_click(cx.listener(|this, _, _, cx| {
                        let result = this
                            .state
                            .tabs
                            .active_tab_mut()
                            .map(|t| t.editor.reload_from_disk());
                        if let Some(result) = result {
                            this.report(result, cx);
                        }
                        cx.notify();
                    })),
                );
        } else {
            row = row.child(self.icon_button(
                "dismiss-banner",
                crate::views::icons::Icon::Close,
                false,
                cx.listener(|this, _, _, cx| {
                    if let Some(tab) = this.state.tabs.active_tab_mut() {
                        tab.editor.status_message = None;
                    }
                    cx.notify();
                }),
            ));
        }
        Some(row.into_any_element())
    }

    fn counter(&mut self) -> Option<AnyElement> {
        let p = self.palette;
        let tab = self.state.tabs.active_tab()?;
        let selected = tab.editor.selected_text();
        let count = if selected.is_empty() {
            tab.editor.stats().words
        } else {
            hatsune_markdown::count_words(selected)
        };
        Some(
            div()
                .absolute()
                .bottom(px(8.0))
                .right(px(18.0))
                .px(px(6.0))
                .rounded(px(4.0))
                .bg(p.background.opacity(0.85))
                .text_size(px(11.5))
                .text_color(if selected.is_empty() {
                    p.text_subtle
                } else {
                    p.accent
                })
                .child(format!("{count} 字"))
                .into_any_element(),
        )
    }

    fn toast_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette;
        let toast = self.toast.as_ref()?;
        let undo = toast.undo.is_some();
        let mut card = div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(9.0))
            .bg(p.text)
            .text_color(p.background)
            .shadow_lg()
            .opacity(self.toast_t)
            .child(toast.text.clone());
        if undo {
            card = card.child(
                div()
                    .id("undo-trash")
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.7))
                    .child("撤销")
                    .on_click(cx.listener(|this, _, window, cx| this.undo_trash(window, cx))),
            );
        }
        Some(
            div()
                .absolute()
                .bottom(px(16.0 + 12.0 * self.toast_t))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(card.occlude())
                .into_any_element(),
        )
    }
}

impl Render for HatsuneWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animate(window, cx);
        let p = self.palette;
        let title = self
            .state
            .tabs
            .active_tab()
            .map_or_else(|| "Hatsune".to_string(), |t| t.origin.display_name());
        window.set_window_title(&title);
        let ui = resolve_font(&self.state.theme.typography.ui_font, cx);

        let mut root = div()
            .id("root")
            .relative()
            .flex()
            .size_full()
            .bg(p.background)
            .text_color(p.text)
            .text_size(px(13.0))
            .font_family(ui.family)
            .on_action(cx.listener(Self::on_run))
            .on_action(cx.listener(Self::on_dismiss))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drop_paths(paths.paths(), window, cx);
            }))
            .on_drag_move(cx.listener(Self::resize_sidebar));

        if self.state.is_welcome() {
            root = root.child(self.welcome(cx).into_any_element());
        } else {
            if self.sidebar_t > 0.0 && self.state.workspace_state.is_some() {
                root = root.child(self.sidebar(window, cx));
            }
            let mut main = div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.tab_bar(window, cx));
            main = main.children(self.banner(cx));
            if self.state.tabs.tabs.is_empty() {
                main = main.child(div().flex_1().track_focus(&self.editor_focus));
            } else {
                let mut body = div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .key_context(TEXT)
                    .track_focus(&self.editor_focus)
                    .child(EditorElement { view: cx.entity() });
                body = body.children(self.counter());
                body = body.children(self.find_view(cx));
                main = main.child(body);
            }
            root = root.child(main);
        }
        root.children(self.toast_view(cx))
            .children(self.picker_view(window, cx))
            .children(self.menu_view(window, cx))
    }
}

// --- text input ---------------------------------------------------------------------------

impl HatsuneWindow {
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_edit(window);
        cx.notify();
    }
}

impl EntityInputHandler for HatsuneWindow {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let source = self.state.tabs.active_tab()?.editor.source();
        let range = range_from_utf16(source, &range);
        *actual = Some(range_to_utf16(source, &range));
        Some(source[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let ed = &self.state.tabs.active_tab()?.editor;
        if ed.is_locked() && !ignore_disabled {
            return None;
        }
        Some(UTF16Selection {
            range: range_to_utf16(ed.source(), &ed.selection()),
            reversed: ed.cursor.head < ed.cursor.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let ed = &self.state.tabs.active_tab()?.editor;
        ed.ime
            .as_ref()
            .map(|ime| range_to_utf16(ed.source(), &ime.range()))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = self.editor() {
            e.ed.finish_ime();
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.editor() else {
            return;
        };
        if e.ed.is_locked() {
            return;
        }
        e.pane.clear_goal();
        if e.ed.ime.is_some() {
            e.ed.commit_ime(text);
        } else {
            if let Some(range) = range {
                let r = range_from_utf16(e.ed.source(), &range);
                e.ed.set_cursor(r.start, r.end);
            }
            e.ed.insert_text(text);
        }
        self.typed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.editor() else {
            return;
        };
        e.pane.clear_goal();
        let range = range.map(|r| range_from_utf16(e.ed.source(), &r));
        let selected = selected.map(|s| range_from_utf16(text, &s));
        e.ed.set_ime_preedit(text, range, selected);
        self.typed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let mut e = self.editor()?;
        e.sync();
        let at = from_utf16(e.ed.source(), range.start);
        let caret = e.locate(at, false, window)?;
        let (dx, dy) = e.pane.to_doc(bounds.origin);
        Some(Bounds::new(
            point(
                bounds.left() + px(caret.x - dx),
                bounds.top() + px(caret.y - dy),
            ),
            size(px(1.0), px(caret.h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let mut e = self.editor()?;
        let (x, y) = e.pane.to_doc(p);
        let (at, _) = e.hit(x, y, window);
        Some(to_utf16(e.ed.source(), at))
    }
}

// --- helpers ------------------------------------------------------------------------------

fn drop_bool(_: bool) {}

fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// File name without the `.md` extension.
pub fn display_name(rel: &RelPath) -> String {
    let name = rel.file_name().unwrap_or_default();
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

fn copy(ed: &EditorState, cx: &mut App) {
    let sel = ed.selection();
    let text = if sel.is_empty() {
        // Copying without a selection takes the whole line.
        format!("{}\n", &ed.source()[ed.line_range(ed.line_of(sel.start))])
    } else {
        ed.selected_text().to_string()
    };
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

fn looks_like_url(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace)
}

fn clipboard_url(cx: &App) -> Option<String> {
    let text = cx.read_from_clipboard()?.text()?;
    looks_like_url(&text).then(|| text.trim().to_string())
}

fn extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        _ => "png",
    }
}

fn percent_decode(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(b) = hex {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn error_text(e: &hatsune_core::CoreError) -> String {
    use hatsune_core::CoreError as E;
    match e {
        E::AlreadyExists(_) => "同名文件已存在".to_string(),
        E::NotFound(p) => format!("找不到 {}", p.display()),
        E::InvalidPath(_) => "名称无效".to_string(),
        E::ReadOnly(_) => "文件为只读".to_string(),
        other => other.to_string(),
    }
}

/// Entity helper so views can subscribe to inputs they create.
pub fn new_input(
    placeholder: &'static str,
    palette: Palette,
    cx: &mut Context<HatsuneWindow>,
) -> Entity<TextInput> {
    cx.new(|cx| TextInput::new(placeholder, palette, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_links() {
        assert_eq!(percent_decode("a%20b%E4%B8%AD%"), "a b中%");
        assert!(looks_like_url(" https://a.b/c\n"));
        assert!(!looks_like_url("see https://a.b"));
    }
}
