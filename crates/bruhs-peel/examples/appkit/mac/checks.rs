use super::*;

fn check_hint(editor: &NSTextView, hidden: bool) {
    let inset = editor.textContainerOrigin();
    assert_eq!(
        inset.y + 1.,
        f64::from(bruhs_ui::tokens::CHAT_COMPOSER_INPUT_INSET),
        "composer line box inset including the ring"
    );
    let scroll = editor.enclosingScrollView().expect("composer scroll");
    // SAFETY: The visible editor and its parent are mounted on the main thread.
    let surface = unsafe { scroll.superview() }.expect("composer surface");
    assert_eq!(scroll.frame(), surface.bounds());
    assert!(scroll.frame().size.width > 0.);
    let layer = surface.layer().expect("layer-backed composer");
    assert_eq!(layer.cornerRadius(), 15.);
    assert!(layer.masksToBounds());
    assert_eq!(layer.borderWidth(), 0., "no seam above the composer footer");
    let hint = editor
        .subviews()
        .to_vec()
        .into_iter()
        .find_map(|v| v.downcast::<NSTextField>().ok())
        .expect("composer hint");
    assert_eq!(
        hint.stringValue().to_string(),
        bruhs_models::logic::commands::COMPOSER_PLACEHOLDER
    );
    assert_eq!(hint.isHidden(), hidden);
    for (font, marked) in [
        (editor.font(), NSTextInputClient::hasMarkedText(editor)),
        (hint.font(), false),
    ] {
        let font = font.expect("composer font");
        assert_eq!(
            font.pointSize(),
            f64::from(bruhs_ui::tokens::APP_INPUT_TEXT_SIZE_PX)
        );
        if !marked {
            assert_eq!(
                font.familyName().expect("font family").to_string(),
                bruhs_ui::tokens::CODE_FONT_FAMILY
            );
        }
    }
    assert_eq!(
        hint.frame().origin.y + 1.,
        16.,
        "composer placeholder inset including ring"
    );
    if !hidden {
        assert!(hint.frame().size.width > 0.);
        assert!(
            hint.hitTest(hint.frame().origin).is_none(),
            "clicks reach the editor"
        );
        assert_eq!(editor.string().length(), 0);
    }
}

