//! Editing behaviour, written as `before` → command → `after` with `|` marking the caret
//! (and `[` `]` a selection where needed).

use hatsune_core::{DocumentOrigin, EditorMode};
use hatsune_ui::state::{BlockFormat, EditorState, InlineFormat, Motion};
use tempfile::TempDir;

struct Doc {
    ed: EditorState,
    _dir: TempDir,
}

/// `¦` marks the caret; two of them mark a selection.
fn doc(text: &str) -> Doc {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.md");
    let marks: Vec<usize> = text
        .match_indices('¦')
        .enumerate()
        .map(|(n, (i, m))| i - n * m.len())
        .collect();
    std::fs::write(&path, text.replace('¦', "")).unwrap();
    let origin = DocumentOrigin::External(path.clone());
    let mut ed = EditorState::open(origin, path, dir.path().join("rec"), 500).unwrap();
    ed.set_cursor(marks[0], *marks.last().unwrap());
    Doc { ed, _dir: dir }
}

fn show(ed: &EditorState) -> String {
    let mut s = ed.text();
    let sel = ed.selection();
    if !sel.is_empty() {
        s.insert(sel.end, '¦');
    }
    s.insert(sel.start, '¦');
    s
}

#[track_caller]
fn check<R>(before: &str, run: impl FnOnce(&mut EditorState) -> R, after: &str) {
    let mut d = doc(before);
    let original = d.ed.text();
    run(&mut d.ed);
    assert_eq!(show(&d.ed), after);
    if d.ed.text() != original {
        while d.ed.undo() {}
        assert_eq!(d.ed.text(), original, "undo restores the document");
    }
}

fn enter(ed: &mut EditorState) {
    let _ = ed.newline();
}

#[test]
fn enter_continues_and_leaves_structures() {
    check("- a¦", enter, "- a\n- ¦");
    check("- a\n- ¦", enter, "- a\n\n¦");
    check("> - a\n> - ¦", enter, "> - a\n>\n> ¦");
    check("- a\n\n- ¦", enter, "- a\n\n¦");
    check("- a\n  - ¦", enter, "- a\n- ¦");
    check("- [x] a¦", enter, "- [x] a\n- [ ] ¦");
    check("> a¦", enter, "> a\n> ¦");
    check("> a\n> ¦", enter, "> a\n\n¦");
    check("> a\n>\n> ¦", enter, "> a\n>\n¦");
    check("1. a¦\n2. b\n3. c", enter, "1. a\n2. ¦\n3. b\n4. c");
    check("1. a¦b\n2. c", enter, "1. a\n2. ¦b\n3. c");
    check(
        "1. a¦\n   - x\n2. b\n\ntext",
        enter,
        "1. a\n2. ¦\n   - x\n3. b\n\ntext",
    );
    check("para¦graph", enter, "para\n¦graph");
    check("# T¦", enter, "# T\n¦");
}

#[test]
fn enter_opens_blocks() {
    check("```rust¦", enter, "```rust\n¦\n```");
    check("$$¦", enter, "$$\n¦\n$$");
    check("```\n    x¦\n```", enter, "```\n    x\n    ¦\n```");
    check("|a|b|¦", enter, "|a|b|\n| --- | --- |\n| ¦ |  |\n");
}

#[test]
fn backspace_respects_structure() {
    let bs = |ed: &mut EditorState| ed.backspace();
    check("- a\n- ¦b", bs, "- a\n¦b");
    check("- a\n  - ¦b", bs, "- a\n- ¦b");
    check("> ¦a", bs, "¦a");
    check("## ¦a", bs, "¦a");
    check("(¦)", bs, "¦");
    check("👨‍👩‍👧‍👦¦", bs, "¦");
    check("a\n¦b", bs, "a¦b");
}

#[test]
fn tab_nests_and_unnests() {
    let tab = |ed: &mut EditorState| ed.indent(false);
    let back = |ed: &mut EditorState| ed.indent(true);
    check("- a\n- b¦", tab, "- a\n  - b¦");
    check("1. a\n2. b¦", tab, "1. a\n   2. b¦");
    check("- a\n  - b¦", back, "- a\n- b¦");
    check("- a¦", back, "- a¦");
    check("a¦", tab, "a  ¦");
}

#[test]
fn tables_navigate_by_cell() {
    let t = "| a | b |\n| - | - |\n| c¦ | d |";
    check(t, |e| e.indent(false), "| a | b |\n| - | - |\n| c | ¦d¦ |");
    check(t, enter, "| a | b |\n| - | - |\n| c | d |\n| ¦ |  |");
    check(
        "| a | b |\n| - | - |\n| c | d |\n| ¦ |  |",
        enter,
        "| a | b |\n| - | - |\n| c | d |\n\n¦",
    );
    check(
        t,
        |e| e.move_caret(Motion::Right, false),
        "| a | b |\n| - | - |\n| c | ¦d |",
    );
    check(
        t,
        |e| e.insert_text("|"),
        "| a | b |\n| - | - |\n| c\\|¦ | d |",
    );
    check(
        "| a | b |\n| - | - |\n| c | ¦d |",
        |e| e.backspace(),
        "| a | b |\n| - | - |\n| c | ¦d |",
    );
    check(
        "| ¦a | b |\n| - | - |\n| c¦ | d |",
        |e| e.backspace(),
        "| ¦ |  |\n| - | - |\n|  | d |",
    );
}

