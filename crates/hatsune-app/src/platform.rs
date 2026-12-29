//! Platform integration helpers (logging setup, file associations, startup paths).

use hatsune_core::AppDirs;
use std::fs;
#[cfg(feature = "gpui-backend")]
use std::path::PathBuf;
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

/// The local path a `file://` URL points to; `None` for any other URL.
#[cfg(feature = "gpui-backend")]
pub fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    Some(PathBuf::from(urlencoding::decode(path).ok()?.into_owned()))
}

#[cfg(all(test, feature = "gpui-backend"))]
mod tests {
    use super::path_from_url;
    use std::path::Path;

    #[test]
    fn file_urls_become_paths() {
        let path = |u| path_from_url(u);
        assert_eq!(
            path("file:///tmp/a%20b/%E7%AC%94%E8%AE%B0%231.md").as_deref(),
            Some(Path::new("/tmp/a b/笔记#1.md"))
        );
        assert_eq!(
            path("file://localhost/tmp/a.md").as_deref(),
            Some(Path::new("/tmp/a.md"))
        );
        assert_eq!(path("https://example.com/a.md"), None);
        assert_eq!(path("file://server/share/a.md"), None);
    }
}