fn check_rename(window: &NSWindow, table: &NSTableView) {
    let title = || {
        table
            .viewAtColumn_row_makeIfNecessary(0, 1, true)
            .expect("second cell")
            .subviews()
            .objectAtIndex(0)
            .downcast::<NSTextField>()
            .expect("second title")
            .stringValue()
            .to_string()
    };
    let original = title();
    let composer = draft(window);
    let old = composer.string().to_string();
    let active = control(window, "title")
        .downcast::<NSTextField>()
        .expect("active title");
    let active_title = active.stringValue();
    for (index, text) in ["Discard", "  Café 日本語 🍊  ", "Blur 🍊"]
        .iter()
        .enumerate()
    {
        let before = title();
        if index == 1 {
            send_key(window, "\u{f705}", 120, NSEventModifierFlags::Function);
        } else {
            let menu = table
                .menuForEvent(&secondary_click(window, table, 1))
                .expect("thread menu");
            let pos = menu.indexOfItemWithTitle(&NSString::from_str("Rename"));
            assert!(pos >= 0);
            menu.performActionForItemAtIndex(pos);
        }
        let field = table
            .subviews()
            .to_vec()
            .into_iter()
            .flat_map(|view| view.subviews().to_vec())
            .find_map(|view| view.downcast::<NSTextField>().ok())
            .expect("inline title field");
        let row = table.rectOfRow(1);
        let frame = field.convertRect_toView(field.bounds(), Some(table));
        assert_eq!(table.rowAtPoint(frame.origin), 1);
        assert!(frame.origin.y + frame.size.height < row.origin.y + row.size.height);
        let editor = field
            .currentEditor()
            .expect("focused title field")
            .downcast::<NSTextView>()
            .expect("title editor");
        assert_eq!(editor.string().to_string(), before);
        let selection = NSTextInputClient::selectedRange(&*editor);
        assert_eq!(selection, NSRange::new(0, before.encode_utf16().count()));
        // SAFETY: Replace the field editor's current UTF-16 selection
        // and send only standard field commands on the AppKit thread.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str(text), selection);
            match index {
                0 => NSTextInputClient::doCommandBySelector(&*editor, sel!(cancelOperation:)),
                1 => NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:)),
                _ => assert!(window.makeFirstResponder(Some(&composer))),
            }
        }
        if index < 2 {
            assert_eq!(table.selectedRow(), 1);
            assert!(window.firstResponder().as_deref() == Some(table));
        } else {
            assert!(window.firstResponder().as_deref() == Some(&*composer));
        }
        assert_eq!(
            title(),
            if index == 0 {
                original.as_str()
            } else {
                text.trim()
            }
        );
        assert_eq!(active.stringValue(), active_title);
        assert_eq!(draft(window), composer);
        assert_eq!(composer.string().to_string(), old);
    }
    let point = secondary_click(window, table, 0).locationInWindow();
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDown, point, NSEventModifierFlags::empty(), 0.,
        window.windowNumber(), None, 1, 2, 1.,
    ).expect("double click");
    table.mouseDown(&event);
    let field = window
        .firstResponder()
        .expect("focused editor")
        .downcast::<NSTextView>()
        .expect("double-click editor");
    assert_eq!(field.string(), active_title);
    // SAFETY: Standard field editor command on this test window.
    unsafe { NSTextInputClient::doCommandBySelector(&*field, sel!(cancelOperation:)) };
    assert_eq!(table.selectedRow(), 0);
    println!("AppKit double-click opened the active row editor");
    println!("AppKit inline Rename selected Unicode title, cancelled, used F2, committed on Return and blur and preserved active draft");
}

const PROJECT_MARK: usize = 5;
const PIN_MARK: usize = PROJECT_MARK + 1;

fn check_thread_drag(window: &NSWindow, table: &NSTableView) {
    let title = |row| {
        table
            .viewAtColumn_row_makeIfNecessary(0, row, true)
            .expect("pinned row")
            .subviews()
            .objectAtIndex(0)
            .downcast::<NSTextField>()
            .expect("thread title")
            .stringValue()
    };
    let first = title(1);
    let second = title(2);
    assert_ne!(first, second);
    let mouse = |kind, row| {
        let point = secondary_click(window, table, row).locationInWindow();
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0.,
            window.windowNumber(), None, 1, 1, 1.,
        ).expect("drag event")
    };
    for (one, two) in [(&second, &first), (&first, &second)] {
        table.mouseDown(&mouse(NSEventType::LeftMouseDown, 2));
        table.mouseDragged(&mouse(NSEventType::LeftMouseDragged, 1));
        table.mouseUp(&mouse(NSEventType::LeftMouseUp, 1));
        window.displayIfNeeded();
        assert_eq!(&title(1), one);
        assert_eq!(&title(2), two);
        assert_eq!(table.selectedRow(), 0);
    }
    println!("AppKit pinned thread drag and restore passed");
}

