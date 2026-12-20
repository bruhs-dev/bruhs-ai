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
    let viewport = editor.enclosingScrollView().expect("scrollable draft");
    text.scrollRangeToVisible(NSRange::new(0, 0));
    if let Some(dir) = folder {
        crate::mac::save_view(&viewport, &dir.join("two.png"));
    }
    assert!(
        find_control(window, "draft-header-0").is_some(),
        "missing first code block header"
    );
    assert!(
        find_control(window, "draft-header-1").is_some(),
        "missing second code block header"
    );
    assert!(find_control(window, "draft-language").is_none());
    let first = control(window, "draft-header-0");
    let second = control(window, "draft-header-1");
    use objc2_app_kit::NSAccessibility;
    assert_eq!(
        first
            .accessibilityLabel()
            .expect("named language control")
            .to_string(),
        "Code language: Python"
    );
    assert_eq!(
        second
            .accessibilityLabel()
            .expect("named language control")
            .to_string(),
        "Code language: JavaScript"
    );
    assert!(
        first.frame().origin.x > viewport.frame().size.width * 0.5,
        "short snippet used a separate header"
    );
    assert!(second.frame().origin.x > viewport.frame().size.width * 0.5);
    assert_eq!(
        first.frame().origin.y + first.frame().size.height * 0.5,
        editor.textContainerOrigin().y + 40.,
        "menu should be vertically centered on the first snippet"
    );
    assert_eq!(second.frame().origin.y - first.frame().origin.y, 80.);
    assert_eq!(viewport.frame().size.height, 194.);
    assert!(editor.bounds().size.height <= viewport.frame().size.height + 0.5);
    // SAFETY: The draft and both buttons are mounted in this window.
    unsafe {
        assert_eq!(editor.nextKeyView().as_deref(), Some(&*first));
        assert_eq!(first.nextKeyView().as_deref(), Some(&*second));
    }
    text.setSelectedRange(selected(SOURCE));
    let open = || {
        press(window, "draft-header-1");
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
    press(window, "draft-header-0");
    send_key(window, "r", 15, Mod::empty());
    send_key(window, "s", 1, Mod::empty());
    enter(window);
    check(&SOURCE.replace("```py", "```rust"));
    undo.undo();
    assert_eq!(editor.string().to_string(), SOURCE);
    text.setSelectedRange(selected(SOURCE));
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
    assert!(find_control(window, "draft-header-0").is_none());
    for (name, value) in [
        ("one", "```rs\nfn main() {}\n```"),
        ("plain", "~~~\nhello\n~~~"),
    ] {
        // SAFETY: The editor is empty at the start of each fixture.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str(value), NSRange::new(0, 0));
        }
        assert_eq!(viewport.frame().size.height, 74.);
        assert!(editor.bounds().size.height <= 74.5);
        if let Some(dir) = folder {
            crate::mac::save_view(&viewport, &dir.join(format!("{name}.png")));
        }
        assert_eq!(editor.string().to_string(), value);
        undo.undo();
        assert!(editor.string().is_empty());
    }
    let rust = "🍊\n```rs title=example\nfn greet(name: String) {\n    let count = 42; // café\n    println!(\"Hello 🍎\");\n}\n```";
    let two = "```py\nprint('🍊')\n```\n```js\nconst count = 42;\n```";
    let snapshot = |name: &str| {
        text.scrollRangeToVisible(NSRange::new(0, 0));
        if let Some(dir) = folder {
            crate::mac::save_view(&viewport, &dir.join(format!("syntax-{name}.png")));
        }
    };
    let color = |needle: &str| {
        let value = editor.string().to_string();
        let offset = value[..value.find(needle).expect("token in draft")]
            .encode_utf16()
            .count();
        // SAFETY: The UTF-16 offset points into the live editor and the key is an AppKit constant.
        unsafe {
            editor
                .textStorage()
                .expect("draft storage")
                .attribute_atIndex_effectiveRange(
                    objc2_app_kit::NSForegroundColorAttributeName,
                    offset,
                    std::ptr::null_mut(),
                )
                .expect("token color")
                .downcast::<objc2_app_kit::NSColor>()
                .expect("foreground color")
        }
    };
    let insert = |value: &str| {
        assert!(editor.string().is_empty());
        // SAFETY: The empty editor admits a zero-length insertion at its start.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str(value), NSRange::new(0, 0));
        }
        assert_eq!(editor.string().to_string(), value);
    };
    insert(rust);
    undo.undo();
    assert!(editor.string().is_empty());
    undo.redo();
    assert_eq!(editor.string().to_string(), rust);
    snapshot("rust");
    let keyword = color("fn ");
    let body = color("name:");
    assert_ne!(keyword, body, "draft skipped syntax highlighting");
    assert_eq!(color("let "), keyword);
    let number = rust[..rust.find("42").expect("number in fixture")]
        .encode_utf16()
        .count();
    text.setSelectedRange(NSRange::new(number, 2));
    send_key(window, "x", 7, Mod::empty());
    assert_eq!(editor.string().to_string(), rust.replace("42", "x"));
    assert_eq!(color("x;"), body);
    undo.undo();
    assert_eq!(editor.string().to_string(), rust);
    assert_ne!(color("42"), body);
    let selection = NSRange::new(0, 2);
    text.setSelectedRange(selection);
    press(window, "draft-header-0");
    for (letter, key) in [("t", 17), ("e", 14), ("x", 7), ("t", 17)] {
        send_key(window, letter, key, Mod::empty());
    }
    enter(window);
    assert_eq!(
        editor.string().to_string(),
        rust.replace("```rs", "```text")
    );
    assert_eq!(text.selectedRange(), selection);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    text.setSelectedRange(NSRange::new(editor.string().length(), 0));
    snapshot("plain");
    for token in ["fn ", "greet", "String", "42", "// café", "Hello"] {
        assert_eq!(color(token), body, "stale colors on {token}");
    }
    undo.undo();
    assert_eq!(editor.string().to_string(), rust);
    assert_eq!(color("fn "), keyword);
    undo.redo();
    assert_eq!(color("fn "), body);
    undo.undo();
    undo.undo();
    insert(two);
    snapshot("two");
    assert_eq!(color("const "), keyword);
    assert_ne!(color("'🍊'"), body);
    undo.undo();
    assert!(editor.string().is_empty());
    let near = format!("```javascript\nconst label = '{}';\n```", "a".repeat(43));
    insert(&near);
    undo.undo();
    undo.redo();
    let wide = window.contentView().expect("app content").bounds().size;
    let header = control(window, "draft-header-0");
    let compact = || {
        let frame = header.frame();
        frame.origin.x > viewport.frame().size.width * 0.5
    };
    assert!(compact());
    assert_eq!(viewport.frame().size.height, 74.);
    let at = near.find("label").expect("selected name");
    let chosen = NSRange::new(at, 5);
    text.setSelectedRange(chosen);
    window.setContentSize(objc2_foundation::NSSize::new(860., 740.));
    assert!(!compact(), "language control overlaps code after narrowing");
    assert_eq!(text.selectedRange(), chosen);
    assert!(viewport.frame().size.height >= 94.);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    snapshot("narrow");
    window.setContentSize(wide);
    assert_eq!(control(window, "draft-header-0"), header);
    assert!(
        compact(),
        "language control did not return beside short code"
    );
    assert_eq!(text.selectedRange(), chosen);
    assert_eq!(viewport.frame().size.height, 74.);
    assert_eq!(editor.string().to_string(), near);
    let insert_at = near.find("const").expect("start of code");
    // SAFETY: The ASCII fixture has identical UTF-8 and UTF-16 offsets at the insertion point.
    unsafe {
        editor.insertText_replacementRange(
            &NSString::from_str("// title\n"),
            NSRange::new(insert_at, 0),
        );
    }
    assert!(!compact());
    assert_eq!(viewport.frame().size.height, 114.);
    assert_eq!(
        editor.string().to_string(),
        near.replace("const", "// title\nconst")
    );
    assert_eq!(
        text.selectedRange(),
        NSRange::new(chosen.location + 9, chosen.length)
    );
    snapshot("expanded");
    undo.undo();
    assert_eq!(editor.string().to_string(), near);
    assert!(compact());
    assert_eq!(viewport.frame().size.height, 74.);
    undo.undo();
    assert!(editor.string().is_empty());
    let many = "```py\nprint('hi')\n```\n".repeat(5);
    insert(&many);
    assert_eq!(viewport.frame().size.height, 214.);
    assert!(editor.bounds().size.height > viewport.frame().size.height);
    text.scrollRangeToVisible(NSRange::new(editor.string().length(), 0));
    assert!(editor.visibleRect().origin.y > 0.);
    assert!(find_control(window, "draft-header-4").is_some());
    undo.undo();
    assert!(editor.string().is_empty());
    println!("AppKit compact block, native reflow, selection, undo and scrolling passed");
    undo.removeAllActions();
    println!("AppKit code language search, cancellation, UTF-16 selection and undo passed");
}
