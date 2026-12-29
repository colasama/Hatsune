//! Root `AppState` orchestrating workspace, tabs, autosave, session restore, fuzzy search, and rendering.

use crate::actions::{AppAction, BUILTIN_COMMANDS, CommandDescriptor};
use crate::state::{BannerNotice, EditorState, OpenTab, TabManager, WorkspaceState};
use crate::theme::resolve_theme;
use hatsune_core::{
    AppDirs, ConvertMode, ConvertOptions, DocumentOrigin, EditorMode, GlobalConfig, RelPath,
    TagManager, ThemePreference, TrashedEntry, WatchEvent, Workspace, WorkspaceMeta,
    convert_external_to_internal,
};
use hatsune_render::{RenderService, Theme};
use nucleo::pattern::{CaseMatching, Normalization, Pattern};
use nucleo::{Config as NucleoConfig, Matcher, Utf32Str};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Overlay panel currently open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveOverlay {
    /// No overlay open.
    None,
    /// Command palette (`Ctrl+Shift+P`).
    CommandPalette,
    /// Quick file open (`Ctrl+P`).
    QuickOpen,
    /// Full-text search across the workspace.
    Search,
    /// Tags of one document.
    Tags,
}

/// One line matched by a workspace search.
#[derive(Debug, Clone)]
pub struct SearchHit {
    /// File containing the match.
    pub rel: RelPath,
    /// Text of the matching line.
    pub line: String,
    /// Match range inside `line`.
    pub in_line: std::ops::Range<usize>,
    /// Match range inside the file.
    pub range: std::ops::Range<usize>,
}

/// Top-level application state (usable both inside GPUI `Entity<AppState>` and in headless tests).
pub struct AppState {
    /// Global application configuration.
    pub config: GlobalConfig,
    /// Path to `config.toml`.
    pub config_path: PathBuf,
    /// Opened workspace (if `None`, UI shows the Welcome screen).
    pub workspace_state: Option<WorkspaceState>,
    /// Open document tabs.
    pub tabs: TabManager,
    /// Active theme tokens.
    pub theme: Theme,
    /// Theme preference.
    pub theme_pref: ThemePreference,
    /// Whether the operating system currently uses a dark appearance.
    pub system_dark: bool,
    /// Content column max width in logical pixels.
    pub content_width: f32,
    /// Font scaling factor.
    pub font_scale: f32,
    /// Typewriter scrolling mode toggle.
    pub typewriter_mode: bool,
    /// Dim everything except the current paragraph.
    pub focus_mode: bool,
    /// Recently closed documents, most recent last.
    closed: Vec<DocumentOrigin>,
    /// Shared math/diagram render service & cache.
    pub render_service: Arc<RenderService>,
    /// Currently open modal/palette overlay.
    pub overlay: ActiveOverlay,
    /// Search query in command palette or quick open.
    pub overlay_query: String,
    /// Whether the app is running in deterministic test/screenshot mode.
    pub test_mode: bool,
}

impl AppState {
    /// Initialize `AppState` from standard platform directories.
    pub fn new() -> Self {
        let dirs = AppDirs::resolve();
        Self::with_config_path(dirs.config_file())
    }

    /// Initialize `AppState` with a custom `config.toml` path (ideal for tests).
    pub fn with_config_path(config_path: PathBuf) -> Self {
        let config = GlobalConfig::load_or_default(&config_path);
        let theme_pref = config.theme;
        let theme = resolve_theme(theme_pref, false);
        let content_width = config.editor.content_width as f32;
        let font_scale = config.font_scale;
        let typewriter_mode = config.editor.typewriter_mode;

        Self {
            config,
            config_path,
            workspace_state: None,
            tabs: TabManager::default(),
            theme,
            theme_pref,
            system_dark: false,
            content_width,
            font_scale,
            typewriter_mode,
            focus_mode: false,
            closed: Vec::new(),
            render_service: Arc::new(RenderService::memory_only()),
            overlay: ActiveOverlay::None,
            overlay_query: String::new(),
            test_mode: false,
        }
    }

    /// Returns `true` when no workspace is open and the Welcome screen should be displayed.
    pub fn is_welcome(&self) -> bool {
        self.workspace_state.is_none() && self.tabs.tabs.is_empty()
    }