fn check_row_reuse(window: &NSWindow, table: &NSTableView) {
    let field = control(window, "filter")
        .downcast::<NSTextField>()
        .expect("filter");
    let search = |query: &str, count| {
        crate::native::search(&field, query);
        window.displayIfNeeded();
        assert_eq!(table.numberOfRows(), count);
    };
    let visible = || {
        let rows = table.rowsInRect(table.visibleRect());
        assert_eq!(rows.location, 0);
        (0..isize::try_from(rows.length).expect("visible count"))
            .map(|i| {
                let cell = table
                    .viewAtColumn_row_makeIfNecessary(0, i, true)
                    .expect("visible row");
                let fields = cell.subviews();
                let title = fields
                    .objectAtIndex(0)
                    .downcast::<NSTextField>()
                    .expect("title");
                let badge = fields.objectAtIndex(PIN_MARK);
                (title, badge)
            })
            .collect::<Vec<_>>()
    };
    window.displayIfNeeded();
    let unfiltered = table.numberOfRows();
    let before = visible();
    assert!(before.len() >= 4);
    let titles: Vec<_> = before
        .iter()
        .map(|(field, _)| field.stringValue().to_string())
        .collect();
    let strings: Vec<_> = before
        .iter()
        .map(|(field, _)| field.stringValue())
        .collect();
    assert!(
        strings
            .iter()
            .zip(&before)
            .all(|(s, (field, _))| std::ptr::eq(&**s, &*field.stringValue())),
        "getter copied the string"
    );
    let column = table.tableColumns().objectAtIndex(0);
    let width = column.width();
    let title_width = before[0].0.frame().size.width;
    let badge_x = before[0].1.frame().origin.x;
    for delta in [12., 0.] {
        column.setWidth(width - delta);
        window.displayIfNeeded();
        let after = visible();
        assert!(
            std::ptr::eq(&*strings[0], &*after[0].0.stringValue()),
            "resizing an unchanged row reassigned its title"
        );
        let shift = width - column.width();
        assert!(delta == 0. || shift > 0.);
        assert!((title_width - after[0].0.frame().size.width - shift).abs() < 1.);
        assert!((badge_x - after[0].1.frame().origin.x - shift).abs() < 1.);
    }
    for expected in [386, 514] {
        let settled = table
            .viewAtColumn_row_makeIfNecessary(0, 385, true)
            .expect("settled shelf");
        assert!(settled
            .accessibilityLabel()
            .expect("shelf name")
            .to_string()
            .starts_with("Settled ("));
        assert!(settled.accessibilityPerformPress());
        window.displayIfNeeded();
        assert_eq!(table.numberOfRows(), expected);
        let after = visible();
        assert_eq!(after.len(), before.len());
        for (i, (field, _)) in after.iter().enumerate() {
            assert_eq!(field.stringValue().to_string(), titles[i]);
            assert!(
                std::ptr::eq(&*strings[i], &*field.stringValue()),
                "unchanged title at row {i} was reassigned"
            );
            assert!(
                std::ptr::eq(&*before[i].0, &**field),
                "unchanged title at row {i} was replaced"
            );
        }
    }
    let mut recycled = 0;
    for _ in 0..6 {
        search("Saved thread 511:", 1);
        let hit = visible();
        assert_eq!(
            hit[0].0.stringValue().to_string(),
            "Saved thread 511: café 👩🏽‍💻"
        );
        assert!(hit[0].1.isHidden() && !hit[0].1.isAccessibilityElement());
        assert_eq!(table.selectedRow(), -1);
        search("No fixture matches this", 0);
        search("", unfiltered);
        let restored = visible();
        assert_eq!(table.selectedRow(), 0);
        assert_eq!(restored.len(), before.len());
        let mut reused = 0;
        for ((field, badge), title) in restored.iter().zip(&titles) {
            assert_eq!(field.stringValue().to_string(), *title);
            assert!(badge.isAccessibilityElement() && !badge.isHidden());
            assert_eq!(
                badge.accessibilityLabel().expect("pin").to_string(),
                "Pinned"
            );
            if before.iter().any(|(old, _)| std::ptr::eq(&**old, &**field)) {
                reused += 1;
            }
        }
        recycled += reused;
        assert!(
            reused + 1 >= before.len(),
            "only {reused}/{} visible labels survived filtering",
            before.len()
        );
    }
    println!("AppKit recycled {recycled} visible labels across six filters with current titles, selection and accessible badges");
}

