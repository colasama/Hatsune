use hatsune_core::{ConvertMode, DocumentOrigin};
use hatsune_ui::AppState;
use std::fs;
use tempfile::tempdir;

#[test]
fn e2e_external_open_save_and_convert_flow() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    let ext_dir = tempdir().unwrap();

    let ext_path = ext_dir.path().join("external_note.md");
    fs::write(&ext_path, "# External\nInitial line.\n").unwrap();

    let mut app = AppState::with_config_path(cfg_dir.path().join("config.toml"));
    app.open_workspace(ws_dir.path()).unwrap();
    app.open_file(&ext_path).unwrap();

    // Edit external file and flush back to its original path
    let theme = app.theme.clone();
    let cw = app.content_width;
    {
        let ed = &mut app.tabs.active_tab_mut().unwrap().editor;
        let len = ed.rope.len_bytes();
        ed.replace_range(len..len, "Added line.\n", &theme, cw);
        ed.flush_save().unwrap();
    }
    assert!(
        fs::read_to_string(&ext_path)
            .unwrap()
            .contains("Added line.")
    );

    // Convert external -> internal (Move)
    let new_rel = app.convert_active_external(ConvertMode::Move).unwrap();
    assert!(!ext_path.exists());
    assert!(new_rel.to_abs(ws_dir.path()).is_file());
    assert_eq!(
        app.tabs.active_tab().unwrap().origin,
        DocumentOrigin::Internal(new_rel)
    );
}
