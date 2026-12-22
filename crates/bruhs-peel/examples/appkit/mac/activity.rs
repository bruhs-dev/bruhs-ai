use super::*;

pub fn chat() -> std::io::Result<()> {
    let model = crate::chat::fixture(false);
    dispatch2::DispatchQueue::main().exec_async(|| {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            let editor = control(&window, "draft")
                .downcast::<NSTextView>()
                .expect("composer");
            assert!(
                window.firstResponder().as_deref() == Some(&*editor),
                "initial composer focus"
            );
            // SAFETY: The fixture starts empty. Return is a standard text command.
            unsafe {
                editor
                    .insertText_replacementRange(&NSString::from_str("Hi 🍊"), NSRange::new(0, 0));
                NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:));
            }
            assert_eq!(editor.string().length(), 0);
            let interrupt = control(&window, "send")
                .downcast::<NSButton>()
                .expect("interrupt button");
            assert_eq!(interrupt.title().to_string(), "Interrupt");
            let icon = interrupt.image().expect("stop icon").size();
            assert_eq!(icon.height, 12.);
            assert!(icon.width >= icon.height + 9., "missing stop icon inset");
            let table = control(&window, "threads")
                .downcast::<NSTableView>()
                .expect("threads");
            let (_, shelf) = crate::shelves::header(&table, "Working").expect("Working shelf");
            let status = shelf
                .subviews()
                .to_vec()
                .into_iter()
                .find_map(|view| view.downcast::<NSTextField>().ok())
                .expect("Working count");
            assert_eq!(status.stringValue().to_string(), "Working (1)");
            assert!(
                !status.isHidden()
                    && status.sizeThatFits(shelf.frame().size).width
                        <= status.visibleRect().size.width,
                "working status clipped"
            );
        })
        .is_err()
        {
            std::process::exit(1);
        }
        dispatch2::DispatchQueue::main().exec_async(|| {
            if std::panic::catch_unwind(|| {
                let window = test_window();
                check_send(&window, false);
                let text = control(&window, "reply")
                    .downcast::<NSTextView>()
                    .expect("transcript")
                    .string()
                    .to_string();
                assert!(text.starts_with("Hi 🍊\n\nlocal reply\n"), "{text}");
                // SAFETY: The first send left the composer empty.
                unsafe {
                    draft(&window).insertText_replacementRange(
                        &NSString::from_str("Parent 🍊"),
                        NSRange::new(0, 0),
                    );
                }
                let editor = draft(&window);
                let selection = NSRange::new(7, 2);
                editor.setSelectedRange(selection);
                let has_card = || find_control(&window, "detail-new-side-chat").is_some();
                window.setContentSize(objc2_foundation::NSSize::new(1720., 920.));
                assert!(has_card());
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                assert_eq!(NSTextInputClient::selectedRange(&*editor), selection);
                let frame = editor.convertRect_toView(editor.bounds(), None);
                let action = control(&window, "detail-new-side-chat");
                assert!(
                    action.convertRect_toView(action.bounds(), None).origin.x
                        > frame.origin.x + frame.size.width
                );
                press(&window, "details-toggle");
                assert!(!has_card());
                assert_eq!(frame, editor.convertRect_toView(editor.bounds(), None));
                press(&window, "details-toggle");
                assert!(has_card());
                assert_eq!(NSTextInputClient::selectedRange(&*editor), selection);
                window.setContentSize(objc2_foundation::NSSize::new(1280., 740.));
                assert!(!has_card());
                println!("AppKit inline details, fixed composer and emoji selection passed");
                press(&window, "details-toggle");
                press(&window, "detail-new-side-chat");
                assert_eq!(draft(&window).string().length(), 0);
                assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
                press(&window, "details-toggle");
                press(&window, "detail-parent");
                assert_eq!(draft(&window).string().to_string(), "Parent 🍊");
                assert_eq!(
                    control(&window, "reply")
                        .downcast::<NSTextView>()
                        .expect("parent transcript")
                        .string()
                        .to_string(),
                    text
                );
                press(&window, "details-toggle");
                let children = control(&window, "detail-children")
                    .downcast::<NSTableView>()
                    .expect("side chats");
                assert_eq!(children.numberOfRows(), 1);
                assert!(window.makeFirstResponder(Some(&children)));
                enter(&window);
                assert_eq!(draft(&window).string().length(), 0);
                println!("AppKit side chat, parent draft, transcript and child Return passed");
            })
            .is_err()
            {
                std::process::exit(1);
            }
            println!("AppKit composer focus, Return, streaming and completion passed");
            std::process::exit(0);
        });
    });
    peel::run("Peel checks", 1280, 740, model)
}