pub fn check() {
    let window = test_window();
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("sidebar table");
    assert_eq!(table.numberOfRows(), 514);
    let provider = control(&window, "model")
        .downcast::<NSButton>()
        .expect("model picker button");
    let logo = provider.image().expect("provider mark");
    assert!(!logo.isTemplate(), "provider colors were lost");
    assert_eq!(logo.size().height, 12.);
    assert_eq!(logo.size().width, 10. + 12. + 4.);
    for (id, name) in [
        ("palette", "Command palette"),
        ("scope", "Filter threads by project"),
        ("toggle", "Hide sidebar"),
        ("new", "New thread"),
        ("stash", "Saved prompts (0)"),
        ("details-toggle", "Thread details"),
        ("previous", "Previous thread"),
        ("next", "Next thread"),
    ] {
        let button = control(&window, id)
            .downcast::<NSButton>()
            .expect("toolbar button");
        assert!(button.image().is_some());
        assert!(button.title().is_empty(), "toolbar text overlaps {id}");
        assert_eq!(button.toolTip().expect("tooltip").to_string(), name);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*button)
                .expect("label")
                .to_string(),
            name
        );
    }
    let row = table
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("visible thread view");
    let fields = row.subviews().to_vec();
    assert_eq!(fields.len(), 9);
    assert!(fields[PIN_MARK + 2].isHidden());
    assert!(!fields[3].isHidden());
    let model = fields[3].downcast_ref::<NSTextField>().expect("model");
    assert_eq!(model.stringValue().to_string(), "Sonnet 4.6");
    assert!(model.frame().origin.y + model.frame().size.height <= fields[1].frame().origin.y);
    assert!(fields[PIN_MARK + 1].isAccessibilityElement());
    assert_eq!(
        fields[PIN_MARK + 1]
            .accessibilityLabel()
            .expect("model provider")
            .to_string(),
        "Claude"
    );
    for image in &fields[PROJECT_MARK..=PIN_MARK + 1] {
        let image = image.downcast_ref::<NSImageView>().expect("row image");
        assert!(image.image().is_some() && !image.isHidden());
    }
    assert_eq!(
        fields[PIN_MARK]
            .accessibilityLabel()
            .expect("pin status")
            .to_string(),
        "Pinned"
    );
    assert!(!fields[PROJECT_MARK].isAccessibilityElement());
    let title = fields[0]
        .downcast_ref::<NSTextField>()
        .expect("title field");
    let detail = fields[1]
        .downcast_ref::<NSTextField>()
        .expect("project field");
    assert_eq!(
        title.font().expect("title font").fontName().to_string(),
        "MonaspaceArgon-Regular"
    );
    let age = fields[2].downcast_ref::<NSTextField>().expect("age field");
    assert_eq!(age.stringValue().to_string(), "now");
    assert!(!age.isHidden());
    let edge = row.frame().size.width;
    for field in [&fields[2], &fields[PIN_MARK]] {
        let rect = field.frame();
        assert!(
            edge - rect.origin.x - rect.size.width >= 16.,
            "status must clear the overlay scroller"
        );
    }
    let header = control(&window, "title").frame();
    let toggle = control(&window, "toggle").frame();
    let crumb = control(&window, "project-crumb")
        .downcast::<NSButton>()
        .expect("project breadcrumb");
    assert!(crumb.image().is_some());
    assert!(!crumb.isBordered());
    assert_eq!(crumb.title().to_string(), "Add project");
    assert!(crumb.frame().origin.x + crumb.frame().size.width <= header.origin.x);
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*crumb)
            .expect("accessible project control")
            .to_string(),
        "Add project"
    );
    assert_eq!(
        header.origin.y + header.size.height / 2.,
        toggle.origin.y + toggle.size.height / 2.
    );
    assert!(age.frame().origin.x >= title.frame().origin.x + title.frame().size.width);
    assert_eq!(title.maximumNumberOfLines(), 1);
    assert_eq!(detail.maximumNumberOfLines(), 1);
    assert_eq!(detail.stringValue().to_string(), "No project");
    assert!(title.frame().origin.y >= detail.frame().origin.y + detail.frame().size.height);
    assert_eq!(table.rowHeight() + table.intercellSpacing().height, 70.);
    check_row_reuse(&window, &table);
    let unpinned = table
        .viewAtColumn_row_makeIfNecessary(0, 128, true)
        .expect("unpinned thread");
    let inactive = unpinned.subviews().objectAtIndex(PIN_MARK);
    assert!(inactive.isHidden() && !inactive.isAccessibilityElement());
    let reply = control(&window, "reply")
        .downcast::<NSTextView>()
        .expect("reply text view");
    let content = reply.string();
    let index = content
        .to_string()
        .find("Markdown")
        .expect("rich text sample");
    let start = peel::edit::to_utf16(&content.to_string(), index);
    reply.setSelectedRange(NSRange::new(start, 8));
    let text: &NSText = &reply;
    assert_eq!(text.selectedRange(), NSRange::new(start, 8));

    let editor = focus_draft(&window);
    check_hint(&editor, false);
    // SAFETY: Each string and range refers to the current native draft. The
    // selector is a standard NSTextInputClient command with no extra data.
    unsafe {
        editor.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("に"),
            NSRange::new(1, 0),
            NSRange::new(0, 0),
        );
        assert!(NSTextInputClient::hasMarkedText(&*editor));
        shortcut(&window, "2", 19, false);
        assert!(NSTextInputClient::hasMarkedText(&*editor));
        assert_eq!(table.selectedRow(), 0);
        check_hint(&editor, true);
        editor.insertText_replacementRange(&NSString::from_str("日本"), NSRange::new(0, 1));
        assert!(!NSTextInputClient::hasMarkedText(&*editor));
        assert_eq!(editor.string().to_string(), "日本");
        editor.insertText_replacementRange(&NSString::from_str("- café 🍊"), NSRange::new(0, 2));
        NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:));
    }
    assert_eq!(editor.string().to_string(), "- café 🍊\n- ");
    let undo = editor.undoManager().expect("editor undo manager");
    assert!(undo.canUndo());
    undo.undo();
    assert_ne!(editor.string().to_string(), "- café 🍊\n- ");
    undo.redo();
    assert_eq!(editor.string().to_string(), "- café 🍊\n- ");
    press(&window, "next");
    let other = draft(&window);
    assert_eq!(other.string().length(), 0);
    check_hint(&other, false);
    assert!(!other
        .undoManager()
        .expect("other editor undo manager")
        .canUndo());
    press(&window, "previous");
    let restored = draft(&window);
    check_hint(&restored, true);
    assert_eq!(restored.string().to_string(), "- café 🍊\n- ");
    let restored_text: &NSText = &restored;
    let selection = restored_text.selectedRange();
    assert!(window.makeFirstResponder(Some(&restored)));
    let search_for = |text: &str| {
        assert!(shortcut(&window, "m", 46, true));
        let search = control(&window, "model-query")
            .downcast::<NSTextField>()
            .expect("model search");
        let field = search
            .currentEditor()
            .expect("model search focus")
            .downcast::<NSTextView>()
            .expect("editor");
        // SAFETY: Type into our empty field editor on the AppKit main thread.
        unsafe {
            field.insertText_replacementRange(&NSString::from_str(text), NSRange::new(0, 0));
        }
        search
    };
    search_for("openai 5.4");
    enter(&window);
    let options = control(&window, "model-options")
        .downcast::<NSTableView>()
        .expect("model options");
    assert!(
        window.firstResponder().as_deref() == Some(&*options),
        "effort focus"
    );
    assert_eq!(options.selectedRow(), 0);
    let arrow = NSString::from_str("\u{f701}");
    let down=NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown, objc2_foundation::NSPoint::new(0.,0.), NSEventModifierFlags::Function,
        0.,window.windowNumber(),None,&arrow,&arrow,false,125).expect("down arrow");
    window.sendEvent(&down);
    assert_eq!(options.selectedRow(), 1);
    enter(&window);
    press(&window, "close-model");
    let title = |key| {
        control(&window, key)
            .downcast::<NSButton>()
            .expect("model button")
            .title()
            .to_string()
    };
    let model_button = control(&window, "model")
        .downcast::<NSButton>()
        .expect("model picker button");
    assert!(model_button.image().expect("Codex mark").isTemplate());
    let model_frame = model_button.frame();
    let effort_frame = control(&window, "effort").frame();
    assert!(
        model_frame.size.width == 92.,
        "model spacing {model_frame:?}"
    );
    assert!(
        effort_frame.size.width <= 72.,
        "effort spacing {effort_frame:?}"
    );
    assert!(effort_frame.origin.x >= model_frame.origin.x + model_frame.size.width);
    assert_eq!(title("model"), "GPT-5.4");
    assert_eq!(title("effort"), "Medium");
    assert_eq!(
        model_button.toolTip().expect("model shortcut").to_string(),
        "Change model: GPT-5.4 (⌘⇧M)"
    );
    let search = search_for("5.5");
    assert!(shortcut(&window, "e", 14, true));
    let options = control(&window, "model-options")
        .downcast::<NSTableView>()
        .expect("filtered picker options");
    assert!(window.firstResponder().as_deref() == Some(&*options));
    assert_eq!(options.selectedRow(), 1);
    assert_eq!(search.stringValue().to_string(), "5.5");
    assert!(shortcut(&window, "e", 14, true));
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    assert_eq!(restored_text.selectedRange(), selection);
    assert_eq!(title("model"), "GPT-5.4");
    println!("AppKit model shortcut, filtered effort focus and dismissal passed");
    assert!(shortcut(&window, "e", 14, true));
    assert_eq!(
        control(&window, "model-options")
            .downcast::<NSTableView>()
            .expect("efforts")
            .selectedRow(),
        1
    );
    press(&window, "close-model");
    assert!(
        window.firstResponder().as_deref() == Some(&*restored),
        "composer focus"
    );
    assert_eq!(restored.string().to_string(), "- café 🍊\n- ");
    assert_eq!(restored_text.selectedRange(), selection);
    println!("AppKit model search, keyboard effort, draft, selection and focus passed");
    for expected in [127, 0] {
        assert!(shortcut(&window, "P", 35, true));
        assert_eq!(table.selectedRow(), expected);
        assert_eq!(draft(&window), restored);
        assert_eq!(restored_text.selectedRange(), selection);
        assert!(window.firstResponder().as_deref() == Some(&*restored));
    }
    assert!(shortcut(&window, "P", 35, true));
    assert_eq!(table.selectedRow(), 127);
    press(&window, "undo-shelf");
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(draft(&window), restored);
    assert_eq!(restored_text.selectedRange(), selection);
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    println!("AppKit unpin, repin and undo preserved composer selection and focus");
    crate::shelves::fold(&window, "Settled");
    assert_eq!(table.numberOfRows(), 386);
    let event = secondary_click(&window, &table, 1);
    let menu = table.menuForEvent(&event).expect("thread menu");
    assert_eq!(
        menu.itemAtIndex(0).expect("pin action").title().to_string(),
        "Unpin"
    );
    assert_eq!(
        menu.itemAtIndex(1)
            .expect("settle action")
            .title()
            .to_string(),
        "Settle"
    );
    for _ in 0..2 {
        menu.performActionForItemAtIndex(1);
        assert_eq!(table.numberOfRows(), 385);
        assert_eq!(table.selectedRow(), 0);
        assert_eq!(draft(&window), restored);
        assert_eq!(restored_text.selectedRange(), selection);
        assert!(window.firstResponder().as_deref() == Some(&*restored));
    }
    press(&window, "undo-shelf");
    assert_eq!(table.numberOfRows(), 386);
    crate::shelves::fold(&window, "Snoozed");
    assert_eq!(table.numberOfRows(), 258);
    let menu = table.menuForEvent(&event).expect("thread menu");
    assert_eq!(
        menu.itemAtIndex(2)
            .expect("snooze action")
            .title()
            .to_string(),
        "Snooze"
    );
    menu.performActionForItemAtIndex(2);
    let times = control(&window, "snooze-options")
        .downcast::<NSTableView>()
        .expect("wake times");
    assert_eq!(times.numberOfRows(), 5);
    assert_eq!(times.selectedRow(), 0);
    assert!(window.firstResponder().as_deref() == Some(&*times));
    enter(&window);
    assert_eq!(table.numberOfRows(), 257);
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(draft(&window), restored);
    assert_eq!(restored_text.selectedRange(), selection);
    assert!(window.firstResponder().as_deref() == Some(&*table));
    press(&window, "undo-shelf");
    assert_eq!(table.numberOfRows(), 258);
    table
        .menuForEvent(&event)
        .expect("menu")
        .performActionForItemAtIndex(2);
    for _ in 0..4 {
        window.sendEvent(&down);
    }
    enter(&window);
    press(&window, "snooze-submit");
    assert!(!control(&window, "snooze-error")
        .downcast::<NSTextField>()
        .expect("error")
        .stringValue()
        .is_empty());
    press(&window, "snooze-calendar");
    press(&window, "next-month");
    press(&window, "day-12");
    press(&window, "date-done");
    assert!(control(&window, "snooze-when")
        .downcast::<NSTextField>()
        .expect("date")
        .stringValue()
        .to_string()
        .ends_with("-12T09:00"));
    press(&window, "snooze-submit");
    assert_eq!(table.numberOfRows(), 257);
    press(&window, "undo-shelf");
    assert_eq!(table.numberOfRows(), 258);
    assert_eq!(restored_text.selectedRange(), selection);
    println!("AppKit calendar, empty validation, scheduled day and Undo passed");
    crate::shelves::fold(&window, "Snoozed");
    assert!(window.makeFirstResponder(Some(&restored)));
    println!("AppKit snooze, keyboard activation, inactive row, draft selection and Undo passed");
    crate::shelves::fold(&window, "Settled");
    assert_eq!(table.numberOfRows(), 514);
    println!("AppKit context menu settled a different row, ignored stale action and restored it");
    assert!(shortcut(&window, "k", 40, false));
    let query = control(&window, "command-query")
        .downcast::<NSTextField>()
        .expect("palette search");
    let field = query
        .currentEditor()
        .expect("palette focus")
        .downcast::<NSTextView>()
        .expect("field editor");
    // SAFETY: Empty field, standard cancel command on the AppKit main thread.
    unsafe {
        field
            .insertText_replacementRange(&NSString::from_str("toggle sidebar"), NSRange::new(0, 0));
        assert_eq!(
            control(&window, "command-results")
                .downcast::<NSTableView>()
                .expect("matches")
                .numberOfRows(),
            1
        );
        NSTextInputClient::doCommandBySelector(&*field, sel!(cancelOperation:));
    }
    assert_eq!(draft(&window), restored);
    assert_eq!(restored_text.selectedRange(), selection);
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    press(&window, "palette");
    assert!(shortcut(&window, "k", 40, false));
    assert_eq!(draft(&window).string().to_string(), "- café 🍊\n- ");
    assert!(shortcut(&window, "2", 19, false));
    assert_eq!(table.selectedRow(), 1);
    assert_eq!(draft(&window).string().length(), 0);
    assert!(shortcut(&window, "{", 33, true));
    assert_eq!(table.selectedRow(), 0);
    assert_eq!(draft(&window).string().to_string(), "- café 🍊\n- ");
    check_rename(&window, &table);
    check_thread_drag(&window, &table);
    assert!(shortcut(&window, "N", 45, true));
    assert_eq!(table.numberOfRows(), 515);
    press(&window, "new");
    assert_eq!(table.numberOfRows(), 516);
    assert_eq!(table.selectedRow(), 128);
    check_hint(&draft(&window), false);
    assert!(control(&window, "hero").downcast::<NSTextField>().is_ok());
}
