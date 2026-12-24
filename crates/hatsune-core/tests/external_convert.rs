use hatsune_core::{
    ConvertMode, ConvertOptions, CursorPosition, DocumentOrigin, EditorMode, RelPath,
    ScrollPosition, Session, TabSession, Workspace, convert_external_to_internal,
};
use std::fs;
use tempfile::tempdir;

#[test]
fn convert_external_move_and_copy_with_link_rewrite() {
    let ws_dir = tempdir().unwrap();
    let ext_dir = tempdir().unwrap();

    let mut ws = Workspace::create(ws_dir.path()).unwrap();
    let notes = ws.create_dir(None, "notes").unwrap();

    let ext_img = ext_dir.path().join("diagram.png");
    fs::write(&ext_img, b"PNG").unwrap();
    let ext_doc = ext_dir.path().join("idea.md");
    fs::write(&ext_doc, "# Idea\n\n![pic](diagram.png)\n").unwrap();

    let mut session = Session::default();
    session.tabs.push(TabSession {
        origin: DocumentOrigin::External(ext_doc.clone()),
        mode: EditorMode::Wysiwyg,
        cursor: CursorPosition::default(),
        scroll: ScrollPosition::default(),
        preview_open: false,
    });
    session.record_external(ext_doc.clone());

    // Copy mode preserves original
    let copy_res = convert_external_to_internal(
        &mut ws,
        &ext_doc,
        &ConvertOptions {
            target_dir: notes.clone(),
            mode: ConvertMode::Copy,
            rewrite_relative_links: true,
        },
        None,
    )
    .unwrap();
    assert!(ext_doc.is_file());
    assert_eq!(copy_res.new_rel_path.as_str(), "notes/idea.md");
    assert_eq!(copy_res.rewritten_links, 1);

    // Move mode deduplicates filename, removes original, and updates session tab origin
    let move_res = convert_external_to_internal(
        &mut ws,
        &ext_doc,
        &ConvertOptions {
            target_dir: notes,
            mode: ConvertMode::Move,
            rewrite_relative_links: true,
        },
        Some(&mut session),
    )
    .unwrap();
    assert!(!ext_doc.exists());
    assert_eq!(move_res.new_rel_path.as_str(), "notes/idea 1.md");
    assert_eq!(
        session.tabs[0].origin,
        DocumentOrigin::Internal(RelPath::new("notes/idea 1.md").unwrap())
    );
    assert!(session.recent_external.is_empty());
}
