use super::*;
use objc2_app_kit::{NSAccessibility, NSButton, NSPasteboard, NSPasteboardTypeString};

fn code() -> String {
    format!(
        "let fruit = [{}\"🍊\"];\n    println!(\"{{fruit:?}}\");",
        "\"pandan\", ".repeat(18)
    )
}

const JS: &str = r#"const path = `/users/${id.toString()}`;
const issue = /bug-[0-9]+/i.test(label);"#;

fn check_expression(view: &NSTextView, value: &str) {
    assert!(value.contains(JS));
    let color = |needle: &str| {
        let index = value[..value.find(needle).expect("JS token")]
            .encode_utf16()
            .count();
        // SAFETY: The UTF-16 index is inside the attached document and the attribute key is an AppKit constant.
        unsafe {
            view.textStorage()
                .expect("reply storage")
                .attribute_atIndex_effectiveRange(
                    objc2_app_kit::NSForegroundColorAttributeName,
                    index,
                    std::ptr::null_mut(),
                )
                .expect("token color")
                .downcast::<objc2_app_kit::NSColor>()
                .expect("foreground")
        }
    };
    assert_ne!(color("/users/"), color("toString"));
    assert_eq!(color("test(label)"), color("toString"));
    assert_eq!(color("/users/"), color("0-9"));
    assert_ne!(color("0-9"), color("42, 42"));
}

