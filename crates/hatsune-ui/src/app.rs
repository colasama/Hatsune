//! Root `AppState` orchestrating workspace, tabs, autosave, session restore, fuzzy search, and rendering.

use crate::actions::{AppAction, BUILTIN_COMMANDS, CommandDescriptor};
use crate::state::{BannerNotice, EditorState, OpenTab, TabManager, WorkspaceState};
use crate::theme::resolve_theme;
use hatsune_core::{
    AppDirs, ConvertMode, ConvertOptions, DocumentOrigin, EditorMode, GlobalConfig, RelPath,
    ThemePreference, WatchEvent, Workspace, convert_external_to_internal,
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
    /// Content column max width in logical pixels.
    pub content_width: f32,
    /// Font scaling factor.
    pub font_scale: f32,
    /// Typewriter scrolling mode toggle.
    pub typewriter_mode: bool,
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
            content_width,
            font_scale,
            typewriter_mode,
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
        self.theme = resolve_theme(self.theme_pref, false);
        self.content_width = ws.session().editor.content_width as f32;
        self.font_scale = ws.session().editor.font_scale;

        let render_cache_dir = ws.render_cache_dir();
        self.render_service = Arc::new(RenderService::with_disk_cache(render_cache_dir));

        let ws_root = ws.root().to_path_buf();
        let mut ws_state = WorkspaceState::new(ws)?;
        for missing_ext in report.missing_external {
            ws_state.notices.push(BannerNotice::Info(format!(
                "External file unavailable: {}",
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
        let editor = EditorState::open(
            origin.clone(),
            abs_path.clone(),
            recovery_dir,
            debounce_ms,
            &self.theme,
            self.content_width,
        )?;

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
                let idx = self.tabs.active;
                self.tabs.close(idx);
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
                self.theme = resolve_theme(self.theme_pref, false);
            }
            AppAction::ToggleTypewriterMode => {
                self.typewriter_mode = !self.typewriter_mode;
            }
            AppAction::Undo => {
                let theme = self.theme.clone();
                let cw = self.content_width;
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.undo(&theme, cw);
                }
            }
            AppAction::Redo => {
                let theme = self.theme.clone();
                let cw = self.content_width;
                if let Some(tab) = self.tabs.active_tab_mut() {
                    tab.editor.redo(&theme, cw);
                }
            }
            AppAction::TableAddRow => {
                let theme = self.theme.clone();
                let cw = self.content_width;
                if let Some(tab) = self.tabs.active_tab_mut()
                    && let Some(blk) = tab.editor.active_block
                {
                    tab.editor.table_add_row(blk, &theme, cw);
                }
            }
            AppAction::TableAddColumn => {
                let theme = self.theme.clone();
                let cw = self.content_width;
                if let Some(tab) = self.tabs.active_tab_mut()
                    && let Some(blk) = tab.editor.active_block
                {
                    tab.editor.table_add_column(blk, &theme, cw);
                }
            }
            AppAction::OpenWorkspace | AppAction::OpenExternalFile | AppAction::NewFolder => {
                // Handled by platform file dialogs in the UI shell.
            }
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
                let hay = Utf32Str::new(cmd.title, &mut buf);
                pattern.score(hay, &mut matcher).map(|score| (score, cmd))
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        scored.into_iter().map(|(_, c)| c).collect()
    }

    /// Process pending filesystem watcher events and run autosave ticks.
    pub fn tick(&mut self, now: Instant) {
        let theme = self.theme.clone();
        let cw = self.content_width;

        for tab in &mut self.tabs.tabs {
            let _ = tab.editor.tick_autosave(now);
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
            let mut tree_dirty = false;
            for ev in events {
                match ev {
                    WatchEvent::Created(_) | WatchEvent::Removed(_) | WatchEvent::DirChanged(_) => {
                        tree_dirty = true;
                    }
                    WatchEvent::FileModified(path) => {
                        for tab in &mut self.tabs.tabs {
                            if tab.editor.save.path == path {
                                if !tab.editor.save.is_dirty() {
                                    let _ = tab.editor.reload_from_disk(&theme, cw);
                                } else {
                                    tab.editor.save_state = crate::state::SaveVisualState::Conflict;
                                    tab.editor.status_message =
                                        Some("File modified externally while unsaved".to_string());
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
    }

    /// Flush all open documents and persist `.hatsune/session.json`.
    pub fn save_session_and_flush(&mut self) {
        self.tabs.flush_all();
        if let Some(ref mut ws_state) = self.workspace_state {
            ws_state.sync_to_session();
            let sess = ws_state.workspace.session_mut();
            sess.tabs = self.tabs.to_sessions();
            sess.active_tab = self.tabs.active;
            sess.theme = self.theme_pref;
            sess.editor.content_width = self.content_width as u32;
            sess.editor.font_scale = self.font_scale;
            let _ = ws_state.workspace.save_session();
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