    /// Open (or initialize) a workspace folder and restore its saved session.
    pub fn open_workspace(&mut self, root: impl AsRef<Path>) -> hatsune_core::Result<()> {
        self.save_session_and_flush();

        let mut ws = Workspace::open_or_create(root)?;
        let report = ws.reconcile_session();
        let saved_tabs = ws.session().tabs.clone();
        let saved_active = ws.session().active_tab;
        self.theme_pref = ws.session().theme;
        self.theme = resolve_theme(self.theme_pref, self.system_dark);
        self.content_width = ws.session().editor.content_width as f32;
        self.font_scale = ws.session().editor.font_scale;

        let render_cache_dir = ws.render_cache_dir();
        self.render_service = Arc::new(RenderService::with_disk_cache(render_cache_dir));

        let ws_root = ws.root().to_path_buf();
        let mut ws_state = WorkspaceState::new(ws)?;
        for missing_ext in report.missing_external {
            ws_state.notices.push(BannerNotice::Info(format!(
                "找不到 {}",
                missing_ext.display()
            )));
        }

        self.workspace_state = Some(ws_state);
        self.tabs = TabManager::default();

        // Restore open tabs from session.json
        for tab_sess in saved_tabs {
            if let Ok(idx) = self.open_origin(tab_sess.origin)
                && let Some(tab) = self.tabs.tabs.get_mut(idx)
            {
                tab.editor.mode = tab_sess.mode;
                tab.editor.cursor = tab_sess.cursor;
                tab.editor.scroll = tab_sess.scroll;
                tab.editor.preview_open = tab_sess.preview_open;
                tab.editor.sync_active_block();
            }
        }
        if !self.tabs.tabs.is_empty() {
            self.tabs.active = saved_active.min(self.tabs.tabs.len() - 1);
        }

        self.config.record_workspace(ws_root);
        let _ = self.config.save(&self.config_path);
        Ok(())
    }

    /// Open a document by filesystem path (auto-classified as Internal or External).
    pub fn open_file(&mut self, path: impl AsRef<Path>) -> hatsune_core::Result<usize> {
        let origin = if let Some(ref ws_state) = self.workspace_state {
            ws_state.workspace.classify_path(path.as_ref())
        } else {
            DocumentOrigin::External(hatsune_core::paths::canonical_or_clean(path.as_ref()))
        };
        self.open_origin(origin)
    }

    /// Open a document by explicit [`DocumentOrigin`].
    pub fn open_origin(&mut self, origin: DocumentOrigin) -> hatsune_core::Result<usize> {
        if let Some(existing) = self.tabs.find(&origin) {
            self.tabs.active = existing;
            return Ok(existing);
        }

        let (abs_path, recovery_dir) = match (&self.workspace_state, &origin) {
            (Some(ws_state), _) => (
                origin.to_abs(ws_state.workspace.root()),
                ws_state.workspace.recovery_dir(),
            ),
            (None, DocumentOrigin::External(p)) => {
                (p.clone(), AppDirs::resolve().cache_dir.join("recovery"))
            }
            (None, DocumentOrigin::Internal(rel)) => {
                return Err(hatsune_core::CoreError::NotFound(PathBuf::from(
                    rel.as_str(),
                )));
            }
        };

        let debounce_ms = self.config.editor.autosave_debounce_ms;
        let editor =
            EditorState::open(origin.clone(), abs_path.clone(), recovery_dir, debounce_ms)?;

        if let DocumentOrigin::External(ref ext_p) = origin
            && let Some(ref mut ws_state) = self.workspace_state
        {
            ws_state
                .workspace
                .session_mut()
                .record_external(ext_p.clone());
        }

        let idx = self.tabs.insert_or_focus(OpenTab { origin, editor });
        Ok(idx)
    }

    /// Create a new Markdown note inside the active workspace and open it.
    pub fn new_file_in_workspace(
        &mut self,
        dir: Option<&RelPath>,
    ) -> hatsune_core::Result<RelPath> {
        let ws_state = self.workspace_state.as_mut().ok_or_else(|| {
            hatsune_core::CoreError::NotFound(PathBuf::from("no active workspace"))
        })?;
        let rel = ws_state.workspace.create_file(dir, None)?;
        ws_state.refresh_tree()?;
        self.open_origin(DocumentOrigin::Internal(rel.clone()))?;
        Ok(rel)
    }

