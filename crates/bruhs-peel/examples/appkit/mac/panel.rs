use super::*;

fn shortcut(window: &NSWindow, key: &str, code: u16, flags: NSEventModifierFlags) {
    let chars = NSString::from_str(key);
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, objc2_foundation::NSPoint::new(0., 0.), flags,
        0., window.windowNumber(), None, &chars, &chars, false, code,
    ).expect("header shortcut");
    assert!(window.performKeyEquivalent(&event), "unhandled {key}");
}

fn check_header(window: &NSWindow, key: &str, label: &str, expanded: bool) {
    let button = control(window, key);
    assert_eq!(
        button.toolTip().expect("shortcut tooltip").to_string(),
        label
    );
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*button)
            .expect("header label")
            .to_string(),
        label
    );
    assert_eq!(button.isAccessibilityExpanded(), expanded, "{key}");
}

pub fn panel() -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let model = crate::chat::terminal(root.path())?;
    dispatch2::DispatchQueue::main().exec_async(|| {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            let editor = draft(&window);
            // SAFETY: Replace an empty range in our own fixture.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("keep 🍊"),
                    NSRange::new(0, 0),
                );
            }
            editor.setSelectedRange(NSRange::new(5, 2));
            let panel =
                |open| check_header(&window, "panel-toggle", "Toggle right panel (⌘⌥B)", open);
            panel(false);
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Option;
            shortcut(&window, "b", 11, modifiers);
            panel(true);
            shortcut(&window, "b", 11, modifiers);
            panel(false);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            press(&window, "panel-toggle");
            panel(true);
            let heading = control(&window, "panel-launcher")
                .downcast::<NSTextField>()
                .expect("launcher heading");
            assert_eq!(heading.alignment(), NSTextAlignment::Center);
            for key in ["panel-terminal", "panel-diff", "panel-tasks", "panel-files"] {
                let row = control(&window, key)
                    .downcast::<NSButton>()
                    .expect("launcher row");
                assert!(
                    !row.isBordered() && row.image().is_some(),
                    "missing icon on {key}"
                );
                assert_eq!(row.alignment(), NSTextAlignment::Left);
            }
            send_key(&window, "f", 3, NSEventModifierFlags::empty());
            panel_step(0, 0);
        })
        .is_err()
        {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

pub(crate) fn drag_panel(window: &NSWindow, from: f64, to: f64) {
    for (kind, x) in [
        (NSEventType::LeftMouseDown, from),
        (NSEventType::LeftMouseDragged, to),
        (NSEventType::LeftMouseUp, to),
    ] {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, objc2_foundation::NSPoint::new(x, 300.), NSEventModifierFlags::empty(),
            0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("panel drag event");
        window.sendEvent(&event);
    }
}

pub(super) fn check_dragged_chat(window: &NSWindow) {
    let handle = control(window, "panel-resize");
    let draft = draft(window);
    let hint = draft
        .subviews()
        .to_vec()
        .into_iter()
        .find_map(|view| view.downcast::<NSTextField>().ok())
        .expect("draft placeholder");
    assert_eq!(hint.lineBreakMode(), NSLineBreakMode::ByWordWrapping);
    let attach = control(window, "attach").frame();
    let send = control(window, "send").frame();
    assert!(
        (attach.origin.y - send.origin.y).abs() < 1.,
        "split composer footer"
    );
    control(window, "effort");
    for edge in (640..=740).map(f64::from) {
        let start = handle.frame().origin.x + 4.;
        if edge != start {
            drag_panel(window, start, edge);
        }
        assert_eq!(handle.frame().origin.x + 4., edge);
        for key in ["setup-title", "setup-detail"] {
            let label = control(window, key)
                .downcast::<NSTextField>()
                .expect("native sign-in label");
            let frame = label.frame().size;
            let check = NSTextField::wrappingLabelWithString(
                &label.stringValue(),
                MainThreadMarker::new().expect("main thread"),
            );
            check.setFont(label.font().as_deref());
            check.setPreferredMaxLayoutWidth(frame.width);
            let measured = check.intrinsicContentSize();
            assert!(
                measured.height <= frame.height,
                "{key} clipped at {edge}: {measured:?} in {frame:?}"
            );
        }
    }
    println!("AppKit resized sign-in labels fit across 101 widths");
}

fn panel_step(step: usize, attempts: usize) {
    use dispatch2::{DispatchQueue, DispatchTime};
    use NSEventModifierFlags as Mod;
    let delay = DispatchTime::try_from(std::time::Duration::from_millis(20)).expect("delay");
    DispatchQueue::main()
        .after(delay, move || {
            if std::panic::catch_unwind(|| {
                let window = test_window();
                let key = [
                    "panel-files-list",
                    "panel-content",
                    "panel-content",
                    "panel-no-tasks",
                ][step];
                let Some(view) = find_control(&window, key) else {
                    assert!(attempts < 200, "waiting for {key} at step {step}");
                    return panel_step(step, attempts + 1);
                };
                match step {
                    0 => {
                        let list = view.downcast::<NSTableView>().expect("file list");
                        assert_eq!(list.numberOfRows(), 1);
                        assert!(window.makeFirstResponder(Some(&list)));
                        send_key(&window, "\u{f701}", 125, Mod::Function);
                        assert_eq!(list.selectedRow(), 0);
                        enter(&window);
                    }
                    1 => {
                        let text = view.downcast::<NSTextView>().expect("file document");
                        assert_eq!(text.string().to_string(), "fn changed() { /* 🍊 */ }\n");
                        let range = NSRange::new(3, 7);
                        assert!(window.makeFirstResponder(Some(&text)));
                        text.setSelectedRange(range);
                        let handle = control(&window, "panel-resize");
                        assert_eq!(handle.frame().origin.x, 736.);
                        drag_panel(&window, 742., 642.);
                        assert_eq!(handle.frame().origin.x, 636.);
                        assert!(window.firstResponder().as_deref() == Some(&*text));
                        assert_eq!(NSTextInputClient::selectedRange(&*text), range);
                        window.setContentSize(objc2_foundation::NSSize::new(800., 740.));
                        assert_eq!(NSTextInputClient::selectedRange(&*text), range);
                        window.setContentSize(objc2_foundation::NSSize::new(1280., 740.));
                        assert_eq!(handle.frame().origin.x, 636.);
                        drag_panel(&window, 640., 740.);
                        assert_eq!(handle.frame().origin.x, 736.);
                        assert_eq!(NSTextInputClient::selectedRange(&*text), range);
                        println!("AppKit divider drag, width restoration, file selection and focus passed");
                        press(&window, "panel-add");
                        send_key(&window, "d", 2, Mod::empty());
                    }
                    2 => {
                        let text = view.downcast::<NSTextView>().expect("diff document");
                        crate::chat::check_git_review(&text.string().to_string());
                        press(&window, "panel-add");
                        send_key(&window, "t", 17, Mod::empty());
                    }
                    3 => {
                        let heading =
                            view.downcast::<NSTextField>().expect("empty tasks heading");
                        assert_eq!(heading.alignment(), NSTextAlignment::Center);
                        let start = control(&window, "panel-start").frame();
                        assert!(start.size.width <= 160.);
                        assert!((start.origin.x + start.size.width / 2. - 1010.).abs() <= 1.);
                        press(&window, "panel-close");
                        let editor = draft(&window);
                        assert!(window.firstResponder().as_deref() == Some(&*editor));
                        assert_eq!(editor.string().to_string(), "keep 🍊");
                        assert_eq!(
                            NSTextInputClient::selectedRange(&*editor),
                            NSRange::new(5, 2)
                        );
                        println!(
                        "AppKit files, source selection, diff, tasks and draft focus passed"
                    );
                        window.close();
                        return;
                    }
                    _ => unreachable!(),
                }
                panel_step(step + 1, 0);
            })
            .is_err()
            {
                std::process::exit(1);
            }
        })
        .expect("schedule panel step");
}

pub fn terminal() -> std::io::Result<()> {
    use NSEventModifierFlags as Mod;
    let root = bruhs_os::temp::tempdir()?;
    let model = crate::chat::terminal(root.path())?;
    dispatch2::DispatchQueue::main().exec_async(|| {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            let draft = draft(&window);
            // SAFETY: This is the fixture's private, empty composer.
            unsafe {
                draft.insertText_replacementRange(
                    &NSString::from_str("keep 🍊"),
                    NSRange::new(0, 0),
                );
            }
            let selection = NSRange::new(5, 2);
            draft.setSelectedRange(selection);
            let terminal =
                |open| check_header(&window, "terminal-toggle", "Toggle terminal (⌘J)", open);
            terminal(false);
            shortcut(&window, "j", 38, Mod::Command);
            terminal(true);
            shortcut(&window, "j", 38, Mod::Command);
            terminal(false);
            assert!(window.firstResponder().as_deref() == Some(&*draft));
            press(&window, "terminal-toggle");
            terminal(true);
            let screen = control(&window, "terminal")
                .downcast::<NSTextView>()
                .expect("terminal");
            assert!(
                window.firstResponder().as_deref() == Some(&*screen),
                "terminal focus"
            );
            send_key(&window, "x", 7, Mod::empty());
            send_key(&window, "3", 20, Mod::empty());
            send_key(&window, "🍊", 0, Mod::empty());
            send_key(&window, "\u{f702}", 123, Mod::empty());
            send_key(&window, "c", 8, Mod::Control);
            let selected = NSRange::new(1, 3);
            screen.setSelectedRange(selected);
            window.setContentSize(objc2_foundation::NSSize::new(920., 700.));
            enter(&window);
            assert_eq!(screen.string().to_string(), "x3🍊<left>^<c><enter>");
            assert_eq!(NSTextInputClient::selectedRange(&*screen), selected);
            let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
            // SAFETY: This string constant is exported by AppKit.
            let string = unsafe { objc2_app_kit::NSPasteboardTypeString };
            let types = screen.writablePasteboardTypes();
            // SAFETY: Provide the string immediately with no deferred owner.
            unsafe {
                board.declareTypes_owner(&types, None);
            }
            assert!(
                screen.writeSelectionToPasteboard_types(&board, &types),
                "{types:?}"
            );
            let copied = board
                .stringForType(string)
                .expect("copied terminal selection")
                .to_string();
            board.clearContents();
            assert_eq!(copied, "3🍊");
            press(&window, "terminal-new");
            assert_eq!(screen.string().length(), 0);
            send_key(&window, "y", 16, Mod::empty());
            assert_eq!(screen.string().to_string(), "y");
            press(&window, "terminal-before");
            assert_eq!(screen.string().to_string(), "x3🍊<left>^<c><enter>");
            press(&window, "terminal-hide");
            assert!(window.firstResponder().as_deref() == Some(&*draft));
            assert_eq!(draft.string().to_string(), "keep 🍊");
            assert_eq!(NSTextInputClient::selectedRange(&*draft), selection);
            window.setContentSize(objc2_foundation::NSSize::new(1280., 740.));
            press(&window, "panel-toggle");
            send_key(&window, "s", 1, Mod::empty());
            let docked = control(&window, "terminal")
                .downcast::<NSTextView>()
                .expect("docked terminal");
            assert!(window.firstResponder().as_deref() == Some(&*docked));
            assert_eq!(docked.string().to_string(), "x3🍊<left>^<c><enter>");
            send_key(&window, "z", 6, Mod::empty());
            press(&window, "panel-close");
            assert!(window.firstResponder().as_deref() == Some(&*draft));
            press(&window, "panel-toggle");
            window.setContentSize(objc2_foundation::NSSize::new(750., 740.));
            let overlay = control(&window, "terminal")
                .downcast::<NSTextView>()
                .expect("drawer");
            assert_eq!(overlay.string().to_string(), "x3🍊<left>^<c><enter>z");
            press(&window, "panel-close");
            assert!(window.firstResponder().as_deref() == Some(&*draft));
            assert_eq!(NSTextInputClient::selectedRange(&*draft), selection);
            assert_eq!(draft.string().to_string(), "keep 🍊");
            println!("AppKit side terminal, overlay and focus passed");
            println!("AppKit terminal keys, tabs and draft focus passed");
            window.close();
        })
        .is_err()
        {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

pub(crate) fn commands(folder: std::path::PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let type_text = |text: &str| {
                let view = focus_draft(&window);
                // SAFETY: The range covers the mounted editor’s current UTF-16 string.
                unsafe {
                    view.insertText_replacementRange(
                        &NSString::from_str(text),
                        NSRange::new(0, view.string().length()),
                    )
                };
            };
            let key = |chars, code| send_key(&window, chars, code, NSEventModifierFlags::empty());
            let focused = || assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
            type_text("/");
            focused();
            control(&window, "slash-settings");
            key("\u{f701}", 125);
            focused();
            save_window(&window, &folder.join("commands.png"));
            enter(&window);
            control(&window, "slash-hint");
            save_window(&window, &folder.join("help.png"));
            key("\u{1b}", 53);
            focused();
            assert_eq!(draft(&window).string().length(), 0);
            type_text("/set");
            key("\u{1b}", 53);
            focused();
            assert!(find_control(&window, "slash-settings").is_none());
            assert_eq!(draft(&window).string().to_string(), "/set");
            type_text("/settings");
            enter(&window);
            press(&window, "settings-close");
            focused();
            type_text("/mod");
            press(&window, "slash-model");
            control(&window, "model-query");
            key("\u{1b}", 53);
            focused();
            type_text("/clear");
            enter(&window);
            control(&window, "slash-confirm");
            save_window(&window, &folder.join("clear.png"));
            key("\u{1b}", 53);
            focused();
            assert_eq!(draft(&window).string().to_string(), "/clear");
            println!("AppKit command filtering, selection, dialogs and composer focus passed");
        });
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 740, crate::chat::fixture(false))
}