#[test]
fn inline_formats_toggle() {
    let bold = |e: &mut EditorState| e.toggle_inline(InlineFormat::Bold);
    check("a ¦b c¦ d", bold, "a **¦b c¦** d");
    check("a **¦b c¦** d", bold, "a ¦b c¦ d");
    check("wo¦rd", bold, "**wo¦rd**");
    check("**wo¦rd**", bold, "wo¦rd");
    check("中文¦", bold, "中文**¦**");
    check("中文**¦**", bold, "中文¦");
    check("***¦x¦***", bold, "*¦x¦*");
    check("a ¦b¦", |e| e.toggle_inline(InlineFormat::Code), "a `¦b¦`");
    check("`¦b¦`", |e| e.toggle_inline(InlineFormat::Code), "¦b¦");
    check("*¦b¦*", bold, "***¦b¦***");
}

#[test]
fn block_formats_toggle() {
    let h2 = |e: &mut EditorState| e.toggle_block(BlockFormat::Heading(2));
    check("ti¦tle", h2, "## ti¦tle");
    check("## ti¦tle", h2, "ti¦tle");
    check("# ti¦tle", h2, "## ti¦tle");
    let bullet = |e: &mut EditorState| e.toggle_block(BlockFormat::Bullet);
    check("¦a\nb¦", bullet, "- ¦a\n- b¦");
    check("- ¦a\n- b¦", bullet, "¦a\nb¦");
    check("1. a¦", bullet, "- a¦");
    check("a¦", |e| e.toggle_block(BlockFormat::Task), "- [ ] a¦");
    check(
        "¦a\nb¦",
        |e| e.toggle_block(BlockFormat::Ordered),
        "1. ¦a\n2. b¦",
    );
    check("a¦", |e| e.toggle_block(BlockFormat::Quote), "> a¦");
}

#[test]
fn pairs_and_links() {
    check("¦", |e| e.insert_text("("), "(¦)");
    check("(a¦)", |e| e.insert_text(")"), "(a)¦");
    check("¦ab", |e| e.insert_text("("), "(¦ab");
    check("¦ab¦", |e| e.insert_text("*"), "*¦ab¦*");
    check("don¦t", |e| e.insert_text("'"), "don'¦t");
    check("¦ab¦", |e| e.insert_link(None), "[ab](¦)");
    check(
        "¦ab¦",
        |e| e.insert_link(Some("https://x.y")),
        "[ab](https://x.y)¦",
    );
}

#[test]
fn line_commands() {
    check("a\nb¦\nc", |e| e.move_lines(false), "b¦\na\nc");
    check("a\nb¦\nc", |e| e.move_lines(true), "a\nc\nb¦");
    check("a¦", |e| e.duplicate_lines(), "a\na¦");
    check("a\nb¦\nc", |e| e.delete_lines(), "a\n¦c");
    check("- foo bar¦", |e| e.delete_to(Motion::WordLeft), "- foo ¦");
    check("- foo bar¦", |e| e.delete_to_line_edge(false), "- ¦");
}

#[test]
fn caret_skips_hidden_markers() {
    check(
        "- a\n- ¦b",
        |e| e.move_caret(Motion::Left, false),
        "- a¦\n- b",
    );
    check(
        "- a¦\n- b",
        |e| e.move_caret(Motion::Right, false),
        "- a\n- ¦b",
    );
    check("- a¦\n- b", |e| e.delete_forward(), "- a¦b");
    let mut d = doc("- a\n- ¦b");
    d.ed.mode = EditorMode::Source;
    d.ed.move_caret(Motion::Left, false);
    assert_eq!(show(&d.ed), "- a\n-¦ b");
}

#[test]
fn ime_is_one_undo_step() {
    let mut d = doc("a¦b");
    d.ed.set_ime_preedit("zh", None, None);
    d.ed.set_ime_preedit("zhong", None, Some(2..2));
    assert_eq!(show(&d.ed), "azh¦ongb");
    d.ed.commit_ime("中");
    assert_eq!(show(&d.ed), "a中¦b");
    d.ed.undo();
    assert_eq!(show(&d.ed), "a¦b");
    d.ed.set_ime_preedit("zh", None, None);
    d.ed.set_ime_preedit("", None, None);
    assert_eq!(show(&d.ed), "a¦b");
}

#[test]
fn reload_keeps_caret_and_undo() {
    let mut d = doc("one\ntwo\nthr¦ee");
    std::fs::write(&d.ed.save.path, "ONE more\ntwo\nthree").unwrap();
    d.ed.reload_from_disk().unwrap();
    assert_eq!(show(&d.ed), "ONE more\ntwo\nthr¦ee");
    d.ed.undo();
    assert_eq!(d.ed.text(), "one\ntwo\nthree");
}

#[test]
fn closing_backtick_steps_over_the_inserted_one() {
    let mut d = doc("¦");
    for c in "用 `code`，".chars() {
        d.ed.insert_text(&c.to_string());
    }
    assert_eq!(d.ed.text(), "用 `code`，");
}

#[test]
fn blocks_are_inserted_after_the_current_line_or_table() {
    let mut d = doc("abc¦ def");
    d.ed.insert_code_block();
    assert_eq!(show(&d.ed), "abc def\n\n```¦\n\n```");
    d.ed.insert_text("rust");
    d.ed.newline();
    d.ed.insert_text("x");
    assert_eq!(show(&d.ed), "abc def\n\n```rust\nx¦\n```");

    let table = "| a | b |\n| - | - |\n| c | d |";
    let mut d = doc(&format!("{}\n\nend", table.replacen("a", "a¦", 1)));
    d.ed.insert_code_block();
    assert_eq!(show(&d.ed), format!("{table}\n\n```¦\n\n```\n\nend"));
}
