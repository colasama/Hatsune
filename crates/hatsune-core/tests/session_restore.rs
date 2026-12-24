use hatsune_core::{
    CursorPosition, DocumentOrigin, EditorMode, RelPath, ScrollPosition, Session, TabSession,
    TagFilter, TagFilterMode, Workspace,
};
use proptest::prelude::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn session_roundtrip_and_missing_file_reconciliation() {
    let dir = tempdir().unwrap();
    let ext_dir = tempdir().unwrap();
    let mut ws = Workspace::create(dir.path()).unwrap();

    let f1 = ws.create_file(None, Some("a.md")).unwrap();
    let f2 = ws.create_file(None, Some("b.md")).unwrap();
    let ext_ok = ext_dir.path().join("ok.md");
    let ext_gone = ext_dir.path().join("gone.md");
    fs::write(&ext_ok, "# ok").unwrap();
    fs::write(&ext_gone, "# gone").unwrap();

    {
        let sess = ws.session_mut();
        sess.window.width = 1440;
        sess.window.height = 900;
        sess.sidebar.width = 300;
        sess.sidebar.tag_filter = TagFilter {
            tags: vec!["t_work".into()],
            mode: TagFilterMode::Any,
            include_untagged: true,
        };
        sess.tabs = vec![
            TabSession {
                origin: DocumentOrigin::Internal(f1.clone()),
                mode: EditorMode::Wysiwyg,
                cursor: CursorPosition {
                    anchor: 10,
                    head: 20,
                },
                scroll: ScrollPosition {
                    block: 3,
                    offset: 12.5,
                },
                preview_open: false,
            },
            TabSession {
                origin: DocumentOrigin::Internal(f2.clone()),
                mode: EditorMode::Source,
                cursor: CursorPosition::default(),
                scroll: ScrollPosition::default(),
                preview_open: true,
            },
            TabSession {
                origin: DocumentOrigin::External(ext_ok.clone()),
                mode: EditorMode::Wysiwyg,
                cursor: CursorPosition::default(),
                scroll: ScrollPosition::default(),
                preview_open: false,
            },
            TabSession {
                origin: DocumentOrigin::External(ext_gone.clone()),
                mode: EditorMode::Wysiwyg,
                cursor: CursorPosition::default(),
                scroll: ScrollPosition::default(),
                preview_open: false,
            },
        ];
        sess.active_tab = 2;
        sess.record_external(ext_ok.clone());
        sess.record_external(ext_gone.clone());
    }
    ws.save_session().unwrap();
    drop(ws);

    // Delete f2 and ext_gone before reopening
    fs::remove_file(f2.to_abs(dir.path())).unwrap();
    fs::remove_file(&ext_gone).unwrap();

    let mut ws2 = Workspace::open(dir.path()).unwrap();
    let report = ws2.reconcile_session();
    assert_eq!(report.missing_internal, vec!["b.md".to_string()]);
    assert_eq!(report.missing_external, vec![ext_gone]);
    assert_eq!(ws2.session().tabs.len(), 2);
    assert_eq!(ws2.session().active_tab, 1);
    assert_eq!(ws2.session().window.width, 1440);
    assert_eq!(ws2.session().sidebar.width, 300);
    assert_eq!(ws2.session().sidebar.tag_filter.mode, TagFilterMode::Any);
}

#[test]
fn corrupt_session_falls_back_to_default() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("session.json");
    fs::write(&path, "{not valid json!!!").unwrap();
    let sess = Session::load_or_default(&path);
    assert!(sess.tabs.is_empty());
    assert_eq!(sess.window.width, 1280);
}

proptest! {
    #[test]
    fn prop_session_json_roundtrip(
        width in 400u32..4000,
        height in 300u32..3000,
        sidebar_width in 150u32..600,
        cursor_anchor in 0usize..100_000,
        cursor_head in 0usize..100_000,
        scroll_block in 0usize..5000,
    ) {
        let mut sess = Session::default();
        sess.window.width = width;
        sess.window.height = height;
        sess.sidebar.width = sidebar_width;
        sess.tabs.push(TabSession {
            origin: DocumentOrigin::Internal(RelPath::new("notes/test.md").unwrap()),
            mode: EditorMode::Wysiwyg,
            cursor: CursorPosition { anchor: cursor_anchor, head: cursor_head },
            scroll: ScrollPosition { block: scroll_block, offset: 0.0 },
            preview_open: false,
        });
        let json = serde_json::to_string(&sess).unwrap();
        let back: Session = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(sess, back);
    }
}
