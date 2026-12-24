//! UI theme resolution from `ThemePreference` and `hatsune_render::Theme`.

use hatsune_core::ThemePreference;
use hatsune_render::Theme;

/// Resolve a [`ThemePreference`] into a concrete [`Theme`].
pub fn resolve_theme(pref: ThemePreference, system_is_dark: bool) -> Theme {
    match pref {
        ThemePreference::Light => Theme::light(),
        ThemePreference::Dark => Theme::dark(),
        ThemePreference::System => {
            if system_is_dark {
                Theme::dark()
            } else {
                Theme::light()
            }
        }
    }
}
