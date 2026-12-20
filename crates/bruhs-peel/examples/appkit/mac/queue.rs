use super::*;

pub fn timed_wake() -> std::io::Result<()> {
    use dispatch2::{DispatchQueue, DispatchTime};
    use std::time::Duration;

    let dir = bruhs_os::temp::tempdir()?;
    let path = dir.path().join("fixture.json");
    let until = bruhs_models::EpochMs::now().as_millis() + 2000;
    let data = serde_json::json!({"idle_settle_days":0, "threads":[
        {"id":"active", "title":"Current", "project_name":"", "messages":[]},
        {"id":"other", "title":"Wake", "project_name":"", "messages":[],
         "pinned":true, "snoozed_until_ms":until}
    ]});
    std::fs::write(&path, serde_json::to_vec(&data)?)?;
    let model = bruhs_peel::open_snapshot(&path)?;
    drop(dir);
    let check = |after: bool| {
        let window = test_window();
        let rows = control(&window, "threads")
            .downcast::<NSTableView>()
            .expect("list");
        let editor = draft(&window);
        if !after {
            assert!(window.makeFirstResponder(Some(&editor)));
            // SAFETY: The main thread owns this new empty fixture editor.
            unsafe {
                editor
                    .insertText_replacementRange(&NSString::from_str("keep 🍊"), NSRange::new(0, 0))
            };
            let text: &NSText = &editor;
            text.setSelectedRange(NSRange::new(5, 2));
        }
        assert_eq!(rows.numberOfRows(), if after { 2 } else { 1 });
        assert_eq!(rows.selectedRow(), isize::from(after));
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        let text: &NSText = &editor;
        assert_eq!(text.selectedRange(), NSRange::new(5, 2));
        assert_eq!(text.string().to_string(), "keep 🍊");
    };
    DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(||check(false)).is_err(){std::process::exit(1);}
        DispatchQueue::main().after(DispatchTime::try_from(Duration::from_secs(3)).expect("delay"),move || {
            if std::panic::catch_unwind(||check(true)).is_err(){std::process::exit(1);}
            println!("AppKit saved snooze woke without input and retained selected thread, draft, selection and focus");
            std::process::exit(0);
        }).expect("check after wake");
    });
    peel::run("Peel checks", 1280, 740, model)
}