fn step(index: usize) {
    let window = test_window();
    let code = code();
    if index == 0 {
        let editor = control(&window, "draft")
            .downcast::<NSTextView>()
            .expect("composer");
        // SAFETY: This empty composer and the standard insert selector belong to our synthetic window.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str("Explain"), NSRange::new(0, 0));
            NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:));
        }
        let before = "Before.\n\n".repeat(20);
        let items = "42, ".repeat(52);
        send(Event::Text(format!(
            "{before}First example\n\n```rust\n{code}\n```\n\nSecond example\n\n```js\n{JS}\nconst fruits = [{items}]"
        )));
        return;
    }
    let view = control(&window, "reply")
        .downcast::<NSTextView>()
        .expect("reply");
    let content = window.contentView().expect("content");
    content.displayIfNeeded();
    let scroll = view.enclosingScrollView().expect("transcript viewport");
    let vertical = crate::scrollbars::track(&scroll, "peel-scroll-y");
    let frame = vertical.convertRect_toView(vertical.bounds(), Some(&content));
    assert!(!vertical.isHidden());
    assert_eq!(
        frame.origin.x + frame.size.width,
        content.bounds().size.width
    );
    let value = view.string().to_string();
    let start = value[..value.find(&code).expect("unmodified code")]
        .encode_utf16()
        .count();
    let point = |at| {
        // SAFETY: The synthetic source contains this character, and this view owns both text objects.
        unsafe {
            let layout = view.layoutManager().expect("manager");
            let container = view.textContainer().expect("container");
            let rect = layout.boundingRectForGlyphRange_inTextContainer(
                NSRange::new(layout.glyphIndexForCharacterAtIndex(at), 1),
                &container,
            );
            let origin = view.textContainerOrigin();
            NSPoint::new(origin.x + rect.origin.x, origin.y + rect.origin.y)
        }
    };
    let first = || point(start);
    let last = || {
        point(
            start
                + code
                    .lines()
                    .next()
                    .expect("first line")
                    .encode_utf16()
                    .count()
                - 2,
        )
    };
    let selection = NSRange::new(start + 4, 5);
    if index == 1 {
        assert!(window.makeFirstResponder(Some(&view)));
        view.setSelectedRange(selection);
        view.scrollRangeToVisible(selection);
        view.scrollPoint(NSPoint::new(0., first().y - 380.));
        content.displayIfNeeded();
    }
    let capture = |name: &str| {
        content.displayIfNeeded();
        if let Some(folder) = std::env::var_os("PEEL_REPLY_CAPTURE") {
            crate::mac::save_window(
                &window,
                &std::path::PathBuf::from(folder).join(format!("{name}.png")),
            );
        }
    };
    let check_at = |offset: f64| {
        check_expression(&view, &value);
        assert_eq!(view.selectedRange(), selection);
        assert!(window.firstResponder().as_deref() == Some(&*view));
        assert!(
            (first().y - view.visibleRect().origin.y - offset).abs() < 2.,
            "anchor changed at {index} {:?} {:?}",
            first(),
            view.visibleRect()
        );
        assert_eq!(view.string().to_string(), value);
    };
    let button = |id| control(&window, id).downcast::<NSButton>().expect("button");
    if index <= 2 {
        let label = |id| {
            button(id)
                .accessibilityLabel()
                .expect("snippet action label")
                .to_string()
        };
        assert_eq!(label("copy-snippet-0"), "Copy Rust code");
        assert_eq!(label("copy-snippet-1"), "Copy JavaScript code so far");
        if index == 1 {
            button("copy-snippet-1").setTag(31);
            button("wrap-snippet-1").setTag(32);
            capture("partial");
        } else {
            assert_eq!(
                button("copy-snippet-1").tag(),
                31,
                "streaming replaced Copy"
            );
            assert_eq!(
                button("wrap-snippet-1").tag(),
                32,
                "streaming replaced Wrap"
            );
        }
        let board = NSPasteboard::pasteboardWithUniqueName();
        let copy = button("copy-snippet-1");
        // SAFETY: The synthetic button accepts a private pasteboard and the standard click selector.
        unsafe {
            let _: () = objc2::msg_send![&copy,peelUseTestBoard:&*board];
            copy.performClick(None);
            assert_eq!(
                board
                    .stringForType(NSPasteboardTypeString)
                    .expect("partial JavaScript on private pasteboard")
                    .to_string(),
                format!(
                    "{JS}\nconst fruits = [{}]{}",
                    "42, ".repeat(52),
                    if index == 1 { "" } else { ";" }
                )
            );
        }
        assert_eq!(label("copy-snippet-1"), "Copied JavaScript code so far");
        board.clearContents();
        check_at(380.);
        send(Event::Text(if index == 1 { ";" } else { "\n```" }.into()));
        return;
    }

    assert_eq!(
        button("copy-snippet-1")
            .accessibilityLabel()
            .expect("finished JavaScript action label")
            .to_string(),
        "Copy JavaScript code"
    );
    let index = index - 1;
    if index == 2 {
        assert_eq!(
            button("copy-snippet-1").tag(),
            31,
            "closing the fence replaced Copy"
        );
        assert_eq!(
            button("wrap-snippet-1").tag(),
            32,
            "closing the fence replaced Wrap"
        );
        check_at(380.);
        capture("closed");
        send(Event::Text(format!("\n\n{}", "After.\n\n".repeat(20))));
        return;
    }
    if index == 3 {
        check_at(380.);
        view.scrollPoint(NSPoint::new(0., first().y - 80.));
        content.displayIfNeeded();
    }
    let check = || check_at(80.);
    let index = index - 2;
    let action = button("wrap-snippet-0");
    let title = || {
        action
            .accessibilityLabel()
            .expect("action label")
            .to_string()
    };
    let assert_wrapped = || {
        assert_eq!(title(), "Unwrap Rust code");
        assert!(last().y > first().y + 10., "long line did not wrap");
        assert_eq!(button("wrap-snippet-1").title().to_string(), "Wrap");
        check();
    };
    match index {
        1 => {
            capture("initial");
            check();
            assert_eq!(title(), "Wrap Rust code");
            assert_eq!(last().y, first().y, "default should scroll");
            let x = first().x;
            let second = value[..value.find("const fruits").expect("second block")]
                .encode_utf16()
                .count();
            let adjacent = point(second);
            let status_y = || {
                let status = control(&window, "working-status");
                status
                    .convertRect_toView(status.bounds(), Some(&view))
                    .origin
                    .y
            };
            let status_before = status_y();
            let track_id = format!("scroll-snippet-{start}");
            let track = control(&window, &track_id);
            assert!(track.frame().size.width > 200. && !track.isHidden());
            assert!(track.accessibilityPerformIncrement());
            assert!(first().x < x - 20.);
            assert!(track.accessibilityPerformDecrement());
            assert!((first().x - x).abs() < 1.);
            let at = NSPoint::new(x + 22., first().y + 6.);
            // SAFETY: The test selector takes a point in the document and a horizontal distance.
            let moved: bool = unsafe { objc2::msg_send![&view,peelScrollCode:at,by:1500f64] };
            capture("scroll");
            assert!(
                moved && first().x < x - 50.,
                "horizontal scroll missed the block"
            );
            assert_eq!(point(second), adjacent);
            assert!(
                last().x < view.bounds().size.width - view.textContainerInset().width,
                "cannot reach last glyph"
            );
            let controls = button("wrap-snippet-0").frame();
            assert!(
                controls.origin.y < first().y + 10. && last().x + 8. < controls.origin.x,
                "the first line ends under the controls"
            );
            check();
            // SAFETY: This attached button accepts a nil sender.
            unsafe { action.performClick(None) };
            capture("wrapped");
            assert_wrapped();
            assert!(crate::mac::find_control(&window, &track_id).is_none());
            let shift = point(second).y - adjacent.y;
            assert!(
                (status_y() - status_before - shift).abs() < 2.,
                "footer left behind"
            );
            send(Event::Text(
                "More text after the examples.\n\n```py\nprint(42)".into(),
            ));
        }
        2 => {
            assert_wrapped();
            window.setContentSize(NSSize::new(945., 740.));
        }
        3 => {
            assert_wrapped();
            capture("resized");
            send(Event::Done);
        }
        4 => {
            assert_wrapped();
            let board = NSPasteboard::pasteboardWithUniqueName();
            let copy = button("copy-snippet-0");
            // SAFETY: The test selector accepts a private pasteboard and AppKit supplies the string type.
            unsafe {
                let _: () = objc2::msg_send![&copy,peelUseTestBoard:&*board];
                copy.performClick(None);
                assert_eq!(
                    board
                        .stringForType(NSPasteboardTypeString)
                        .expect("contents")
                        .to_string(),
                    code
                );
            }
            board.clearContents();
            // SAFETY: This attached button accepts a nil sender.
            unsafe { action.performClick(None) };
            capture("finished");
            check();
            assert_eq!(last().y, first().y);
            assert_eq!(title(), "Wrap Rust code");
            assert!(control(&window, &format!("scroll-snippet-{start}"))
                .accessibilityPerformIncrement());
            window.setContentSize(NSSize::new(1280., 740.));
        }
        5 => {
            check();
            let track = control(&window, &format!("scroll-snippet-{start}"));
            assert!(track.accessibilityPerformDecrement());
            assert!(first().x > 0.);
            let python = value[..value.find("print(42)").expect("last snippet")]
                .encode_utf16()
                .count();
            view.scrollRangeToVisible(NSRange::new(python, 1));
            view.scrollPoint(NSPoint::new(0., point(python).y - 80.));
            capture("unterminated");
            content.displayIfNeeded();
            assert_eq!(
                button("copy-snippet-2")
                    .accessibilityLabel()
                    .expect("Python copy")
                    .to_string(),
                "Copy Python code",
                "the reply ended without a closing fence"
            );
            println!("AppKit reply wrap passed");
            std::process::exit(0);
        }
        _ => unreachable!(),
    }
}

fn schedule(index: usize) {
    let check = move || {
        if std::panic::catch_unwind(|| step(index)).is_err() {
            std::process::exit(1)
        }
        schedule(index + 1);
    };
    if index == 0 {
        crate::mac::schedule_driver(true, check)
    } else {
        dispatch2::DispatchQueue::main().exec_async(check)
    }
}

pub fn run() -> std::io::Result<()> {
    schedule(0);
    let model = desktop("Fixture".into(), "codex/fixture".into(), |_| {
        Box::new(Reply)
    });
    peel::run("Peel checks", 1280, 740, model)
}
