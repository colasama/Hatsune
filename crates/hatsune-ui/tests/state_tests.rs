use hatsune_core::{ConvertMode, DocumentOrigin, EditorMode, TagFilter, TagFilterMode, TagManager};
use hatsune_ui::{AppAction, AppState, SaveVisualState};
use std::fs;
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[test]
fn welcome_to_workspace_edit_autosave_undo_and_session_restore() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    let cfg_path = cfg_dir.path().join("config.toml");

    // 1. Fresh launch -> Welcome state
    let mut app = AppState::with_config_path(cfg_path.clone());
    assert!(app.is_welcome());

    // 2. Open workspace -> creates .hatsune/
    app.open_workspace(ws_dir.path()).unwrap();
    assert!(!app.is_welcome());
    assert!(ws_dir.path().join(".hatsune/workspace.json").is_file());

    // 3. New file -> edit -> input rule (list continuation) -> IME commit -> Undo/Redo
    let rel = app.new_file_in_workspace(None).unwrap();
    assert_eq!(rel.as_str(), "Untitled.md");

    {
        let ed = &mut app.tabs.active_tab_mut().unwrap().editor;
        ed.insert_text("# 标题\n\n- [ ] 任务一");
        ed.insert_text("\n");
        assert!(ed.text().ends_with("- [ ] "));

        ed.set_ime_preedit("zhongwen", None, None);
        assert!(ed.ime.is_some());
        ed.commit_ime("中文任务");
        assert!(ed.ime.is_none());
        assert!(ed.text().contains("中文任务"));

        // Toggle task checkbox
        assert!(ed.toggle_task_item(1, 0));
        assert!(ed.text().contains("- [x] 任务一"));

        // Autosave after debounce
        let later = Instant::now() + Duration::from_millis(300);
        assert!(ed.tick_autosave(later).unwrap().is_some());
        assert_eq!(ed.save_state, SaveVisualState::Saved);

        // Undo still works after save
        assert!(ed.undo());
        assert!(ed.redo());
    }

    // 4. Switch mode, jump to heading slug, fuzzy search via nucleo
    app.dispatch(AppAction::ToggleSourceMode);
    assert_eq!(
        app.tabs.active_tab().unwrap().editor.mode,
        EditorMode::Source
    );
    assert_eq!(
        app.tabs
            .active_tab_mut()
            .unwrap()
            .editor
            .jump_to_slug("#标题"),
        Some(0)
    );
    let matches = app.fuzzy_search_files("Untit");
    assert_eq!(matches.len(), 1);
    let cmds = app.fuzzy_search_commands("source");
    assert!(!cmds.is_empty());

    // 5. Save session, drop app, and restore
    app.save_session_and_flush();
    drop(app);

    let mut app2 = AppState::with_config_path(cfg_path);
    app2.open_workspace(ws_dir.path()).unwrap();
    assert_eq!(app2.tabs.tabs.len(), 1);
    assert_eq!(
        app2.tabs.active_tab().unwrap().editor.mode,
        EditorMode::Source
    );
    assert!(
        app2.tabs
            .active_tab()
            .unwrap()
            .editor
            .text()
            .contains("中文任务")
    );
}

#[test]
fn external_file_open_edit_and_convert_to_internal() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    let ext_dir = tempdir().unwrap();

    let ext_file = ext_dir.path().join("scratch.md");
    fs::write(&ext_file, "# Scratch\n").unwrap();

    let mut app = AppState::with_config_path(cfg_dir.path().join("config.toml"));
    app.open_workspace(ws_dir.path()).unwrap();
    app.open_file(&ext_file).unwrap();

    assert!(app.tabs.active_tab().unwrap().origin.is_external());

    // Tag filter virtual view does not affect disk
    {
        let ws = app.workspace_state.as_mut().unwrap();
        let t = TagManager::create_tag(ws.workspace.meta_mut(), "Work", None);
        ws.set_tag_filter(TagFilter {
            tags: vec![t.id],
            mode: TagFilterMode::All,
            include_untagged: false,
        });
    }

    // Convert external -> internal (Move)
    let new_rel = app.convert_active_external(ConvertMode::Move).unwrap();
    assert_eq!(new_rel.as_str(), "scratch.md");
    assert!(!ext_file.exists());
    assert_eq!(
        app.tabs.active_tab().unwrap().origin,
        DocumentOrigin::Internal(new_rel)
    );
}

#[test]
fn table_row_and_column_editing() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    let mut app = AppState::with_config_path(cfg_dir.path().join("config.toml"));
    app.open_workspace(ws_dir.path()).unwrap();
    app.new_file_in_workspace(None).unwrap();

    let ed = &mut app.tabs.active_tab_mut().unwrap().editor;
    ed.insert_text("| A | B |\n| --- | --- |\n| 1 | 2 |");
    assert!(ed.table_add_row(0));
    assert_eq!(ed.text().lines().count(), 4);
    assert!(ed.table_add_column(0));
    assert!(ed.text().lines().next().unwrap().matches('|').count() >= 4);
}

#[test]
fn open_tabs_survive_a_crash() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    fs::write(ws_dir.path().join("a.md"), "a").unwrap();

    let mut app = AppState::with_config_path(cfg_dir.path().join("config.toml"));
    app.open_workspace(ws_dir.path()).unwrap();
    app.open_file(ws_dir.path().join("a.md")).unwrap();
    assert!(app.save_session_if_changed());
    assert!(!app.save_session_if_changed(), "nothing new to write");

    // No orderly shutdown: only what is on disk counts.
    let json = fs::read_to_string(ws_dir.path().join(".hatsune/session.json")).unwrap();
    assert!(json.contains("a.md"));
}

#[test]
fn tags_can_be_created_toggled_and_deleted() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();
    fs::write(ws_dir.path().join("a.md"), "a").unwrap();
    let mut app = AppState::with_config_path(cfg_dir.path().join("config.toml"));
    app.open_workspace(ws_dir.path()).unwrap();
    let rel = hatsune_core::RelPath::new("a.md").unwrap();
    let tags = |app: &AppState| {
        let meta = app.workspace_state.as_ref().unwrap().workspace.meta();
        (
            meta.tags.clone(),
            TagManager::file_tags(meta, "a.md").to_vec(),
        )
    };

    app.add_tag(&rel, "工作");
    app.add_tag(&rel, "工作");
    let (all, mine) = tags(&app);
    assert_eq!((all.len(), mine.len()), (1, 1));

    let id = all[0].id.clone();
    app.toggle_tag(&rel, &id);
    assert!(tags(&app).1.is_empty());
    app.toggle_tag(&rel, &id);

    let ws = app.workspace_state.as_mut().unwrap();
    ws.set_tag_filter(TagFilter {
        tags: vec![id.clone()],
        ..TagFilter::default()
    });
    app.delete_tag(&id);
    assert_eq!(tags(&app), (vec![], vec![]));
    let ws = app.workspace_state.as_ref().unwrap();
    assert!(
        ws.tag_filter.is_empty(),
        "a deleted tag must not hide files"
    );
}