pub fn queue(folder: Option<std::path::PathBuf>) -> std::io::Result<()> {
    use bruhs_peel::chat::{desktop, Event, Turn};
    struct Pending;
    impl Turn for Pending {
        fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<Event> {
            std::task::Poll::Pending
        }
    }
    let model = desktop("Fixture".into(), "codex/fixture".into(), |request| {
        assert_eq!(request.prompt, "running");
        Box::new(Pending)
    });
    dispatch2::DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            let type_text = |text: &str| {
                let view = focus_draft(&window);
                // SAFETY: The entire mounted draft is a valid replacement range.
                unsafe {
                    view.insertText_replacementRange(
                        &NSString::from_str(text),
                        NSRange::new(0, view.string().length()),
                    )
                };
            };
            let check_progress = || {
                let status = control(&window, "working-status");
                assert!(status.isDescendantOf(&control(&window, "reply")));
                assert!(find_control(&window, "notice").is_none());
            };
            for prompt in ["running", "queued 🍊"] {
                type_text(prompt);
                if prompt == "running" {
                    check_send(&window, true);
                } else {
                    check_progress();
                    let button = control(&window, "send")
                        .downcast::<NSButton>()
                        .expect("queue button");
                    assert_eq!(button.title().to_string(), "Queue");
                    assert!(button.image().is_none());
                    assert_eq!(
                        NSAccessibility::accessibilityLabel(&*button)
                            .expect("queue label")
                            .to_string(),
                        "Queue message (Enter). Sends when this turn ends"
                    );
                    let stop = control(&window, "stop")
                        .downcast::<NSButton>()
                        .expect("separate stop");
                    assert_eq!(stop.image().expect("stop icon").size().width, 12.);
                    assert_eq!(
                        NSAccessibility::accessibilityLabel(&*stop)
                            .expect("stop label")
                            .to_string(),
                        "Stop generation"
                    );
                    let rect = |view: &NSView| view.convertRect_toView(view.bounds(), None);
                    assert!(
                        rect(&stop).origin.x + rect(&stop).size.width <= rect(&button).origin.x,
                        "stop overlaps queue"
                    );
                    if let Some(dir) = &folder {
                        std::fs::create_dir_all(dir).expect("capture folder");
                        save_view(
                            &window.contentView().expect("content"),
                            &dir.join("composer-stop.png"),
                        );
                    }
                }
                enter(&window);
                assert_eq!(draft(&window).string().length(), 0);
            }
            type_text("prior draft");
            let queue = || {
                control(&window, "queued")
                    .downcast::<NSTableView>()
                    .expect("queue")
            };
            let capture = |name: &str| {
                if let Some(dir) = &folder {
                    save_view(&window.contentView().expect("content"), &dir.join(name));
                }
            };
            capture("composer-ready.png");
            let open = || {
                let list = queue();
                assert_eq!(list.numberOfRows(), 1);
                assert_eq!(list.selectedRow(), -1, "no edit is active");
                assert!(window.makeFirstResponder(Some(&list)));
                enter(&window);
                assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
                assert_eq!(queue().selectedRow(), 0);
            };
            open();
            assert_eq!(draft(&window).string().to_string(), "queued 🍊");
            check_progress();
            let save = control(&window, "queue-save")
                .downcast::<NSButton>()
                .expect("banner save");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*save)
                    .expect("save label")
                    .to_string(),
                "Save queued message"
            );
            capture("composer-edit.png");
            type_text("edited 🍊");
            enter(&window);
            assert_eq!(draft(&window).string().to_string(), "prior draft");
            open();
            assert_eq!(draft(&window).string().to_string(), "edited 🍊");
            press(&window, "queue-cancel");
            assert_eq!(draft(&window).string().to_string(), "prior draft");
            fn row_button(view: Retained<NSView>, key: &str) -> Option<Retained<NSButton>> {
                if let Some(button) = view.downcast_ref::<NSButton>() {
                    if button.identifier().is_some_and(|id| id.to_string() == key) {
                        return Some(objc2::Message::retain(button));
                    }
                }
                view.subviews()
                    .to_vec()
                    .into_iter()
                    .find_map(|child| row_button(child, key))
            }
            assert_eq!(queue().selectedRow(), -1);
            let remove =
                row_button(control(&window, "queued"), "queued-remove").expect("row remove button");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*remove)
                    .expect("remove label")
                    .to_string(),
                "Remove queued message edited 🍊"
            );
            // SAFETY: The sender is optional and this button belongs to our test window.
            unsafe { remove.performClick(None) };
            assert!(find_control(&window, "queued").is_none(), "the row is gone");
            assert_eq!(draft(&window).string().to_string(), "prior draft");
            enter(&window);
            type_text("second message");
            enter(&window);
            check_progress();
            let list = queue();
            assert_eq!(list.numberOfRows(), 2);
            assert_eq!(list.selectedRow(), -1);
            assert!(window.makeFirstResponder(Some(&list)));
            for index in [0, 1] {
                send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
                assert_eq!(list.selectedRow(), index);
            }
            enter(&window);
            assert_eq!(draft(&window).string().to_string(), "second message");
            let earlier = row_button(control(&window, "queued"), "queued-earlier")
                .expect("move second prompt earlier");
            // SAFETY: The queue and its row control are mounted on the main thread.
            unsafe { earlier.performClick(None) };
            assert_eq!(queue().selectedRow(), 0);
            assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
            assert_eq!(draft(&window).string().to_string(), "second message");
            capture("composer-reordered.png");
            press(&window, "queue-cancel");
            assert_eq!(queue().selectedRow(), -1);
            let first = queue()
                .rowViewAtRow_makeIfNecessary(0, true)
                .expect("first row");
            let remove = row_button(Retained::into_super(first), "queued-remove")
                .expect("remove first prompt");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*remove)
                    .expect("first prompt label")
                    .to_string(),
                "Remove queued message second message"
            );
            // SAFETY: The remove button still belongs to the first mounted row.
            unsafe { remove.performClick(None) };
            assert_eq!(queue().numberOfRows(), 1);
            assert_eq!(queue().selectedRow(), -1);
            press(&window, "send");
            assert!(find_control(&window, "working-status").is_none());
            assert_eq!(
                control(&window, "notice")
                    .downcast::<NSTextField>()
                    .expect("paused queue")
                    .stringValue()
                    .to_string(),
                "Queue paused, 1 queued"
            );
            assert_eq!(
                control(&window, "send")
                    .downcast::<NSButton>()
                    .expect("resume button")
                    .title()
                    .to_string(),
                "Resume"
            );
            assert_eq!(queue().selectedRow(), -1);
            capture("composer-paused.png");
        })
        .is_err()
        {
            std::process::exit(1);
        }
        println!("AppKit queue, Return, edit, row remove and draft recovery passed");
        std::process::exit(0);
    });
    peel::run("Peel checks", 1280, 740, model)
}
