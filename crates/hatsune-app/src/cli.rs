//! Command-line arguments for `hatsune` binary.

use clap::{Parser, ValueEnum};
use hatsune_core::{EditorMode, ThemePreference};
use std::path::PathBuf;

/// CLI theme override.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliTheme {
    /// Light theme.
    Light,
    /// Dark theme.
    Dark,
    /// Follow OS theme.
    System,
}

impl From<CliTheme> for ThemePreference {
    fn from(value: CliTheme) -> Self {
        match value {
            CliTheme::Light => ThemePreference::Light,
            CliTheme::Dark => ThemePreference::Dark,
            CliTheme::System => ThemePreference::System,
        }
    }
}

/// CLI editor mode override.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliMode {
    /// Block-level WYSIWYG.
    Wysiwyg,
    /// Raw Markdown source.
    Source,
    /// Read-only reading view.
    Reading,
}

impl From<CliMode> for EditorMode {
    fn from(value: CliMode) -> Self {
        match value {
            CliMode::Wysiwyg => EditorMode::Wysiwyg,
            CliMode::Source => EditorMode::Source,
            CliMode::Reading => EditorMode::Reading,
        }
    }
}

/// Hatsune — local-first, high-performance Markdown editor.
#[derive(Debug, Parser)]
#[command(name = "hatsune", version, about)]
pub struct CliArgs {
    /// Workspace directory to open.
    #[arg(long)]
    pub workspace: Option<PathBuf>,

    /// Markdown file to open (internal or external).
    #[arg(long)]
    pub file: Option<PathBuf>,

    /// Theme override (`light`, `dark`, `system`).
    #[arg(long, value_enum)]
    pub theme: Option<CliTheme>,

    /// Window size in `<width>x<height>` logical pixels (e.g. `1280x800`).
    #[arg(long)]
    pub size: Option<String>,

    /// Editor mode (`wysiwyg`, `source`, `reading`).
    #[arg(long, value_enum)]
    pub mode: Option<CliMode>,

    /// Initial top visible block index.
    #[arg(long, default_value_t = 0)]
    pub scroll: usize,

    /// Wait until all background math/diagram renders complete before capturing.
    #[arg(long)]
    pub wait_render: bool,

    /// Render a screenshot to the given PNG path and print `READY <path>`.
    #[arg(long)]
    pub screenshot: Option<PathBuf>,

    /// Exit immediately after writing the screenshot.
    #[arg(long)]
    pub exit_after_shot: bool,
}

impl CliArgs {
    /// Parse `--size WxH` into `(width, height)`.
    pub fn parsed_size(&self) -> (u32, u32) {
        if let Some((w, h)) = self.size.as_deref().unwrap_or("1280x800").split_once('x')
            && let (Ok(wi), Ok(hi)) = (w.parse::<u32>(), h.parse::<u32>())
        {
            return (wi.max(320), hi.max(240));
        }
        (1280, 800)
    }
}
