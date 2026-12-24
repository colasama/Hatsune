//! Platform integration helpers (logging setup, file associations, startup paths).

use hatsune_core::AppDirs;
use std::fs;
use tracing_subscriber::EnvFilter;

/// Initialize structured logging via `tracing-subscriber`.
pub fn init_logging() {
    let dirs = AppDirs::resolve();
    let _ = fs::create_dir_all(&dirs.log_dir);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}
