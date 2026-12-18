use super::{is_shortcut, keycaps};
use ::core::prelude::v1::test;

fn caps(text: &str) -> Vec<String> {
    keycaps(text)
        .unwrap_or_default()
        .into_iter()
        .map(|cap| cap.to_string())
        .collect()
}

#[test]
fn a_shortcut_splits_into_one_cap_per_key() {
    assert_eq!(caps("⌘⇧O"), ["⌘", "⇧", "O"]);
    assert_eq!(caps("⌘↵"), ["⌘", "Enter"]);
    assert_eq!(caps("⌘ Enter"), ["⌘", "Enter"]);
    assert_eq!(caps("⌘⇧Space"), ["⌘", "⇧", "Space"]);
    assert_eq!(caps("⌘⇧SPACE"), ["⌘", "⇧", "Space"]);
    assert_eq!(caps("⌘."), ["⌘", "."]);
    assert_eq!(caps("⌘1"), ["⌘", "1"]);
    assert_eq!(caps("↵"), ["Enter"]);
    assert_eq!(caps("esc"), ["Esc"]);
    assert_eq!(caps("↑↓"), ["↑", "↓"]);
    assert_eq!(caps("t"), ["T"]);
    assert_eq!(caps("Ctrl+Shift+K"), ["⌃", "⇧", "K"]);
    assert_eq!(caps("cmd-shift-k"), ["⌘", "⇧", "K"]);
    assert_eq!(caps("⌘-"), ["⌘", "-"]);
    assert_eq!(caps("+"), ["+"]);
    assert!(keycaps("  ").is_none());
}

#[test]
fn only_shortcut_looking_text_is_a_shortcut() {
    assert!(is_shortcut("⌘K"));
    assert!(is_shortcut("↵"));
    assert!(is_shortcut("esc"));
    assert!(is_shortcut("↑↓"));
    assert!(is_shortcut("T"));
    assert!(is_shortcut("Ctrl+Shift+K"));
    assert!(is_shortcut("ctrl-k"));
    assert!(!is_shortcut("main: ~/code/app"));
    assert!(!is_shortcut("beta"));
    assert!(!is_shortcut("read-only"));
    assert!(!is_shortcut("switch provider"));
    assert!(!is_shortcut(""));
}