    /// Close a tab, remembering it for "reopen".
    pub fn close_tab(&mut self, index: usize) {
        if let Some(tab) = self.tabs.close(index) {
            self.closed.retain(|o| *o != tab.origin);
            self.closed.push(tab.origin);
        }
    }

    /// Directory new entries go to: the selected folder, or the folder of the selected file.
    pub fn target_dir(&self) -> Option<RelPath> {
        let ws = self.workspace_state.as_ref()?;
        let rel = RelPath::new(ws.selected_path.as_deref()?).ok()?;
        if rel.to_abs(ws.workspace.root()).is_dir() {
            Some(rel)
        } else {
            rel.parent()
        }
        .filter(|d| !d.is_root())
    }

    /// Create a folder with a free name and return its path.
    pub fn new_folder_in_workspace(
        &mut self,
        dir: Option<&RelPath>,
    ) -> hatsune_core::Result<RelPath> {
        let ws = self.workspace_mut()?;
        let parent = dir.cloned().unwrap_or_else(RelPath::root);
        let abs = parent.to_abs(ws.workspace.root());
        let name = hatsune_core::external::deduplicate_name(&abs, "新建文件夹");
        let rel = ws.workspace.create_dir(dir, &name)?;
        ws.refresh_tree()?;
        Ok(rel)
    }

    fn workspace_mut(&mut self) -> hatsune_core::Result<&mut WorkspaceState> {
        self.workspace_state
            .as_mut()
            .ok_or_else(|| hatsune_core::CoreError::NotFound(PathBuf::from("no active workspace")))
    }

    /// Rename or move an entry, keeping open tabs attached to it.
    pub fn rename_entry(&mut self, from: &RelPath, to: &RelPath) -> hatsune_core::Result<()> {
        if from == to {
            return Ok(());
        }
        self.tabs.flush_all();
        let ws = self.workspace_mut()?;
        ws.workspace.rename_entry(from, to, true)?;
        let root = ws.workspace.root().to_path_buf();
        if ws.selected_path.as_deref() == Some(from.as_str()) {
            ws.selected_path = Some(to.as_str().to_string());
        }
        if ws.expanded_dirs.remove(from.as_str()) {
            ws.expanded_dirs.insert(to.as_str().to_string());
        }
        ws.refresh_tree()?;
        let prefix = format!("{}/", from.as_str());
        for tab in &mut self.tabs.tabs {
            let DocumentOrigin::Internal(rel) = &tab.origin else {
                continue;
            };
            let moved = if rel == from {
                to.clone()
            } else if let Some(rest) = rel.as_str().strip_prefix(&prefix) {
                to.join(rest)?
            } else {
                continue;
            };
            tab.editor.save.path = moved.to_abs(&root);
            tab.origin = DocumentOrigin::Internal(moved);
            tab.editor.save.origin = tab.origin.clone();
        }
        Ok(())
    }

