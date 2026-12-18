use super::*;
use bruhs_models::logic::keybindings::parse_chord;

#[test]
fn chord_caps_split_modifiers_and_name_keys_per_platform() {
    let chord = parse_chord("mod+shift+o", true).unwrap();
    assert_eq!(
        chord_caps(&chord, true),
        (
            vec!["⇧".into(), "⌘".into(), "O".into()],
            "Shift + Command + O".into()
        )
    );
    let chord = parse_chord("ctrl+alt+left", false).unwrap();
    assert_eq!(
        chord_caps(&chord, false),
        (
            vec!["Ctrl".into(), "Alt".into(), "←".into()],
            "Control + Alt + left arrow".into()
        )
    );
    let chord = parse_chord("escape", true).unwrap();
    assert_eq!(
        chord_caps(&chord, true),
        (vec!["Esc".into()], "Escape".into())
    );
    let chord = parse_chord("mod+/", true).unwrap();
    assert_eq!(chord_caps(&chord, true).0, ["⌘", "/"]);
    assert_eq!(condition_label("!terminalFocus"), "Outside terminal");
    assert_eq!(condition_label("custom && flag"), "custom && flag");
}
