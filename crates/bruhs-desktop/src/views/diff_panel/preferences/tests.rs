use super::*;
use ::core::prelude::v1::test;
#[test]
fn hiding_turn_whitespace_keeps_original_spelling_and_hides_empty_edits() {
    let mut turns = vec![DesktopTurnFiles {
        prompt: String::new(),
        label: String::new(),
        files: vec![
            DesktopDiffFile {
                path: "src/lib.rs".into(),
                is_binary: false,
                added: false,
                deleted: false,
                hunks: vec![Hunk {
                    header: "@@ edit 1 @@".into(),
                    lines: lcs_diff("  one\nold", "one\n  new"),
                }],
            },
            DesktopDiffFile {
                path: "only-spaces".into(),
                is_binary: false,
                added: false,
                deleted: false,
                hunks: vec![Hunk {
                    header: String::new(),
                    lines: lcs_diff("one", " one "),
                }],
            },
        ],
    }];
    ignore_turn_whitespace(&mut turns);
    assert_eq!(turns[0].files.len(), 1);
    let lines = &turns[0].files[0].hunks[0].lines;
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.kind == LineKind::Add)
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["  new"]
    );
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.kind == LineKind::Remove)
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        ["old"]
    );
}

#[test]
fn split_diff_pairs_replacements_and_preserves_extra_lines() {
    let lines = lcs_diff("context\nold\nlast", "context\nnew\nextra\nlast");
    let rows = split_rows(&lines);
    assert_eq!(rows.len(), 4);
    let text = |index: Option<usize>| index.map(|i| lines[i].text.as_str());
    assert_eq!(
        rows.iter()
            .map(|(old, new)| (text(*old), text(*new)))
            .collect::<Vec<_>>(),
        [
            (Some("context"), Some("context")),
            (Some("old"), Some("new")),
            (None, Some("extra")),
            (Some("last"), Some("last"))
        ]
    );
}
