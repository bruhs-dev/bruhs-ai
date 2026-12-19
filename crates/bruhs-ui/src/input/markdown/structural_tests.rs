use super::*;

#[test]
fn structural_keys_respect_send_mode_utf8_and_fences() {
    let source = "- café";
    let position = source.len()..source.len();
    let projection = Projection::new(source, None);
    let edit = |key, newline| projection.structural_edit(source, position.clone(), key, newline);
    assert!(edit(ComposerKey::Enter, false).is_none());
    assert_eq!(edit(ComposerKey::ShiftEnter, false).unwrap().text, "\n- ");
    assert_eq!(edit(ComposerKey::Enter, true).unwrap().text, "\n- ");
    assert!(projection
        .structural_edit(source, 6..6, ComposerKey::Tab, false)
        .is_none());
    let code = "```rust\n  - café\n```";
    let at = code.find("\n```").unwrap();
    let edit = Projection::new(code, None)
        .structural_edit(code, at..at, ComposerKey::Enter, false)
        .unwrap();
    assert_eq!(edit.text, "\n  ");
    assert_eq!(edit.selection, at + 3..at + 3);
}
