use hatsune_core::{TagFilter, TagFilterMode, TagManager, Workspace};
use proptest::prelude::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn tags_do_not_modify_md_and_filter_is_virtual() {
    let dir = tempdir().unwrap();
    let mut ws = Workspace::create(dir.path()).unwrap();

    let notes = ws.create_dir(None, "notes").unwrap();
    let a = ws.create_file(Some(&notes), Some("a.md")).unwrap();
    let b = ws.create_file(Some(&notes), Some("b.md")).unwrap();
    let c = ws.create_file(None, Some("c.md")).unwrap();

    let original_bytes = b"# Hello\nUnchanged content.\n";
    fs::write(a.to_abs(ws.root()), original_bytes).unwrap();

    let t_work = TagManager::create_tag(ws.meta_mut(), "工作", Some("#4f9cf9".into()));
    let t_read = TagManager::create_tag(ws.meta_mut(), "阅读", None);

    TagManager::add_tag_to_file(ws.meta_mut(), a.as_str(), &t_work.id);
    TagManager::add_tag_to_file(ws.meta_mut(), a.as_str(), &t_read.id);
    TagManager::add_tag_to_file(ws.meta_mut(), b.as_str(), &t_work.id);
    ws.save_meta().unwrap();

    // .md file bytes untouched
    assert_eq!(fs::read(a.to_abs(ws.root())).unwrap(), original_bytes);

    // Filter ALL (AND): only a.md
    let f_all = TagFilter {
        tags: vec![t_work.id.clone(), t_read.id.clone()],
        mode: TagFilterMode::All,
        include_untagged: false,
    };
    let tree_all = ws.filtered_tree(&f_all).unwrap().unwrap();
    assert_eq!(tree_all.collect_files(), vec![a.clone()]);
    // Preserves `notes` directory hierarchy
    assert_eq!(tree_all.children[0].name, "notes");

    // Filter ANY (OR): a.md and b.md
    let f_any = TagFilter {
        tags: vec![t_work.id.clone(), t_read.id.clone()],
        mode: TagFilterMode::Any,
        include_untagged: false,
    };
    let tree_any = ws.filtered_tree(&f_any).unwrap().unwrap();
    assert_eq!(tree_any.collect_files(), vec![a.clone(), b.clone()]);

    // Filter untagged only: c.md
    let f_untagged = TagFilter {
        tags: vec![],
        mode: TagFilterMode::All,
        include_untagged: true,
    };
    let tree_untagged = ws.filtered_tree(&f_untagged).unwrap().unwrap();
    assert_eq!(tree_untagged.collect_files(), vec![c.clone()]);

    // Deleting tag cleans file associations
    assert!(TagManager::delete_tag(ws.meta_mut(), &t_read.id));
    assert_eq!(
        TagManager::file_tags(ws.meta(), a.as_str()),
        std::slice::from_ref(&t_work.id)
    );
}

proptest! {
    #[test]
    fn prop_tag_filter_all_implies_any(
        file_tags in prop::collection::vec(0u8..5, 0..5),
        filter_tags in prop::collection::vec(0u8..5, 1..4),
    ) {
        let ft: Vec<String> = file_tags.into_iter().map(|i| format!("t_{i}")).collect();
        let q: Vec<String> = filter_tags.into_iter().map(|i| format!("t_{i}")).collect();
        let all = TagFilter { tags: q.clone(), mode: TagFilterMode::All, include_untagged: false };
        let any = TagFilter { tags: q, mode: TagFilterMode::Any, include_untagged: false };
        if all.matches(&ft) {
            prop_assert!(any.matches(&ft));
        }
    }
}