pub fn quit_during_save() {
    let window = test_window();
    assert!(window.makeFirstResponder(Some(&draft(&window))));
    for text in ["first", "second 🍊"] {
        // SAFETY: The mounted editor is empty after each successful stash.
        unsafe {
            draft(&window)
                .insertText_replacementRange(&NSString::from_str(text), NSRange::new(0, 0));
        }
        assert!(shortcut(&window, "s", 1, false));
        assert_eq!(draft(&window).string().length(), 0);
    }
    assert!(shortcut(&window, "n", 45, false));
    press(&window, "details-toggle");
    press(&window, "detail-new-side-chat");
    assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
    NSApplication::sharedApplication(MainThreadMarker::new().expect("AppKit main thread"))
        .terminate(None);
}

pub fn activity() {
    let window = test_window();
    let transcript = || {
        let view = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("transcript");
        let text: &NSText = &view;
        text.string().to_string()
    };
    let original = transcript();
    assert!(original.contains("Worked for 1.5s"));
    assert!(!original.contains("Cargo.toml"));
    let document = control(&window, "reply")
        .downcast::<NSTextView>()
        .expect("reply");
    let text: &NSText = &document;
    let selection = NSRange::new(0, 3);
    text.setSelectedRange(selection);
    press(&window, "project-crumb");
    assert_eq!(
        control(&window, "projects")
            .downcast::<NSTableView>()
            .expect("projects")
            .numberOfRows(),
        1
    );
    press(&window, "cancel-project");
    assert_eq!(
        control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("same reply"),
        document
    );
    assert_eq!(text.selectedRange(), selection);
    assert_eq!(transcript(), original);
    press_text(&window, "reply", "Worked for 1.5s, expand activity");
    let summary = transcript();
    assert!(
        summary.contains("Ran ls") && !summary.contains("Cargo.toml"),
        "{summary:?}"
    );
    press_text(&window, "reply", "Ran ls, expand activity");
    let expanded = transcript();
    assert!(
        expanded.contains("Ran ls\n$ ls\n\nCargo.toml"),
        "{expanded:?}"
    );
    press_text(&window, "reply", "Ran ls, collapse activity");
    assert_eq!(transcript(), summary);
    press_text(&window, "reply", "Worked for 1.5s, collapse activity");
    assert_eq!(transcript(), original);
    assert!(window.makeFirstResponder(Some(&draft(&window))));
    // SAFETY: The new conversation's mounted editor is empty.
    unsafe {
        draft(&window).insertText_replacementRange(
            &NSString::from_str("Review 🍊 日本語"),
            NSRange::new(0, 0),
        );
    }
    assert!(shortcut(&window, "s", 1, false));
    assert_eq!(draft(&window).string().length(), 0);
    press(&window, "new");
    assert_eq!(
        control(&window, "command-title")
            .downcast::<NSTextField>()
            .expect("project chooser")
            .stringValue()
            .to_string(),
        "New thread"
    );
    enter(&window);
    press(&window, "stash");
    let prompts = control(&window, "saved-prompts")
        .downcast::<NSTableView>()
        .expect("saved prompts");
    assert_eq!(prompts.numberOfRows(), 1);
    assert_eq!(prompts.selectedRow(), 0);
    enter(&window);
    assert_eq!(draft(&window).string().to_string(), "Review 🍊 日本語");
    press(&window, "stash");
    press(&window, "save-prompt");
    assert_eq!(draft(&window).string().to_string(), "Review 🍊 日本語");
    press(&window, "stash");
    assert_eq!(
        control(&window, "saved-prompts")
            .downcast::<NSTableView>()
            .expect("prompt list")
            .numberOfRows(),
        2
    );
    press(&window, "close-prompts");
    press(&window, "choose");
    let projects = control(&window, "projects")
        .downcast::<NSTableView>()
        .expect("project list");
    assert_eq!(projects.numberOfRows(), 1);
    let field = control(&window, "project-filter")
        .downcast::<NSTextField>()
        .expect("project filter");
    let editor = field
        .currentEditor()
        .expect("project filter focus")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: Deliver a standard Return command to the mounted field editor.
    unsafe { NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:)) };
    let hero = control(&window, "hero")
        .downcast::<NSTextField>()
        .expect("project heading");
    assert_eq!(
        hero.stringValue().to_string(),
        format!("{}bruhs-ai?", bruhs_ui::tokens::CHAT_HERO_PROJECT_PREFIX)
    );
    press(&window, "scope");
    let query = control(&window, "scope-query")
        .downcast::<NSTextField>()
        .expect("scope input");
    let input = query
        .currentEditor()
        .expect("scope focus")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: The newly opened field has no selection or text.
    unsafe {
        input.insertText_replacementRange(&NSString::from_str("bruhs"), NSRange::new(0, 0));
    }
    return_key(&window, NSEventModifierFlags::Shift);
    assert!(
        query.currentEditor().is_some(),
        "Shift-Return should keep filtering projects"
    );
    let results = control(&window, "scope-results")
        .downcast::<NSTableView>()
        .expect("filtered projects");
    assert_eq!(results.numberOfRows(), 1);
    let row = results
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("chosen project");
    let check = row
        .subviews()
        .objectAtIndex(2)
        .downcast::<NSTextField>()
        .expect("selection mark");
    assert_eq!(check.stringValue().to_string(), "✓");
    enter(&window);
    assert_eq!(draft(&window).string().to_string(), "Review 🍊 日本語");
    press(&window, "clear-project");
    let hero = control(&window, "hero")
        .downcast::<NSTextField>()
        .expect("general heading");
    assert_eq!(
        hero.stringValue().to_string(),
        bruhs_ui::tokens::CHAT_HERO_GENERAL
    );
}

