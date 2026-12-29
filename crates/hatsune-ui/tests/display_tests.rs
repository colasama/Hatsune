//! The display model must cover every source byte for real documents in every mode.

use hatsune_core::{DocumentOrigin, EditorMode};
use hatsune_ui::state::EditorState;
use hatsune_ui::state::display::{Reveal, UnitKind, code_lines, source_line, text_lines, units};
use std::path::Path;
use tempfile::TempDir;

fn open(text: &str) -> (EditorState, TempDir) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.md");
    std::fs::write(&path, text).unwrap();
    let origin = DocumentOrigin::External(path.clone());
    let ed = EditorState::open(origin, path, dir.path().join("rec"), 500).unwrap();
    (ed, dir)
}

#[test]
fn units_cover_every_line_of_the_fixtures() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/docs");
    let mut seen = 0;
    for entry in std::fs::read_dir(docs).unwrap().flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        seen += 1;
        let (mut ed, _dir) = open(&text);
        for mode in [EditorMode::Wysiwyg, EditorMode::Source] {
            ed.mode = mode;
            let mut next = 0;
            for unit in units(&ed) {
                assert_eq!(unit.lines.start, next, "{:?}", entry.path());
                next = unit.lines.end;
                let lines = match unit.kind {
                    UnitKind::Text | UnitKind::Gap => {
                        text_lines(&ed, &unit, Reveal::Nothing, &|_| Some(4))
                    }
                    UnitKind::Source => vec![source_line(&ed, &unit)],
                    UnitKind::Table(_) | UnitKind::Rule | UnitKind::Toc => continue,
                    _ => code_lines(&ed, &unit, true),
                };
                assert_eq!(lines.len(), unit.lines.len());
                for l in &lines {
                    let total: usize = l.line.spans.iter().map(|s| s.len).sum();
                    assert_eq!(total, l.line.text.len(), "{:?}", l.line);
                }
            }
            assert_eq!(next, ed.line_starts().len());
        }
    }
    assert!(seen >= 5);
}

#[test]
fn list_lines_know_their_depth() {
    let (ed, _dir) = open("- a\n  more\n  - b\n    1. c\n- d\n");
    let unit = &units(&ed)[0];
    let lines = text_lines(&ed, unit, Reveal::Nothing, &|_| None);
    let depth: Vec<_> = lines.iter().map(|l| l.decor.depth).collect();
    assert_eq!(depth, [1, 1, 2, 3, 1]);
    assert_eq!(lines[1].line.text, "more");
}

#[test]
fn heading_marker_hangs_only_while_editing() {
    let (ed, _dir) = open("## T\n");
    let unit = &units(&ed)[0];
    let idle = text_lines(&ed, unit, Reveal::Nothing, &|_| None);
    assert_eq!((idle[0].line.text.as_str(), idle[0].line.hang), ("T", 0));
    let active = text_lines(&ed, unit, Reveal::At(3), &|_| None);
    assert_eq!(
        (active[0].line.text.as_str(), active[0].line.hang),
        ("T", 3)
    );
}

#[test]
fn nested_code_hides_its_container_syntax() {
    let src = "> - a\n>   ```rust\n>   let x = 1;\n>     y\n>   ```\n> - b\n";
    let (ed, _dir) = open(src);
    let unit = &units(&ed)[0];
    let lines = text_lines(&ed, unit, Reveal::Nothing, &|_| None);
    let text: Vec<_> = lines.iter().map(|l| l.line.text.as_str()).collect();
    assert_eq!(text, ["a", "```rust", "let x = 1;", "  y", "```", "b"]);
    assert!(lines[2].line.spans.len() > 1, "highlighted");
    assert_eq!((lines[2].decor.quotes, lines[2].decor.depth), (1, 1));
    let at = lines[2].base + lines[2].line.to_source(0);
    assert!(src[at..].starts_with("let x"));
}
