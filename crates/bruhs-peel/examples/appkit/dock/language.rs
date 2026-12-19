use super::*;

pub(super) fn check_draft_language(
    window: &objc2_app_kit::NSWindow,
    folder: Option<&std::path::Path>,
) {
    let capture = |name: &str| {
        if let Some(dir) = folder {
            crate::mac::save_window(window, &dir.join(name));
        }
    };
    const SOURCE: &str =
        "🍎\n```py\npass\n```\n\n```js title=demo\nlet fruit = \"🍊 café\";\n```\nDone";
    const SELECTION: &str = "🍊 café";
    let expected = SOURCE.replace("```js", "```rust");
    let selected = |value: &str| {
        let start = value.find(SELECTION).expect("selected text");
        NSRange::new(
            value[..start].encode_utf16().count(),
            SELECTION.encode_utf16().count(),
        )
    };
    let editor = draft(window);
    let text: &NSText = &editor;
    let undo = editor.undoManager().expect("composer undo manager");
    assert!(editor.string().is_empty());
    assert!(!undo.canUndo());
    assert!(find_control(window, "draft-language").is_none());
    // SAFETY: This focused fixture editor is empty and the replacement starts at its first UTF-16 unit.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(SOURCE), NSRange::new(0, 0));
    }
    assert_eq!(editor.string().to_string(), SOURCE);
    undo.undo();
    assert!(editor.string().is_empty());
    undo.redo();
    assert_eq!(editor.string().to_string(), SOURCE);
    text.setSelectedRange(selected(SOURCE));
    let open = || {
        press(window, "draft-language");
        let field = control(window, "language-search")
            .downcast::<NSTextField>()
            .expect("language filter");
        assert!(
            field.currentEditor().is_some(),
            "language search needs focus"
        );
        assert!(field.stringValue().is_empty());
        let options = control(window, "language-options")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("language list");
        assert!(options.numberOfRows() > 1);
        assert!(options.selectedRow() >= 0);
        options
    };
    let check = |value: &str| {
        assert!(find_control(window, "language-search").is_none());
        assert_eq!(draft(window), editor, "the composer was replaced");
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        assert_eq!(editor.string().to_string(), value);
        assert_eq!(text.selectedRange(), selected(value));
    };
    capture("composer.png");
    let options = open();
    capture("languages.png");
    let initial = options.selectedRow();
    send_key(window, "\u{f701}", 125, Mod::Function);
    assert_ne!(options.selectedRow(), initial);
    send_key(window, "\u{1b}", 53, Mod::empty());
    check(SOURCE);
    let options = open();
    assert_eq!(options.selectedRow(), initial);
    send_key(window, "r", 15, Mod::empty());
    send_key(window, "s", 1, Mod::empty());
    capture("search.png");
    assert_eq!(options.selectedRow(), 0, "exact alias should rank first");
    enter(window);
    check(&expected);
    assert!(undo.canUndo(), "changing language cleared composer undo");
    undo.undo();
    assert_eq!(editor.string().to_string(), SOURCE, "undo only the tag");
    undo.redo();
    assert_eq!(editor.string().to_string(), expected);
    undo.undo();
    undo.undo();
    assert!(editor.string().is_empty());
    assert!(find_control(window, "draft-language").is_none());
    undo.removeAllActions();
    println!("AppKit code language search, cancellation, UTF-16 selection and undo passed");
}