    /// Rename an entry in place. Files without an extension keep their current one.
    pub fn rename_to(&mut self, rel: &RelPath, name: &str) -> hatsune_core::Result<RelPath> {
        let name = name.trim();
        if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
            return Err(hatsune_core::CoreError::InvalidPath(name.to_string()));
        }
        let is_dir = self
            .workspace_state
            .as_ref()
            .is_some_and(|ws| rel.to_abs(ws.workspace.root()).is_dir());
        let old = Path::new(rel.file_name().unwrap_or(""));
        let name = match old.extension() {
            Some(ext) if !is_dir && Path::new(name).extension() != Some(ext) => {
                format!("{name}.{}", ext.to_string_lossy())
            }
            _ => name.to_string(),
        };
        let to = rel.parent().unwrap_or_else(RelPath::root).join(name)?;
        self.rename_entry(rel, &to)?;
        Ok(to)
    }

    /// Move an entry to the workspace trash and close its tabs.
    pub fn trash_entry(&mut self, rel: &RelPath) -> hatsune_core::Result<TrashedEntry> {
        self.tabs.flush_all();
        let entry = self.workspace_mut()?.workspace.trash_entry(rel)?;
        let prefix = format!("{}/", rel.as_str());
        while let Some(i) = self.tabs.tabs.iter().position(|t| {
            matches!(&t.origin, DocumentOrigin::Internal(r)
                if r == rel || r.as_str().starts_with(&prefix))
        }) {
            // Dropped without flushing: saving now would recreate the file.
            self.tabs.discard(i);
        }
        let ws = self.workspace_mut()?;
        ws.selected_path = None;
        ws.refresh_tree()?;
        Ok(entry)
    }

    /// Undo [`Self::trash_entry`].
    pub fn restore_entry(&mut self, entry: TrashedEntry) -> hatsune_core::Result<RelPath> {
        let ws = self.workspace_mut()?;
        let rel = ws.workspace.restore_entry(entry)?;
        ws.refresh_tree()?;
        Ok(rel)
    }

    /// Convert the currently active external tab into an internal workspace document.
    pub fn convert_active_external(&mut self, mode: ConvertMode) -> hatsune_core::Result<RelPath> {
        let active_idx = self.tabs.active;
        let ext_path = match self.tabs.active_tab().map(|t| &t.origin) {
            Some(DocumentOrigin::External(p)) => p.clone(),
            _ => {
                return Err(hatsune_core::CoreError::InvalidPath(
                    "active tab is not an external file".to_string(),
                ));
            }
        };

        if let Some(tab) = self.tabs.active_tab_mut() {
            let _ = tab.editor.flush_save();
        }

        let ws_state = self.workspace_state.as_mut().ok_or_else(|| {
            hatsune_core::CoreError::NotFound(PathBuf::from("no active workspace"))
        })?;
        let mut sess = ws_state.workspace.session().clone();
        let res = convert_external_to_internal(
            &mut ws_state.workspace,
            &ext_path,
            &ConvertOptions {
                target_dir: RelPath::root(),
                mode,
                rewrite_relative_links: true,
            },
            Some(&mut sess),
        )?;
        *ws_state.workspace.session_mut() = sess;
        ws_state.refresh_tree()?;

        // Update open tab in place
        let new_origin = DocumentOrigin::Internal(res.new_rel_path.clone());
        if let Some(tab) = self.tabs.tabs.get_mut(active_idx) {
            tab.origin = new_origin.clone();
            tab.editor.save.origin = new_origin;
            tab.editor.save.path = res.new_abs_path;
        }
        Ok(res.new_rel_path)
    }

    /// Execute an [`AppAction`].
    pub fn dispatch(&mut self, action: AppAction) {
        match action {
            AppAction::NewFile => {
                let _ = self.new_file_in_workspace(None);
            }
            AppAction::SaveNow => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    let _ = tab.editor.flush_save();
                }
            }
            AppAction::CloseTab => {
                self.close_tab(self.tabs.active);
            }
            AppAction::ReopenTab => {
                while let Some(origin) = self.closed.pop() {
                    if self.open_origin(origin).is_ok() {
                        break;
                    }
                }
            }
            AppAction::NextTab => self.tabs.cycle(true),
            AppAction::PrevTab => self.tabs.cycle(false),
            AppAction::ActivateTab(n) => {
                let last = self.tabs.tabs.len().saturating_sub(1);
                self.tabs.active = if n == 8 { last } else { (n as usize).min(last) };
            }
            AppAction::ToggleSourceMode => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.mode = match tab.editor.mode {
                        EditorMode::Source => EditorMode::Wysiwyg,
                        EditorMode::Wysiwyg | EditorMode::Reading => EditorMode::Source,
                    };
                }
            }
            AppAction::ToggleReadingMode => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.mode = match tab.editor.mode {
                        EditorMode::Reading => EditorMode::Wysiwyg,
                        EditorMode::Wysiwyg | EditorMode::Source => EditorMode::Reading,
                    };
                }
            }
            AppAction::ToggleSidebar => {
                if let Some(ref mut ws) = self.workspace_state {
                    ws.sidebar_visible = !ws.sidebar_visible;
                }
            }
            AppAction::OpenCommandPalette => {
                self.overlay = ActiveOverlay::CommandPalette;
                self.overlay_query.clear();
            }
            AppAction::QuickOpen => {
                self.overlay = ActiveOverlay::QuickOpen;
                self.overlay_query.clear();
            }
            AppAction::ConvertExternalToInternal => {
                let _ = self.convert_active_external(ConvertMode::Move);
            }
            AppAction::CopyExternalToInternal => {
                let _ = self.convert_active_external(ConvertMode::Copy);
            }
            AppAction::CycleTheme => {
                self.theme_pref = match self.theme_pref {
                    ThemePreference::Light => ThemePreference::Dark,
                    ThemePreference::Dark => ThemePreference::System,
                    ThemePreference::System => ThemePreference::Light,
                };
                self.theme = resolve_theme(self.theme_pref, self.system_dark);
            }
            AppAction::ToggleFocusMode => self.focus_mode = !self.focus_mode,
            AppAction::ZoomIn => self.font_scale = (self.font_scale + 0.1).min(2.4),
            AppAction::ZoomOut => self.font_scale = (self.font_scale - 0.1).max(0.7),
            AppAction::ZoomReset => self.font_scale = 1.0,
            AppAction::EditTags => self.overlay = ActiveOverlay::Tags,
            AppAction::SearchWorkspace => {
                self.overlay = ActiveOverlay::Search;
                self.overlay_query.clear();
            }
            AppAction::ToggleTypewriterMode => {
                self.typewriter_mode = !self.typewriter_mode;
            }
            AppAction::Undo => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.undo();
                }
            }
            AppAction::Redo => {
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.redo();
                }
            }
            AppAction::TableAddRow => {
                if let Some(tab) = self.tabs.active_tab_mut()
                    && let Some(blk) = tab.editor.active_block
                {
                    tab.editor.table_add_row(blk);
                }
            }
            AppAction::TableAddColumn => {
                if let Some(tab) = self.tabs.active_tab_mut()
                    && let Some(blk) = tab.editor.active_block
                {
                    tab.editor.table_add_column(blk);
                }
            }
            // Everything else needs a window: dialogs, focus, or visual layout.
            _ => {}
        }
    }

    /// Fuzzy-search workspace files for `Ctrl+P` Quick Open using `nucleo`.
    pub fn fuzzy_search_files(&self, query: &str) -> Vec<RelPath> {
        let Some(ref ws_state) = self.workspace_state else {
            return Vec::new();
        };
        let files = ws_state.tree.collect_files();
        if query.trim().is_empty() {
            return files;
        }
        let mut matcher = Matcher::new(NucleoConfig::DEFAULT.match_paths());
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();
        let mut scored: Vec<(u32, RelPath)> = files
            .into_iter()
            .filter_map(|rel| {
                let hay = Utf32Str::new(rel.as_str(), &mut buf);
                pattern.score(hay, &mut matcher).map(|score| (score, rel))
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        scored.into_iter().map(|(_, r)| r).collect()
    }

    /// Fuzzy-search built-in commands for the Command Palette (`Ctrl+Shift+P`).
    pub fn fuzzy_search_commands(&self, query: &str) -> Vec<&'static CommandDescriptor> {
        if query.trim().is_empty() {
            return BUILTIN_COMMANDS.iter().collect();
        }
        let mut matcher = Matcher::new(NucleoConfig::DEFAULT);
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();
        let mut scored: Vec<(u32, &'static CommandDescriptor)> = BUILTIN_COMMANDS
            .iter()
            .filter_map(|cmd| {
                let text = format!("{} {}", cmd.title, cmd.id);
                let hay = Utf32Str::new(&text, &mut buf);
                pattern.score(hay, &mut matcher).map(|score| (score, cmd))
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        scored.into_iter().map(|(_, c)| c).collect()
    }

    /// Process pending filesystem watcher events and run autosave ticks.
    /// Returns `true` when something visible may have changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for tab in &mut self.tabs.tabs {
            changed |= matches!(tab.editor.tick_autosave(now), Ok(Some(_)) | Err(_));
        }

        // Drain filesystem watcher events if workspace is open
        let events: Vec<WatchEvent> = if let Some(ref ws_state) = self.workspace_state {
            if let Some(ref watcher) = ws_state.watcher {
                let mut collected = Vec::new();
                while let Some(batch) = watcher.try_recv() {
                    collected.extend(batch);
                }
                collected
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        if !events.is_empty() {
            changed = true;
            let mut tree_dirty = false;
            for ev in events {
                match ev {
                    WatchEvent::Created(_) | WatchEvent::Removed(_) | WatchEvent::DirChanged(_) => {
                        tree_dirty = true;
                    }
                    WatchEvent::FileModified(path) => {
                        for tab in &mut self.tabs.tabs {
                            if tab.editor.save.path == path {
                                // Our own saves come back as events too, often after the
                                // user has typed on; only foreign content is a conflict.
                                let ours = std::fs::read(&path).is_ok_and(|bytes| {
                                    hatsune_core::paths::content_hash(&bytes)
                                        == tab.editor.save.base_hash
                                });
                                if ours {
                                    continue;
                                }
                                if !tab.editor.save.is_dirty() {
                                    let _ = tab.editor.reload_from_disk();
                                } else {
                                    tab.editor.save_state = crate::state::SaveVisualState::Conflict;
                                    tab.editor.status_message =
                                        Some("磁盘上的文件已被修改".to_string());
                                }
                            }
                        }
                    }
                }
            }
            if tree_dirty && let Some(ref mut ws_state) = self.workspace_state {
                let _ = ws_state.refresh_tree();
            }
        }
        changed
    }

    /// Collect lines containing `query` from `files`, reading from disk (call off the UI thread).
    pub fn search_files(root: &Path, files: &[RelPath], query: &str) -> Vec<SearchHit> {
        let mut hits = Vec::new();
        for rel in files.iter().filter(|r| r.is_markdown()) {
            let Ok(text) = std::fs::read_to_string(rel.to_abs(root)) else {
                continue;
            };
            let mut last_end = 0;
            for range in crate::state::search::find_all(&text, query, false) {
                if range.start < last_end {
                    continue;
                }
                let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
                last_end = text[range.end..]
                    .find('\n')
                    .map_or(text.len(), |i| range.end + i);
                hits.push(SearchHit {
                    rel: rel.clone(),
                    line: text[start..last_end].to_string(),
                    in_line: range.start - start..range.end - start,
                    range,
                });
                if hits.len() >= 200 {
                    return hits;
                }
            }
        }
        hits
    }

    /// Put an existing tag on a document, or take it off.
    pub fn toggle_tag(&mut self, rel: &RelPath, id: &str) {
        self.edit_tags(|meta| {
            if TagManager::file_tags(meta, rel.as_str())
                .iter()
                .any(|t| t == id)
            {
                TagManager::remove_tag_from_file(meta, rel.as_str(), id);
            } else {
                TagManager::add_tag_to_file(meta, rel.as_str(), id);
            }
        });
    }

    /// Put the tag called `name` on a document, creating the tag if needed.
    pub fn add_tag(&mut self, rel: &RelPath, name: &str) {
        self.edit_tags(|meta| {
            let tag = TagManager::create_tag(meta, name, None);
            TagManager::add_tag_to_file(meta, rel.as_str(), &tag.id);
        });
    }

    /// Delete a tag everywhere, including from the active filter.
    pub fn delete_tag(&mut self, id: &str) {
        if let Some(ws) = &mut self.workspace_state {
            ws.tag_filter.tags.retain(|t| t != id);
        }
        self.edit_tags(|meta| {
            TagManager::delete_tag(meta, id);
        });
    }

    fn edit_tags(&mut self, edit: impl FnOnce(&mut WorkspaceMeta)) {
        if let Some(ws) = &mut self.workspace_state {
            edit(ws.workspace.meta_mut());
            let _ = ws.workspace.save_meta();
            let _ = ws.refresh_tree();
        }
    }

    /// Flush all open documents and persist `.hatsune/session.json`.
    pub fn save_session_and_flush(&mut self) {
        self.tabs.flush_all();
        self.save_session_if_changed();
    }

    /// Write `.hatsune/session.json` when it differs from what is on disk, so that a crash or a
    /// forced shutdown does not lose the open tabs. Returns whether it was written.
    pub fn save_session_if_changed(&mut self) -> bool {
        let Some(ws_state) = &mut self.workspace_state else {
            return false;
        };
        ws_state.sync_to_session();
        let sess = ws_state.workspace.session_mut();
        sess.tabs = self.tabs.to_sessions();
        sess.active_tab = self.tabs.active;
        sess.theme = self.theme_pref;
        sess.editor.content_width = self.content_width as u32;
        sess.editor.font_scale = self.font_scale;
        if ws_state.saved_session.as_ref() == Some(ws_state.workspace.session()) {
            return false;
        }
        let saved = ws_state.workspace.save_session().is_ok();
        if saved {
            ws_state.saved_session = Some(ws_state.workspace.session().clone());
        }
        saved
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
