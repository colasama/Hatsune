use hatsune_core::{
    CoreError, DocumentOrigin, RelPath, TreeNodeKind, WORKSPACE_META_VERSION, Workspace,
    WorkspaceLock, WorkspaceMeta,
};
use std::fs;
use tempfile::tempdir;

#[test]
fn create_open_file_ops_and_unknown_field_preservation() {
    let dir = tempdir().unwrap();
    let mut ws = Workspace::create(dir.path()).unwrap();
    assert_eq!(ws.meta().version, WORKSPACE_META_VERSION);
    assert!(!ws.is_read_only());
    assert!(dir.path().join(".hatsune/workspace.json").is_file());

    // Create files with deduplication
    let f1 = ws.create_file(None, None).unwrap();
    let f2 = ws.create_file(None, None).unwrap();
    assert_eq!(f1.as_str(), "Untitled.md");
    assert_eq!(f2.as_str(), "Untitled 1.md");

    // Create subfolder and file inside it
    let notes = ws.create_dir(None, "notes").unwrap();
    let meeting = ws.create_file(Some(&notes), Some("meeting.md")).unwrap();
    assert_eq!(meeting.as_str(), "notes/meeting.md");

    // Write content to f1 linking to meeting.md
    fs::write(
        f1.to_abs(ws.root()),
        "See [meeting](notes/meeting.md) for details.",
    )
    .unwrap();

    // Rename with link updates
    let renamed = RelPath::new("notes/weekly.md").unwrap();
    let updated_docs = ws.rename_entry(&meeting, &renamed, true).unwrap();
    assert_eq!(updated_docs, vec![f1.clone()]);
    let f1_text = fs::read_to_string(f1.to_abs(ws.root())).unwrap();
    assert!(f1_text.contains("](notes/weekly.md)"));

    // Tree scan ignores .hatsune and dotfiles, dirs before files, natural sort
    fs::write(ws.root().join(".hidden.md"), "hidden").unwrap();
    fs::write(ws.root().join("note2.md"), "").unwrap();
    fs::write(ws.root().join("note10.md"), "").unwrap();
    let tree = ws.scan_tree().unwrap();
    assert_eq!(tree.children[0].kind, TreeNodeKind::Dir);
    assert_eq!(tree.children[0].name, "notes");
    let file_names: Vec<&str> = tree
        .children
        .iter()
        .filter(|n| n.kind == TreeNodeKind::File)
        .map(|n| n.name.as_str())
        .collect();
    let pos2 = file_names.iter().position(|&n| n == "note2.md").unwrap();
    let pos10 = file_names.iter().position(|&n| n == "note10.md").unwrap();
    assert!(pos2 < pos10);
    assert!(!file_names.contains(&".hidden.md"));

    // Classify internal vs external
    let ext_dir = tempdir().unwrap();
    let ext_file = ext_dir.path().join("outside.md");
    fs::write(&ext_file, "# outside").unwrap();
    assert!(matches!(
        ws.classify_path(&f1.to_abs(ws.root())),
        DocumentOrigin::Internal(_)
    ));
    assert!(matches!(
        ws.classify_path(&ext_file),
        DocumentOrigin::External(_)
    ));

    // Orphan metadata pruning
    fs::remove_file(f2.to_abs(ws.root())).unwrap();
    let pruned = ws.prune_orphan_metadata();
    assert_eq!(pruned, 1);

    // Inject unknown future field into workspace.json and verify preservation across load+save
    drop(ws);
    let meta_path = dir.path().join(".hatsune/workspace.json");
    let mut raw_val: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&meta_path).unwrap()).unwrap();
    raw_val["future_feature_flag"] = serde_json::json!({"enabled": true});
    fs::write(&meta_path, serde_json::to_vec_pretty(&raw_val).unwrap()).unwrap();

    let ws2 = Workspace::open(dir.path()).unwrap();
    ws2.save_meta().unwrap();
    let reloaded: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&meta_path).unwrap()).unwrap();
    assert_eq!(
        reloaded["future_feature_flag"],
        serde_json::json!({"enabled": true})
    );
}

#[test]
fn newer_schema_version_opens_read_only() {
    let dir = tempdir().unwrap();
    let ws = Workspace::create(dir.path()).unwrap();
    drop(ws);

    let meta_path = dir.path().join(".hatsune/workspace.json");
    let mut meta = WorkspaceMeta::load_strict(&meta_path).unwrap();
    meta.version = WORKSPACE_META_VERSION + 5;
    meta.save(&meta_path).unwrap();

    let ws_ro = Workspace::open(dir.path()).unwrap();
    assert!(ws_ro.is_read_only());
    assert!(matches!(ws_ro.save_meta(), Err(CoreError::ReadOnly(_))));
}

#[test]
fn stale_lock_is_taken_over() {
    let dir = tempdir().unwrap();
    let hatsune_dir = dir.path().join(".hatsune");
    fs::create_dir_all(&hatsune_dir).unwrap();
    // PID 99999999 does not exist
    fs::write(
        hatsune_dir.join("lock"),
        r#"{"pid": 99999999, "started_at": "2020-01-01T00:00:00Z"}"#,
    )
    .unwrap();

    let lock = WorkspaceLock::acquire(&hatsune_dir).unwrap();
    let info = WorkspaceLock::inspect(&hatsune_dir).unwrap();
    assert_eq!(info.pid, std::process::id());
    lock.release();
    assert!(!hatsune_dir.join("lock").exists());
}
