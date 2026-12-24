use hatsune_core::autosave::{check_recovery, discard_recovery};
use hatsune_core::{DocumentOrigin, RelPath, SaveCoordinator, SaveOutcome, Workspace};
use std::fs;
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[test]
fn autosave_debounce_conflict_and_recovery_journal() {
    let dir = tempdir().unwrap();
    let mut ws = Workspace::create(dir.path()).unwrap();
    let rel = ws.create_file(None, Some("draft.md")).unwrap();
    let abs = rel.to_abs(ws.root());
    fs::write(&abs, "initial content").unwrap();

    let origin = DocumentOrigin::Internal(rel);
    let (mut coord, bytes) =
        SaveCoordinator::from_disk(origin.clone(), abs.clone(), ws.recovery_dir(), 250).unwrap();
    assert_eq!(bytes, b"initial content");
    assert!(!coord.is_dirty());

    let t0 = Instant::now();
    coord.mark_dirty(t0);
    assert!(coord.is_dirty());
    assert!(!coord.should_autosave(t0 + Duration::from_millis(100)));
    assert!(coord.should_autosave(t0 + Duration::from_millis(250)));

    // Write recovery journal simulating unsaved edits before crash
    coord.write_recovery(b"unsaved crashed edit").unwrap();
    let rec = check_recovery(&ws.recovery_dir(), &origin, &abs).unwrap();
    assert_eq!(rec.content, b"unsaved crashed edit");

    // Normal save writes atomically and clears recovery journal
    let outcome = coord.save(b"saved content").unwrap();
    assert_eq!(outcome, SaveOutcome::Saved);
    assert!(!coord.is_dirty());
    assert_eq!(fs::read(&abs).unwrap(), b"saved content");
    assert!(check_recovery(&ws.recovery_dir(), &origin, &abs).is_none());

    // Simulate concurrent external modification while buffer is dirty
    coord.mark_dirty(Instant::now());
    fs::write(&abs, b"external program edit with different length").unwrap();
    let conflict = coord.save(b"my local edit").unwrap();
    assert!(matches!(conflict, SaveOutcome::Conflict { .. }));
    // Disk was NOT overwritten
    assert_eq!(
        fs::read(&abs).unwrap(),
        b"external program edit with different length"
    );

    // Force save ("Keep Mine") overwrites disk
    assert_eq!(
        coord.force_save(b"my local edit").unwrap(),
        SaveOutcome::Saved
    );
    assert_eq!(fs::read(&abs).unwrap(), b"my local edit");

    // Discard recovery helper
    coord.write_recovery(b"temp").unwrap();
    discard_recovery(&ws.recovery_dir(), &origin);
    assert!(check_recovery(&ws.recovery_dir(), &origin, &abs).is_none());
}

#[test]
fn rel_path_rejects_parent_traversal() {
    assert!(RelPath::new("../secret.md").is_err());
    assert!(RelPath::new("a/../../b.md").is_err());
    assert_eq!(RelPath::new("a\\b\\c.md").unwrap().as_str(), "a/b/c.md");
}