pub fn permission(path: Option<std::path::PathBuf>) -> std::io::Result<()> {
    let (model, choices) = crate::chat::reviews();
    schedule_driver(path.is_some(), move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let editor = focus_draft(&window);
            // SAFETY: Insert into the empty fixture composer.
            unsafe {
                editor
                    .insertText_replacementRange(&NSString::from_str("Review"), NSRange::new(0, 0));
            }
            enter(&window);
            let first = control(&window, "permission-approve")
                .downcast::<NSButton>()
                .expect("first approval");
            // SAFETY: Sending the first prompt emptied the composer.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("Draft 🍊"),
                    NSRange::new(0, 0),
                );
            }
            let text: &NSText = &editor;
            let selection = NSRange::new(6, 2);
            text.setSelectedRange(selection);
            assert!(
                control(&window, "permission-approve")
                    .downcast::<NSButton>()
                    .expect("approval button")
                    == first
            );
            let input = control(&window, "permission-input")
                .downcast::<NSTextView>()
                .expect("tool input");
            assert!(input.string().to_string().contains("fixture.txt"));
            if let Some(path) = path {
                save_window(&window, &path);
            }
            let table = control(&window, "threads")
                .downcast::<NSTableView>()
                .expect("threads");
            let selected = table.selectedRow();
            let cell = table
                .viewAtColumn_row_makeIfNecessary(0, selected, true)
                .expect("active thread card");
            let fields = cell.subviews().to_vec();
            let footer = fields
                .iter()
                .filter_map(|child| child.downcast_ref::<NSTextField>())
                .find(|field| field.stringValue().to_string() == "Code: fixture")
                .expect("active model label");
            let visible = footer.visibleRect();
            let bounds = footer.bounds();
            assert!(
                visible.origin.y <= bounds.origin.y + 1.
                    && visible.origin.y + visible.size.height
                        >= bounds.origin.y + bounds.size.height - 1.,
                "The active model label is clipped on the first permission frame"
            );
            press(&window, "permission-deny");
            let second = control(&window, "permission-approve")
                .downcast::<NSButton>()
                .expect("second approval");
            assert!(first != second, "new request reused a pressed button");
            // SAFETY: Retain the old, detached button across the replacement.
            unsafe {
                first.performClick(None);
            }
            assert_eq!(*choices.lock().expect("log"), [("first", false)]);
            press(&window, "permission-approve");
            assert_eq!(
                *choices.lock().expect("log"),
                [("first", false), ("second", true)]
            );
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            assert_eq!(editor.string().to_string(), "Draft 🍊");
            assert_eq!(text.selectedRange(), selection);
            println!("AppKit approval, denial, stale click, draft and focus passed");
        });
        std::process::exit(i32::from(result.is_err()));
    });
    peel::run("Peel checks", 1280, 900, model)
}
