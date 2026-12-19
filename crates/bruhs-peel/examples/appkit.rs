#[cfg(target_os = "macos")]
#[path = "support/boards.rs"]
mod board_fixture;
#[cfg(target_os = "macos")]
#[path = "appkit/boards.rs"]
mod boards;
#[cfg(target_os = "macos")]
#[path = "support/chat.rs"]
mod chat;
#[cfg(target_os = "macos")]
#[path = "appkit/chrome.rs"]
mod chrome;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/code.rs"]
mod code;
#[cfg(target_os = "macos")]
#[path = "appkit/dock.rs"]
mod dock;
#[cfg(target_os = "macos")]
#[path = "appkit/fields.rs"]
mod fields;
#[cfg(target_os = "macos")]
#[path = "appkit/folders.rs"]
mod folders;
#[cfg(target_os = "macos")]
#[path = "appkit/library.rs"]
mod library;
#[cfg(target_os = "macos")]
#[path = "appkit/mentions.rs"]
mod mentions;
#[cfg(target_os = "macos")]
#[path = "appkit/native.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "appkit/preview.rs"]
mod preview;
#[cfg(target_os = "macos")]
#[path = "appkit/question.rs"]
mod question;
#[cfg(target_os = "macos")]
#[path = "appkit/reader.rs"]
mod reader;
#[cfg(target_os = "macos")]
#[path = "appkit/recovery.rs"]
mod recovery;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/reference.rs"]
mod reference;
#[cfg(target_os = "macos")]
#[path = "appkit/row_actions.rs"]
mod row_actions;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/runtimes.rs"]
mod runtimes;
#[cfg(target_os = "macos")]
#[path = "appkit/scrollbars.rs"]
mod scrollbars;
#[cfg(target_os = "macos")]
#[path = "appkit/sharing.rs"]
mod sharing;
#[cfg(target_os = "macos")]
#[path = "appkit/shelves.rs"]
mod shelves;
#[cfg(target_os = "macos")]
#[path = "appkit/task_scroll.rs"]
mod task_scroll;
#[cfg(target_os = "macos")]
#[path = "appkit/turn_diff.rs"]
mod turn_diff;
#[cfg(target_os = "macos")]
#[path = "appkit/turns.rs"]
mod turns;
#[cfg(target_os = "macos")]
#[path = "appkit/voice.rs"]
mod voice;
#[cfg(all(target_os = "macos", feature = "test-support"))]
#[path = "appkit/workbench.rs"]
mod workbench;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The AppKit checks require macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if let Some(option) = args.next() {
        use reader::Scene;
        match option.to_str() {
            #[cfg(feature = "test-support")]
            Some("--reference-light" | "--reference-dark" | "--drawn-light" | "--drawn-dark") => {
                return reference::run(
                    args.next().expect("capture directory").into(),
                    option == "--reference-light" || option == "--drawn-light",
                    option == "--drawn-light" || option == "--drawn-dark",
                );
            }
            Some("--native-sidebar") => {
                let input = std::path::PathBuf::from(args.next().expect("synthetic workspace"));
                let mut count = || {
                    args.next()
                        .expect("count")
                        .to_string_lossy()
                        .parse()
                        .expect("integer")
                };
                return native::run(&input, count(), count());
            }
            Some("--mentions") => return mentions::run(args.next().map(Into::into)),
            Some("--scrollbars") => {
                return scrollbars::run(args.next().expect("capture directory").into())
            }
            Some("--commands") => {
                return mac::commands(args.next().expect("capture directory").into())
            }
            Some("--chrome") => {
                return chrome::run(
                    args.next().expect("capture directory").into(),
                    args.next().is_some_and(|s| s == "--fullscreen"),
                )
            }
            Some("--fields") => return fields::run(args.next().expect("capture directory").into()),
            Some("--dock") => return dock::run(args.next().map(Into::into)),
            Some("--task-scroll") => {
                return task_scroll::run(args.next().expect("capture directory").into())
            }
            Some("--boards") => return boards::run(),
            Some("--preview") => return preview::run(true),
            Some("--preview-window") => return preview::run(false),
            Some("--meeting-history") => return library::run(library::Probe::Meetings),
            Some("--library") => return library::run(library::Probe::Read),
            Some("--library-write") => return library::run(library::Probe::Write),
            Some("--licenses") => return library::run(library::Probe::Licenses),
            Some("--life-write") => return library::run(library::Probe::Life),
            Some("--people-write") => return library::run(library::Probe::People),
            Some("--sharing") => return sharing::run(false),
            Some("--sharing-frontmost") => return sharing::run(true),
            Some("--inbox") => return dock::inbox(),
            Some("--reader") => return reader::run(false, Scene::Standard),
            Some("--follow") => return reader::run(true, Scene::Standard),
            Some("--reader-inline") => return reader::run(false, Scene::Inline),
            Some("--follow-inline") => return reader::run(true, Scene::Inline),
            Some("--reader-edit") => return reader::run(false, Scene::Edit),
            Some("--follow-edit") => return reader::run(true, Scene::Edit),
            _ => {}
        }
        if option == "--folders" {
            return folders::run();
        }
        if option == "--folder-child" {
            return folders::child(args.next().expect("private home").into());
        }
        if option == "--snooze-wake" {
            return mac::timed_wake();
        }
        if option == "--row-actions" {
            return row_actions::run();
        }
        if option == "--shelves" {
            let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
            let workspace = std::path::PathBuf::from(args.next().expect("desktop workspace"));
            return shelves::run(directory, &workspace);
        }
        if option == "--queue" {
            return mac::queue(args.next().map(Into::into));
        }
        if option == "--recover" {
            return recovery::run();
        }
        if option == "--recover-child" {
            return recovery::child(
                args.next().expect("test directory").into(),
                args.next().expect("step").into_string().expect("step name"),
            );
        }
        if option == "--question" {
            return question::run(args.next().map(Into::into));
        }
        if option == "--turn" {
            return turns::run(
                args.next().expect("capture directory").into(),
                args.next()
                    .expect("turn state")
                    .into_string()
                    .expect("state name"),
            );
        }
        if option == "--permission" {
            return mac::permission(args.next().map(Into::into));
        }
        if matches!(
            option.to_str(),
            Some("--setup" | "--files" | "--capture-general" | "--capture-inline")
        ) {
            return mac::setup(
                option == "--files",
                option == "--capture-general" || option == "--capture-inline",
                option == "--capture-inline",
                args.next().map(Into::into),
                args.next().map(Into::into),
            );
        }
        if option == "--capture-conversation" {
            let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
            let snapshot = std::path::PathBuf::from(args.next().expect("conversation workspace"));
            mac::schedule_driver(true, move || mac::conversation(directory, 0));
            return peel::run(
                "Peel checks",
                1280,
                900,
                bruhs_peel::open_snapshot(&snapshot)?,
            );
        }
        if option == "--turn-diff" || option == "--capture-review" {
            return turn_diff::run(option == "--capture-review");
        }
        if option == "--panel" {
            return mac::panel();
        }
        if option == "--terminal" {
            return mac::terminal();
        }
        if option == "--chat" {
            return mac::chat();
        }
        if option == "--save-on-quit" {
            let dir = bruhs_os::temp::tempdir()?;
            let copy = dir.path().join("copy.json");
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg("--quit-child")
                .arg(&copy)
                .status()?;
            assert!(status.success(), "AppKit close failed");
            let data: serde_json::Value = serde_json::from_slice(&std::fs::read(&copy)?)?;
            let prompts = data["saved_prompts"]
                .as_array()
                .expect("saved prompt array");
            assert_eq!(prompts.len(), 2);
            assert_eq!(prompts[0]["text"], "second 🍊");
            assert_eq!(prompts[1]["text"], "first");
            let threads = data["threads"].as_array().expect("saved threads");
            let mut recent = threads.iter().rev();
            let child = recent.next().expect("side chat")["id"]
                .as_str()
                .expect("side chat ID");
            let parent = recent.next().expect("new chat")["id"]
                .as_str()
                .expect("parent ID");
            assert_ne!(child, parent);
            assert_eq!(data["active_thread_id"], child);
            assert_eq!(data["thread_origins"][child]["side_chat"], parent);
            assert!(data["thread_origins"].get(parent).is_none());
            bruhs_peel::open_snapshot(&copy)?;
            println!("AppKit quit saved two prompts, a new chat and its linked side chat");
            return Ok(());
        }
        if option == "--quit-child" {
            let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
            let copy = std::path::PathBuf::from(args.next().expect("new workspace path"));
            let model = bruhs_peel::open_workspace_copy(&fixture, &copy)?;
            dispatch2::DispatchQueue::main().exec_async(|| {
                if std::panic::catch_unwind(mac::quit_during_save).is_err() {
                    std::process::exit(1);
                }
            });
            return peel::run("Peel checks", 1280, 740, model);
        }
        if option == "--activity" {
            let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");
            let model = bruhs_peel::open_snapshot(&fixture)?;
            dispatch2::DispatchQueue::main().exec_async(|| {
                if std::panic::catch_unwind(mac::activity).is_err() {
                    std::process::exit(1);
                }
                println!("AppKit activity, project picker and saved prompts passed");
                std::process::exit(0);
            });
            return peel::run("Peel checks", 1280, 740, model);
        }
        if option == "--scroll" {
            return scroll::run();
        }
        if option == "--stream" {
            return stream::run();
        }
        assert_eq!(option, "--capture");
        let directory = std::path::PathBuf::from(args.next().expect("capture directory"));
        let height = args
            .next()
            .expect("expected viewport height")
            .to_str()
            .expect("UTF-8 height")
            .parse()
            .expect("valid height");
        mac::schedule_driver(true, move || {
            let result = std::panic::catch_unwind(|| mac::capture(&directory));
            std::process::exit(i32::from(result.is_err()));
        });
        let snapshot = std::path::PathBuf::from(args.next().expect("desktop workspace"));
        #[cfg(feature = "test-support")]
        let model = bruhs_peel::open_snapshot_with_runtimes(
            &snapshot,
            voice::Microphones,
            runtimes::Fixture::default(),
            workbench::Fixture,
            code::Fixture,
        )?;
        #[cfg(not(feature = "test-support"))]
        let model = bruhs_peel::open_snapshot_with_voice(&snapshot, voice::Microphones)?;
        return peel::run("Peel checks", 1280, height, model);
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        if std::panic::catch_unwind(mac::check).is_err() {
            std::process::exit(1);
        }
        println!(
            "AppKit sidebar, font, text selection, composition, Markdown and undo checks passed"
        );
        std::process::exit(0);
    });
    peel::run("Peel checks", 1280, 640, bruhs_peel::sidebar())
}

#[cfg(target_os = "macos")]
#[path = "appkit/scroll.rs"]
mod scroll;

#[cfg(target_os = "macos")]
#[path = "appkit/stream.rs"]
mod stream;

#[cfg(target_os = "macos")]
mod mac {

    use objc2::{rc::Retained, sel};
    use objc2_app_kit::*;
    use objc2_foundation::{MainThreadMarker, NSRange, NSString};

    pub(super) fn control(window: &NSWindow, key: &str) -> Retained<NSView> {
        find_control(window, key).unwrap_or_else(|| panic!("missing control {key}"))
    }

    pub(super) fn find_control(window: &NSWindow, key: &str) -> Option<Retained<NSView>> {
        let content = window.contentView().expect("window content");
        let layer = content
            .subviews()
            .to_vec()
            .into_iter()
            .find(|view| {
                NSAccessibility::accessibilityIdentifier(&**view)
                    .is_some_and(|id| id.to_string() == "peel-dialog")
            })
            .unwrap_or(content);
        fn search(view: Retained<NSView>, key: &str) -> Option<Retained<NSView>> {
            if NSAccessibility::accessibilityIdentifier(&*view)
                .is_some_and(|id| id.to_string() == key)
            {
                return Some(view);
            }
            if let Some(scroll) = view.downcast_ref::<NSScrollView>() {
                return search(scroll.documentView()?, key);
            }
            view.subviews()
                .to_vec()
                .into_iter()
                .find_map(|child| search(child, key))
        }
        search(layer, key)
    }

    pub(super) fn drawn_button(view: &NSView) -> Retained<NSAccessibilityElement> {
        assert!(!view.isAccessibilityElement());
        let children = view.accessibilityChildren().expect("surface children");
        assert_eq!(children.len(), 1);
        let element = children
            .objectAtIndex(0)
            .downcast::<NSAccessibilityElement>()
            .expect("drawn button");
        assert_eq!(
            element.accessibilityIdentifier(),
            NSAccessibility::accessibilityIdentifier(view)
        );
        element
    }

    pub(super) fn press(window: &NSWindow, key: &str) {
        let view = control(window, key);
        let Some(button) = view.downcast_ref::<NSButton>() else {
            let element = drawn_button(&view);
            assert_eq!(
                element.isAccessibilityEnabled(),
                element.accessibilityPerformPress(),
                "activation {key}"
            );
            return;
        };
        // SAFETY: The sender is optional and this button belongs to our test window.
        unsafe { button.performClick(None) };
    }

    pub(super) fn press_text(window: &NSWindow, key: &str, suffix: &str) {
        let view = control(window, key);
        let button = view
            .subviews()
            .to_vec()
            .into_iter()
            .filter_map(|child| child.downcast::<NSButton>().ok())
            .find(|button| {
                NSAccessibility::accessibilityLabel(&**button)
                    .is_some_and(|label| label.to_string().ends_with(suffix))
            })
            .unwrap_or_else(|| panic!("missing text press {suffix} in {key}"));
        assert!(!button.isHidden(), "text press {suffix} is laid out");
        // SAFETY: The sender is optional and this button belongs to our test window.
        unsafe { button.performClick(None) };
    }

    pub(super) fn draft(window: &NSWindow) -> Retained<NSTextView> {
        control(window, "draft")
            .downcast::<NSTextView>()
            .expect("draft text view")
    }

    fn focus_draft(window: &NSWindow) -> Retained<NSTextView> {
        let view = draft(window);
        assert!(window.makeFirstResponder(Some(&view)));
        view
    }

    pub(super) fn schedule_driver(capture: bool, run: impl FnOnce() + Send + 'static) {
        use dispatch2::{DispatchQueue, DispatchTime};
        use std::time::{Duration, Instant};

        fn wait_for_key_window(deadline: Instant, run: impl FnOnce() + Send + 'static) {
            let mtm = MainThreadMarker::new().expect("AppKit main thread");
            let app = NSApplication::sharedApplication(mtm);
            let ready = if background() {
                app.windows()
                    .iter()
                    .any(|w| w.title().to_string() == "Peel checks" && w.isKeyWindow())
            } else {
                app.keyWindow()
                    .is_some_and(|w| w.title().to_string() == "Peel checks")
            };
            if ready {
                run();
            } else if Instant::now() >= deadline {
                eprintln!("Peel checks did not become the key window within five seconds");
                std::process::exit(1);
            } else {
                let next = DispatchTime::try_from(Duration::from_millis(16)).expect("retry time");
                DispatchQueue::main()
                    .after(next, move || wait_for_key_window(deadline, run))
                    .expect("schedule window check");
            }
        }

        if capture && background() {
            peel::assume_key_window(true);
        }
        DispatchQueue::main().exec_async(move || {
            if capture {
                wait_for_key_window(Instant::now() + Duration::from_secs(5), run);
            } else {
                run();
            }
        });
    }

    pub(super) fn background() -> bool {
        std::env::var_os("PEEL_CAPTURE_BACKGROUND").is_some_and(|v| v == "1")
    }

    pub(super) fn test_window() -> Retained<NSWindow> {
        let mtm = MainThreadMarker::new().expect("AppKit main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.windows()
            .to_vec()
            .into_iter()
            .find(|w| w.title().to_string() == "Peel checks")
            .expect("Peel test window")
    }

    pub(super) fn enter(window: &NSWindow) {
        return_key(window, NSEventModifierFlags::empty());
    }
    fn return_key(window: &NSWindow, flags: NSEventModifierFlags) {
        send_key(window, "\r", 36, flags);
    }
    pub(super) fn send_key(window: &NSWindow, chars: &str, code: u16, flags: NSEventModifierFlags) {
        let chars = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, objc2_foundation::NSPoint::new(0., 0.), flags,
            0., window.windowNumber(), None, &chars, &chars, false, code,
        ).expect("local key event");
        window.sendEvent(&event);
    }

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
                    editor.insertText_replacementRange(
                        &NSString::from_str("keep 🍊"),
                        NSRange::new(0, 0),
                    )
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
                for prompt in ["running", "queued 🍊"] {
                    type_text(prompt);
                    if prompt == "running" {
                        check_send(&window, true);
                    } else {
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
                            save_view(&window.contentView().expect("content"), &dir.join("composer-stop.png"));
                        }
                    }
                    enter(&window);
                    assert_eq!(draft(&window).string().length(), 0);
                }
                type_text("prior draft");
                let open = || {
                    let list = control(&window, "queued")
                        .downcast::<NSTableView>()
                        .expect("queue");
                    assert_eq!(list.numberOfRows(), 1);
                    assert!(window.makeFirstResponder(Some(&list)));
                    enter(&window);
                    assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
                };
                open();
                assert_eq!(draft(&window).string().to_string(), "queued 🍊");
                let save = control(&window, "queue-save")
                    .downcast::<NSButton>()
                    .expect("banner save");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*save)
                        .expect("save label")
                        .to_string(),
                    "Save queued message"
                );
                if let Some(dir) = &folder {
                    save_view(&window.contentView().expect("content"), &dir.join("composer-edit.png"));
                }
                type_text("edited 🍊");
                enter(&window);
                assert_eq!(draft(&window).string().to_string(), "prior draft");
                open();
                assert_eq!(draft(&window).string().to_string(), "edited 🍊");
                press(&window, "queue-remove");
                assert_eq!(draft(&window).string().to_string(), "prior draft");
            })
            .is_err()
            {
                std::process::exit(1);
            }
            println!("AppKit queue, Return, edit, remove and draft recovery passed");
            std::process::exit(0);
        });
        peel::run("Peel checks", 1280, 740, model)
    }

    pub(super) fn check_send(window: &NSWindow, enabled: bool) {
        let send = control(window, "send")
            .downcast::<NSButton>()
            .expect("send button");
        assert_eq!(send.isEnabled(), enabled);
        assert!(send.title().is_empty());
        assert_eq!(send.frame().size, objc2_foundation::NSSize::new(32., 32.));
        assert_eq!(send.image().expect("send arrow").size().width, 16.);
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*send)
                .expect("send label")
                .to_string(),
            "Send message"
        );
    }

    pub fn panel() -> std::io::Result<()> {
        let root = bruhs_os::temp::tempdir()?;
        let model = super::chat::terminal(root.path())?;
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
                press(&window, "panel-toggle");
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

    pub(super) fn drag_panel(window: &NSWindow, from: f64, to: f64) {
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

    fn check_dragged_chat(window: &NSWindow) {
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
                            super::chat::check_git_review(&text.string().to_string());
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
        let model = super::chat::terminal(root.path())?;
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
                press(&window, "terminal-toggle");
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

    pub(super) fn commands(folder: std::path::PathBuf) -> std::io::Result<()> {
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
                let key =
                    |chars, code| send_key(&window, chars, code, NSEventModifierFlags::empty());
                let focused =
                    || assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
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
        peel::run("Peel checks", 1280, 740, super::chat::fixture(false))
    }

    pub fn chat() -> std::io::Result<()> {
        let model = super::chat::fixture(false);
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
                    editor.insertText_replacementRange(
                        &NSString::from_str("Hi 🍊"),
                        NSRange::new(0, 0),
                    );
                    NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:));
                }
                assert_eq!(editor.string().length(), 0);
                let interrupt = control(&window, "send")
                    .downcast::<NSButton>()
                    .expect("interrupt button");
                assert_eq!(interrupt.title().to_string(), "Interrupt");
                assert_eq!(interrupt.image().expect("stop icon").size().width, 12.);
                let table = control(&window, "threads")
                    .downcast::<NSTableView>()
                    .expect("threads");
                let row = table
                    .viewAtColumn_row_makeIfNecessary(0, 0, true)
                    .expect("first thread");
                let status = row
                    .subviews()
                    .objectAtIndex(2)
                    .downcast::<NSTextField>()
                    .expect("status label");
                assert_eq!(status.stringValue().to_string(), "Working");
                assert!(
                    status.sizeThatFits(row.frame().size).width <= status.frame().size.width,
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
                    assert!(
                        text.contains("Hi 🍊") && text.ends_with("local reply"),
                        "{text}"
                    );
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
        press_text(&window, "reply", " activity");
        assert!(transcript().contains("Ran ls\n$ ls\n\nCargo.toml"));
        press_text(&window, "reply", " activity");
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
        let (model, choices) = super::chat::reviews();
        schedule_driver(path.is_some(), move || {
            let result = std::panic::catch_unwind(|| {
                let window = test_window();
                let editor = focus_draft(&window);
                // SAFETY: Insert into the empty fixture composer.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("Review"),
                        NSRange::new(0, 0),
                    );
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

    fn seed_general(data: &std::path::Path, model: impl peel::App) -> std::io::Result<()> {
        let mut session = peel::Session::new(model, 1280., 900.);
        assert!(session.input("draft", peel::Input::Edit("seed".into())));
        drop(session);
        let path = std::fs::read_dir(data.join("peel"))?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "json"))
            .expect("private general chat checkpoint");
        let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        let mut thread = state["threads"][0].take();
        assert_eq!(thread["project_name"], "");
        thread["peel_draft"] = "".into();
        thread["updated_at_ms"] = 4_102_444_800_000_i64.into();
        thread["pinned"] = true.into();
        let threads = (0..512)
            .map(|index| {
                let mut row = thread.clone();
                row["id"] = format!("00000000-0000-4000-8000-{index:012}").into();
                row["title"] = if index == 511 {
                    format!("Native quartz café 👩🏽‍💻 {index}")
                } else {
                    format!("Native saved thread café {index}")
                }
                .into();
                row
            })
            .collect::<Vec<_>>();
        state["active_thread_id"] = threads[0]["id"].clone();
        state["threads"] = threads.into();
        std::fs::write(path, serde_json::to_vec(&state)?)
    }

    pub fn setup(
        files: bool,
        general: bool,
        inline: bool,
        path: Option<std::path::PathBuf>,
        narrow: Option<std::path::PathBuf>,
    ) -> std::io::Result<()> {
        use bruhs_models::logic::cli_login::CliSetupStep;
        use bruhs_peel::chat::{
            desktop_with_files, Account, AccountOperation, AccountStatus, FileStore,
        };
        let root = bruhs_os::temp::tempdir()?;
        let project = root.path().join("Orchard");
        std::fs::create_dir(&project)?;
        let open = || {
            let logged_in_once = std::cell::Cell::new(false);
            let account = Account::new(move |_, op| {
                std::future::ready(match op {
                    AccountOperation::Login if !logged_in_once.replace(true) => {
                        AccountStatus::Needs(CliSetupStep::SignInIncomplete)
                    }
                    AccountOperation::Login => AccountStatus::Ready,
                    _ => AccountStatus::Needs(CliSetupStep::SignIn),
                })
            });
            desktop_with_files(
                general.then_some(root.path()),
                (!general).then_some(project.as_path()),
                "claude-sonnet-4-6".into(),
                |_| panic!("unexpected catalog request"),
                Some(account),
                super::chat::with_tools(bruhs_peel::chat::DesktopServices::new(
                    FileStore::new(
                        |name, bytes| {
                            assert_eq!(name, "window.png");
                            assert_eq!(bytes, include_bytes!("../assets/camera@3x.png"));
                            Ok(bruhs_models::logic::attachments::UploadedFile {
                                name: name.into(),
                                path: "synthetic/window.png".into(),
                            })
                        },
                        |path| path == "synthetic/window.png",
                    )
                    .with_window_capture(
                        || {
                            assert!(
                                MainThreadMarker::new().is_none(),
                                "capture must run off the main thread"
                            );
                            Ok(Some(bruhs_peel::chat::WindowCapture {
                                image: include_bytes!("../assets/camera@3x.png").to_vec(),
                                text: Ok(String::new()),
                            }))
                        },
                        |_| {
                            MainThreadMarker::new().expect("capture feedback on main thread");
                        },
                    ),
                    crate::chat::dictation(),
                ))
                .with_shortcuts(crate::chat::voice_shortcuts())
                .with_voice(crate::chat::hold_to_talk())
                .with_resource_sampler(|_, _| panic!("measurement without user input")),
                |_| panic!("unexpected submission"),
            )
        };
        if general {
            seed_general(root.path(), open()?)?;
        }
        let model = open()?;
        schedule_driver(path.is_some() || narrow.is_some(), move || {
            let result = std::panic::catch_unwind(|| {
                let window = test_window();
                let label = |key| {
                    control(&window, key)
                        .downcast::<NSTextField>()
                        .expect("setup label")
                        .stringValue()
                        .to_string()
                };
                assert_eq!(label("setup-title"), "Sign in to Claude Code");
                check_send(&window, false);
                if general {
                    assert_eq!(label("hero"), bruhs_ui::tokens::CHAT_HERO_GENERAL);
                    press(&window, "choose");
                    assert_eq!(label("project-title"), "Choose project folder");
                    press(&window, "cancel-project");
                    assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
                    let folder = path.as_deref().expect("capture directory");
                    if inline {
                        window.setContentSize(objc2_foundation::NSSize::new(1720., 900.));
                        let editor = draft(&window);
                        let frame = editor.convertRect_toView(editor.bounds(), None);
                        assert!(find_control(&window, "detail-new-side-chat").is_some());
                        let toggle = control(&window, "details-toggle");
                        assert!(window.makeFirstResponder(Some(&toggle)));
                        assert!(window.firstResponder().as_deref() == Some(&*toggle));
                        save_window(&window, &folder.join("show-sidebar.png"));
                        press(&window, "details-toggle");
                        assert!(find_control(&window, "detail-new-side-chat").is_none());
                        assert_eq!(frame, editor.convertRect_toView(editor.bounds(), None));
                        assert!(window.firstResponder().as_deref() == Some(&*toggle));
                        save_window(&window, &folder.join("inline-hidden.png"));
                    } else {
                        capture(folder);
                    }
                    return;
                }
                if let Some(path) = &path {
                    focus_workspace(&window);
                    save_window(&window, path);
                }
                let project = control(&window, "hero-project")
                    .downcast::<NSButton>()
                    .expect("project button");
                assert_eq!(project.title().to_string(), "Orchard");
                let center = |view: &NSView| {
                    let frame = view.frame();
                    frame.origin.y + frame.size.height * 0.5
                };
                let button_y = center(&project);
                for key in ["hero", "hero-suffix"] {
                    let label_y = center(&control(&window, key));
                    assert!(
                        (label_y - button_y).abs() <= 1.,
                        "{key} center {label_y} differs from {button_y}"
                    );
                }
                let brand = control(&window, "sidebar")
                    .downcast::<NSTextField>()
                    .expect("brand");
                let default_label = NSTextField::labelWithString(
                    &brand.stringValue(),
                    MainThreadMarker::new().expect("AppKit thread"),
                );
                assert_eq!(
                    brand.lineBreakMode(),
                    default_label.lineBreakMode(),
                    "untouched labels keep native layout"
                );
                let detail = control(&window, "setup-detail")
                    .downcast::<NSTextField>()
                    .expect("setup detail");
                assert_eq!(
                    detail.font().expect("setup font").pointSize(),
                    12.,
                    "setup detail style"
                );
                let editor = focus_draft(&window);
                // SAFETY: The fixture starts empty. The selected range spans the emoji in UTF-16.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("Draft 🍊"),
                        NSRange::new(0, 0),
                    );
                }
                let text: &NSText = &editor;
                let selection = NSRange::new(6, 2);
                text.setSelectedRange(selection);
                press(&window, "setup-check");
                assert_eq!(
                    label("setup-detail"),
                    "Connect your account to start chatting."
                );
                assert!(label("setup-note").contains("still signed out"));
                press(&window, "setup-login");
                assert_eq!(label("setup-command"), "claude auth login");
                for width in [320., 340.] {
                    window.setContentSize(objc2_foundation::NSSize::new(width, 640.));
                    let title = control(&window, "title")
                        .downcast::<NSTextField>()
                        .expect("thread title");
                    assert_eq!(title.stringValue().to_string(), "New thread");
                    let needed = title.intrinsicContentSize().width;
                    let actual = title.frame().size.width;
                    assert!(needed <= actual, "New thread clipped: {needed} in {actual}");
                }
                if let Some(path) = &narrow {
                    save_window(&window, path);
                }
                let guidance = control(&window, "setup-detail")
                    .downcast::<NSTextField>()
                    .expect("setup instructions");
                let frame = guidance.frame().size;
                assert_eq!(guidance.lineBreakMode(), NSLineBreakMode::ByWordWrapping);
                assert!(frame.width <= 340., "resize must reach the setup panel");
                let measuring = NSTextField::wrappingLabelWithString(
                    &guidance.stringValue(),
                    MainThreadMarker::new().expect("AppKit main thread"),
                );
                measuring.setFont(guidance.font().as_deref());
                measuring.setPreferredMaxLayoutWidth(frame.width);
                let required = measuring.intrinsicContentSize();
                assert!(
                    required.height > 18. && required.height <= frame.height,
                    "setup instructions clipped: {required:?} in {frame:?}"
                );
                window.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
                let copy = control(&window, "setup-copy")
                    .downcast::<NSButton>()
                    .expect("copy command button");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*copy)
                        .expect("copy command label")
                        .to_string(),
                    "Copy command"
                );
                check_send(&window, false);
                press(&window, "setup-login");
                assert!(label("notice").contains("Default permissions"));
                check_send(&window, true);
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                assert_eq!(editor.string().to_string(), "Draft 🍊");
                assert_eq!(text.selectedRange(), selection);
                println!("AppKit sign-in, recheck, draft, focus and selection passed");
                if files {
                    let attach = control(&window, "attach")
                        .downcast::<NSButton>()
                        .expect("attach");
                    assert_eq!(
                        NSAccessibility::accessibilityLabel(&*attach)
                            .expect("attachment button label")
                            .to_string(),
                        "Attach files"
                    );
                    assert!(attach.image().is_some(), "paperclip");
                    let stash = control(&window, "stash")
                        .downcast::<NSButton>()
                        .expect("stash");
                    assert_eq!(stash.image().expect("bookmark").size().width, 12.);
                    assert_eq!(
                        stash.frame().size,
                        objc2_foundation::NSSize::new(30., 24.),
                        "saved prompt chip"
                    );
                    let camera = control(&window, "capture")
                        .downcast::<NSButton>()
                        .expect("camera button");
                    assert_eq!(
                        NSAccessibility::accessibilityLabel(&*camera)
                            .expect("camera label")
                            .to_string(),
                        "Capture a window"
                    );
                    assert_eq!(camera.image().expect("camera icon").size().width, 16.);
                    for (left, right) in [(&attach, &camera), (&camera, &stash)] {
                        let gap = right.frame().origin.x
                            - left.frame().origin.x
                            - left.frame().size.width;
                        assert_eq!(gap, 4.);
                    }
                    press(&window, "attach");
                    check_picker(0, false);
                }
            });
            if general && result.is_ok() {
                NSApplication::sharedApplication(MainThreadMarker::new().expect("main")).stop(None);
            } else if !files || result.is_err() {
                std::process::exit(i32::from(result.is_err()));
            }
        });
        peel::run("Peel checks", 1280, 900, model)
    }

    fn check_picker(step: usize, cancelled: bool) {
        use dispatch2::{DispatchQueue, DispatchTime};
        DispatchQueue::main().after(DispatchTime::try_from(std::time::Duration::from_millis(50)).expect("delay"),move || {
            let result = std::panic::catch_unwind(||{
                assert!(step < 120, "file picker did not open or close");
                let window = test_window();
                match (window.attachedSheet(), cancelled) {
                    (Some(sheet), false) => {
                        let picker = sheet.downcast::<objc2_app_kit::NSOpenPanel>().expect("file picker sheet");
                        assert!(picker.allowsMultipleSelection());
                        assert!(picker.canChooseFiles() && !picker.canChooseDirectories());
                        // SAFETY: This sheet is attached to our test window. The sender is optional.
                        unsafe { picker.cancel(None) };
                        check_picker(step + 1, true);
                    }
                    (None, true) => {
                        let editor = control(&window,"draft").downcast::<NSTextView>().expect("draft");
                        let text: &NSText = &editor;
                        assert_eq!(editor.string().to_string(), "Draft 🍊");
                        assert_eq!(text.selectedRange(), NSRange::new(6,2));
                        assert!(window.firstResponder().as_deref() == Some(&*editor));
                        check_send(&window, true);
                        println!("AppKit file picker cancelled with draft, selection and focus intact");
                        press(&window, "capture");
                        check_capture(0);
                    }
                    _ => check_picker(step+1,cancelled),
                }
            });
            if result.is_err() {std::process::exit(1);}
        }).expect("schedule picker check");
    }

    fn check_capture(step: usize) {
        use dispatch2::{DispatchQueue, DispatchTime};
        DispatchQueue::main().after(
            DispatchTime::try_from(std::time::Duration::from_millis(50)).expect("delay"),
            move || {
                let result=std::panic::catch_unwind(|| {
                    assert!(step<120,"synthetic capture did not complete");
                    let window=test_window();
                    let capture=control(&window,"capture").downcast::<NSButton>().expect("capture button");
                    if !capture.isEnabled() {
                        check_capture(step+1);
                        return;
                    }
                    let label=|key|control(&window,key).downcast::<NSTextField>().expect("attachment label").stringValue().to_string();
                    if label("file-status")=="Uploading…" {
                        check_send(&window,false);
                        check_capture(step+1);
                        return;
                    }
                    assert_eq!(label("file-status"),"Ready");
                    assert_eq!(label("file-name"),"window.png");
                    check_send(&window,true);
                    let editor = control(&window,"draft").downcast::<NSTextView>().expect("draft");
                    let text: &NSText = &editor;
                    assert_eq!(editor.string().to_string(), "Draft 🍊");
                    assert_eq!(text.selectedRange(), NSRange::new(6,2));
                    assert!(window.firstResponder().as_deref() == Some(&*editor));
                    press(&window,"remove-file");
                    assert_eq!(text.selectedRange(), NSRange::new(6,2));
                    println!("AppKit capture button, temporary upload, removal, selection and focus passed");
                    check_dictation(&window, &editor);
                });
                if result.is_err() {std::process::exit(1);}
            }
        ).expect("schedule capture check");
    }

    fn check_dictation(window: &NSWindow, editor: &NSTextView) {
        let mic = control(window, "dictate")
            .downcast::<NSButton>()
            .expect("dictation");
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*mic)
                .expect("microphone label")
                .to_string(),
            "Dictate locally"
        );
        assert_eq!(mic.image().expect("microphone").size().width, 16.);
        let send = control(window, "send");
        assert_eq!(
            send.frame().origin.x - mic.frame().origin.x - mic.frame().size.width,
            6.,
            "GPUI trailing action gap"
        );
        let text: &NSText = editor;
        let before = editor.frame();
        press(window, "dictate");
        press(window, "dictation-dismiss");
        assert_eq!(text.selectedRange(), NSRange::new(6, 2));
        assert!(window.firstResponder().as_deref() == Some(editor));

        let plain = NSEventModifierFlags::empty();
        press(window, "dictate");
        send_key(window, "\u{19}", 48, NSEventModifierFlags::Shift);
        assert!(window.firstResponder().as_deref() == Some(&*control(window, "dictation-stop")));
        send_key(window, "\u{1b}", 53, plain);
        assert_eq!(text.selectedRange(), NSRange::new(6, 2));
        assert!(window.firstResponder().as_deref() == Some(editor));

        press(window, "dictate");
        assert_eq!(editor.frame(), before);
        let dismiss = control(window, "dictation-dismiss");
        assert!(
            window.firstResponder().as_deref() == Some(&*dismiss),
            "Cancel should have initial focus"
        );
        dispatch2::DispatchQueue::main().exec_async(|| {
            let result = std::panic::catch_unwind(|| check_preview(&test_window()));
            std::process::exit(i32::from(result.is_err()));
        });
    }

    fn check_preview(window: &NSWindow) {
        let preview = control(window, "dictation-preview")
            .downcast::<NSTextView>()
            .expect("preview document");
        assert_eq!(preview.string().to_string(), "partial 🍐");
        assert!(!preview.isEditable());
        send_key(window, "\t", 48, NSEventModifierFlags::empty());
        let stop = control(window, "dictation-stop");
        assert!(
            window.firstResponder().as_deref() == Some(&*stop),
            "Tab should focus Stop and insert"
        );
        enter(window);
        let skip = control(window, "dictation-skip");
        send_key(window, "\t", 48, NSEventModifierFlags::empty());
        assert!(window.firstResponder().as_deref() == Some(&*skip));
        enter(window);
        let editor = control(window, "draft")
            .downcast::<NSTextView>()
            .expect("draft");
        assert_eq!(editor.string().to_string(), "Draft spoken pear");
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        let text: &NSText = &editor;
        // SAFETY: Replace only the previous synthetic transcript in this editor.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str("🍊"), NSRange::new(6, 11));
        }
        text.setSelectedRange(NSRange::new(6, 2));
        assert_eq!(editor.string().to_string(), "Draft 🍊");
        let flags = NSEventModifierFlags::Command | NSEventModifierFlags::Option;
        let chars = NSString::from_str("v");
        let key = |kind, repeated, code| {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, objc2_foundation::NSPoint::new(0., 0.), flags,
                0., window.windowNumber(), None, &chars, &chars, repeated, code,
            ).expect("local voice shortcut")
        };
        assert!(window.performKeyEquivalent(&key(NSEventType::KeyDown, false, 9)));
        assert!(window.performKeyEquivalent(&key(NSEventType::KeyDown, true, 9)));
        window.sendEvent(&key(NSEventType::KeyUp, false, 8));
        control(window, "dictation-stop");
        window.sendEvent(&key(NSEventType::KeyUp, false, 9));
        press(window, "dictation-skip");
        assert_eq!(editor.string().to_string(), "Draft spoken pear");
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        println!("AppKit dictation shortcut, repeat, unrelated key up, release and focus passed");
        println!(
            "AppKit microphone, cancel, preview, Tab, Return, skip cleanup, selection replacement and draft focus passed"
        );
    }

    pub(super) fn save_window(window: &NSWindow, path: &std::path::Path) {
        assert!(
            window.isKeyWindow(),
            "inactive capture of {:?}",
            path.file_name()
        );
        let view = window.contentView().expect("window content");
        save_view(&view, path);
    }

    pub(super) fn save_view(view: &NSView, path: &std::path::Path) {
        view.layoutSubtreeIfNeeded();
        view.displayIfNeeded();
        let bounds = view.bounds();
        let rep = view
            .bitmapImageRepForCachingDisplayInRect(bounds)
            .expect("bitmap");
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        // SAFETY: An empty dictionary contains no incorrectly typed properties.
        let data = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &objc2_foundation::NSDictionary::new(),
            )
        }
        .expect("PNG");
        std::fs::write(path, data.to_vec()).expect("write captured image");
    }

    pub(super) fn secondary_click(
        window: &NSWindow,
        table: &NSTableView,
        row: isize,
    ) -> Retained<NSEvent> {
        let rect = table.rectOfRow(row);
        let point = table.convertPoint_toView(
            objc2_foundation::NSPoint::new(24., rect.origin.y + 10.),
            None,
        );
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            NSEventType::RightMouseDown, point, NSEventModifierFlags::empty(), 0.,
            window.windowNumber(), None, 1, 1, 1.,
        ).expect("table secondary click")
    }

    fn focus_workspace(window: &NSWindow) {
        assert!(window.makeFirstResponder(None));
        assert!(
            window
                .firstResponder()
                .is_none_or(|view| view.downcast::<NSTextView>().is_err()),
            "Redraw requires workspace focus"
        );
    }

    pub(super) fn conversation(directory: std::path::PathBuf, step: usize) {
        use dispatch2::{DispatchQueue, DispatchTime};
        if step < 30 {
            let next =
                DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
            DispatchQueue::main()
                .after(next, move || conversation(directory, step + 1))
                .expect("schedule conversation capture");
            return;
        }
        let window = test_window();
        focus_workspace(&window);
        save_window(&window, &directory.join("conversation.png"));
        println!("AppKit conversation captured");
        std::process::exit(0);
    }

    pub fn capture(directory: &std::path::Path) {
        let window = test_window();
        let save = |action: &str| save_window(&window, &directory.join(format!("{action}.png")));
        focus_workspace(&window);
        save("redraw");
        let field = control(&window, "filter")
            .downcast::<NSTextField>()
            .expect("search field");
        let table = control(&window, "threads")
            .downcast::<NSTableView>()
            .expect("sidebar table");
        let mut args = std::env::args_os();
        if args.any(|arg| arg == "-AppleShowScrollBars") {
            let style = args.next().expect("scrollbar preference");
            let gutter = table
                .enclosingScrollView()
                .expect("list scroll view")
                .frame()
                .size
                .width
                - table.visibleRect().size.width;
            assert_eq!(gutter, 0., "{style:?} scrollbar gutter {gutter}");
            println!("AppKit {style:?} scrollbar gutter {gutter} pt");
        }
        let search = |query: &str, rows| {
            assert!(window.makeFirstResponder(Some(&field)));
            let editor = field
                .currentEditor()
                .expect("active field editor")
                .downcast::<NSTextView>()
                .expect("text field editor");
            let range = NSRange::new(0, editor.string().length());
            // SAFETY: Replace exactly the field editor's current UTF-16 range.
            unsafe { editor.insertText_replacementRange(&NSString::from_str(query), range) };
            assert!(window.makeFirstResponder(None));
            assert_eq!(field.stringValue().to_string(), query);
            assert_eq!(table.numberOfRows(), rows);
        };
        search("quartz", 1);
        assert_eq!(
            table.selectedRow(),
            -1,
            "search highlighted an unopened thread"
        );
        save("search-hit");
        search("no-native-title-matches-this-query", 0);
        let missing = control(&window, "no-matches")
            .downcast::<NSTextField>()
            .expect("empty search feedback");
        assert_eq!(missing.stringValue().to_string(), "No threads match.");
        assert_eq!(missing.alignment(), NSTextAlignment::Center);
        save("search-miss");
        search("quartz", 1);
        assert!(missing.window().is_none());
        search("", 512);
        assert_eq!(table.selectedRow(), 0);
        assert_eq!(table.visibleRect().origin.y, 0.);
        save("clear-search");
        assert!(shortcut(&window, "{", 33, true));
        assert_eq!(table.selectedRow(), 511);
        assert_eq!(
            table.visibleRect().origin.y,
            0.,
            "previous thread moved the sidebar"
        );
        save("previous-thread-wrap");
        assert!(shortcut(&window, "}", 30, true));
        assert_eq!(table.selectedRow(), 0);
        assert!(shortcut(&window, "b", 11, false));
        save("hide-sidebar");
        assert!(shortcut(&window, "b", 11, false));
        save("show-sidebar");
        assert!(shortcut(&window, ",", 43, false));
        press(&window, "settings-keyboard");
        let bindings = control(&window, "keyboard-list")
            .downcast::<NSTableView>()
            .expect("keyboard commands");
        assert!(bindings.numberOfRows() > 0);
        save("keyboard");
        let tree: Vec<*const objc2::runtime::AnyObject> = bindings
            .accessibilityChildren()
            .expect("bindings accessibility children")
            .to_vec()
            .iter()
            .map(Retained::as_ptr)
            .collect();
        let order: Vec<*const objc2::runtime::AnyObject> = bindings
            .accessibilityChildrenInNavigationOrder()
            .expect("bindings navigation order")
            .to_vec()
            .iter()
            .map(|child| Retained::as_ptr(child).cast())
            .collect();
        for children in [tree, order] {
            let reachable = |object: &objc2::runtime::AnyObject| {
                children.iter().any(|&child| std::ptr::eq(child, object))
            };
            for key in ["keyboard-search", "keyboard-new"] {
                let view = control(&window, key);
                let found = if view.isAccessibilityElement() {
                    reachable(AsRef::<objc2::runtime::AnyObject>::as_ref(&*view))
                } else {
                    view.accessibilityChildren().is_some_and(|inner| {
                        let inner = inner.to_vec();
                        !inner.is_empty() && inner.iter().all(|child| reachable(child))
                    })
                };
                assert!(found, "{key} is reachable from the bindings table");
            }
        }
        let toolbar = control(&window, "keyboard-search");
        let top = |view: &NSView| view.convertRect_toView(view.bounds(), None).origin.y;
        let resting = top(&toolbar);
        bindings.scrollRowToVisible(bindings.numberOfRows() - 1);
        assert!(
            top(&toolbar) > resting + 100.,
            "the shortcut toolbar scrolls with the rows"
        );
        save("keyboard-scrolled");
        bindings.scrollRowToVisible(0);
        assert_eq!(top(&toolbar), resting, "the first row reveals the toolbar");
        for page in [
            "notifications",
            "voice",
            "providers",
            "projects",
            "source-control",
            "worktrees",
            "browser",
            "scheduled-tasks",
            "devices",
            "environments",
            "sharing",
            "vault",
            "plugins",
            "meetings",
        ] {
            let key = format!("settings-{page}");
            if find_control(&window, &key).is_some() {
                press(&window, &key);
                save(&key);
                if page == "voice" {
                    super::voice::check(&window);
                }
            }
        }
        press(&window, "settings-close");
        assert!(bindings.window().is_none());
        assert_eq!(table.selectedRow(), 0);
        if find_control(&window, "panel-toggle").is_some() {
            press(&window, "panel-toggle");
            control(&window, "panel-launcher");
            save("panel-launcher");
            send_key(&window, "t", 17, NSEventModifierFlags::empty());
            control(&window, "panel-no-tasks");
            save("panel-tasks");
            drag_panel(&window, 742., 642.);
            assert_eq!(control(&window, "panel-resize").frame().origin.x, 636.);
            control(&window, "panel-no-tasks");
            save("panel-resized");
            check_dragged_chat(&window);
            press(&window, "panel-close");
        }
        press(&window, "details-toggle");
        let environment = control(&window, "detail-environment")
            .downcast::<NSTextField>()
            .expect("environment");
        assert_eq!(environment.stringValue().to_string(), "Local environment");
        let create = control(&window, "detail-new-side-chat")
            .downcast::<NSButton>()
            .expect("create side chat");
        assert_eq!(create.title().to_string(), "New side chat");
        assert_eq!(create.alignment(), NSTextAlignment::Left);
        save("thread-details");
        send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
        assert!(window.firstResponder().as_deref() == Some(&*control(&window, "details-toggle")));
        let table = control(&window, "threads")
            .downcast::<NSTableView>()
            .expect("restored sidebar");
        let event = secondary_click(&window, &table, 1);
        let menu = table.menuForEvent(&event).expect("thread menu");
        let rename = menu.indexOfItemWithTitle(&NSString::from_str("Rename"));
        assert!(rename >= 0);
        menu.performActionForItemAtIndex(rename);
        let editor = window
            .firstResponder()
            .expect("focused title editor")
            .downcast::<NSTextView>()
            .expect("rename editor");
        assert_eq!(
            NSTextInputClient::selectedRange(&*editor).length,
            editor.string().length()
        );
        assert!(editor.string().length() > 0);
        save("rename");
        // SAFETY: Standard Escape command on our active field editor.
        unsafe { NSTextInputClient::doCommandBySelector(&*editor, sel!(cancelOperation:)) };
        assert_eq!(table.selectedRow(), 1);
        send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
        assert_eq!(table.selectedRow(), 0);
        let index = menu.indexOfItemWithTitle(&NSString::from_str("Snooze"));
        assert!(index >= 0);
        menu.performActionForItemAtIndex(index);
        let times = control(&window, "snooze-options")
            .downcast::<NSTableView>()
            .expect("wake times");
        assert_eq!(times.numberOfRows(), 5);
        assert_eq!(times.selectedRow(), 0);
        let card = table.convertRect_toView(table.rectOfRow(1), None);
        let choices = times.convertRect_toView(times.rectOfRow(0), None);
        let inset = card.origin.x + card.size.width - choices.origin.x;
        let below = card.origin.y + card.size.height - (choices.origin.y + choices.size.height);
        assert!(
            (20.0..=52.).contains(&inset) && (58.0..=98.).contains(&below),
            "Snooze first option is {inset} points from the card's right edge and {below} below its top"
        );
        save("snooze-options");
        assert!(
            super::row_actions::menu_open(&table, 1),
            "a picker opened from the row menu keeps its menu button open"
        );
        for _ in 1..times.numberOfRows() {
            send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
        }
        enter(&window);
        control(&window, "snooze-when");
        assert_eq!(table.selectedRow(), 0);
        assert_eq!(table.numberOfRows(), 512);
        assert!(
            !super::row_actions::revealed(&table, 1),
            "the custom time form releases the row it came from"
        );
        save("snooze-custom");
        press(&window, "snooze-close");
        assert!(!super::row_actions::revealed(&table, 1));
        table.scrollRowToVisible(511);
        let offset = table.visibleRect().origin.y;
        assert_eq!(
            control(&window, "threads")
                .downcast::<NSTableView>()
                .expect("thread table after dismissal"),
            table
        );
        assert!(offset > 0.);
        let last = table.convertRect_toView(table.rectOfRow(511), None);
        let event = secondary_click(&window, &table, 511);
        let menu = table.menuForEvent(&event).expect("last pinned thread");
        let index = menu.indexOfItemWithTitle(&NSString::from_str("Snooze"));
        assert!(index >= 0);
        menu.performActionForItemAtIndex(index);
        let options = control(&window, "snooze-options")
            .downcast::<NSTableView>()
            .expect("wake times above the row");
        let root = window.contentView().expect("main view");
        root.layoutSubtreeIfNeeded();
        root.displayIfNeeded();
        let bottom = options
            .convertRect_toView(options.rectOfRow(4), None)
            .origin
            .y;
        let top = last.origin.y + last.size.height;
        assert!(
            (0.0..=28.).contains(&(bottom - top)),
            "last option {bottom}, card top {top}"
        );
        send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
        assert_eq!(table.selectedRow(), 0);
        assert_eq!(table.visibleRect().origin.y, offset);
        println!("AppKit Snooze opened below the second row and above the last visible row after scrolling");
        table.scrollRowToVisible(0);
        super::row_actions::check(&window, &table);
        press(&window, "apps");
        send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
        enter(&window);
        control(&window, "task-new");
        save("tasks");
        press(&window, "task-mode-board");
        control(&window, "board-todo");
        save("tasks-board");
        press(&window, "task-mode-list");
        press(&window, "task-new");
        let title = control(&window, "task-title")
            .downcast::<NSTextField>()
            .expect("title");
        let field = title
            .currentEditor()
            .expect("active task title")
            .downcast::<NSTextView>()
            .expect("field editor");
        let description = control(&window, "task-description")
            .downcast::<NSTextView>()
            .expect("description");
        // SAFETY: Both empty fixture editors are attached to this main-thread window.
        unsafe {
            field.insertText_replacementRange(
                &NSString::from_str("Review offline draft"),
                NSRange::new(0, 0),
            );
            assert!(window.makeFirstResponder(Some(&description)));
            description.insertText_replacementRange(
                &NSString::from_str("Check selection and focus."),
                NSRange::new(0, 0),
            );
        }
        press(&window, "task-priority-high");
        press(&window, "task-create");
        press(&window, "task-mode-board");
        save("task-card");
        let transfer = |from, to, heading| {
            super::dock::drag_card(&window, from, heading, false, "▲  Review offline draft");
            assert_eq!(
                control(&window, to)
                    .downcast::<NSTableView>()
                    .expect("target column")
                    .numberOfRows(),
                1
            );
        };
        transfer("board-backlog", "board-progress", "board-progress-title");
        save("task-moved");
        press(&window, "apps");
        send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
        enter(&window);
        control(&window, "calendar-find-0");
        save("agenda-find");
        press(&window, "calendar-plan");
        control(&window, "day-plan-review");
        save("agenda-plan");
        press(&window, "day-plan-cancel");
        press(&window, "calendar-month");
        press(&window, "apps");
        send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
        enter(&window);
        transfer("board-progress", "board-backlog", "board-backlog-title");
        press(&window, "task-mode-list");
        let list = control(&window, "task-list");
        assert!(window.makeFirstResponder(Some(&list)));
        send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
        enter(&window);
        assert_eq!(
            control(&window, "task-detail-title")
                .downcast::<NSTextField>()
                .expect("title")
                .stringValue()
                .to_string(),
            "Review offline draft"
        );
        let body = control(&window, "task-body")
            .downcast::<NSTextView>()
            .expect("task details");
        let text: &NSText = &body;
        assert_eq!(text.string().to_string(), "Check selection and focus.");
        save("task-detail");
        press(&window, "task-detail-due-picker");
        control(&window, "day-1");
        save("task-calendar");
        send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
        press(&window, "task-delete");
        control(&window, "remove-confirm");
        save("task-delete");
        press(&window, "remove-confirm");
        control(&window, "task-empty");
        press(&window, "apps");
        send_key(&window, "\u{f701}", 125, NSEventModifierFlags::Function);
        enter(&window);
        control(&window, "calendar-month");
        save("agenda-calendar");
        press(&window, "agenda-meetings");
        control(&window, "agenda-search");
        save("agenda-meetings");
    }

    pub(super) fn shortcut(window: &NSWindow, chars: &str, code: u16, shift: bool) -> bool {
        let mut flags = NSEventModifierFlags::Command;
        if shift {
            flags |= NSEventModifierFlags::Shift;
        }
        let chars = NSString::from_str(chars);
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, objc2_foundation::NSPoint::new(0., 0.), flags,
            0., window.windowNumber(), None, &chars, &chars, false, code,
        ).expect("local key equivalent");
        window.performKeyEquivalent(&event)
    }

    fn check_hint(editor: &NSTextView, hidden: bool) {
        let inset = editor.textContainerInset();
        assert_eq!(inset.height + 1., 16., "composer top inset including ring");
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
        for font in [editor.font(), hint.font()] {
            let font = font.expect("composer font");
            assert_eq!(
                font.pointSize(),
                f64::from(bruhs_ui::tokens::APP_INPUT_TEXT_SIZE_PX)
            );
            assert_eq!(
                font.familyName().expect("font family").to_string(),
                bruhs_ui::tokens::CODE_FONT_FAMILY
            );
        }
        assert_eq!(hint.frame().origin.y, inset.height);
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

    fn check_row_reuse(window: &NSWindow, table: &NSTableView) {
        let field = control(window, "filter")
            .downcast::<NSTextField>()
            .expect("filter");
        let search = |query: &str, count| {
            super::native::search(&field, query);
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
                    let badge = fields.objectAtIndex(4);
                    (title, badge)
                })
                .collect::<Vec<_>>()
        };
        window.displayIfNeeded();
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
            crate::shelves::fold(window, "Settled");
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
        for _ in 0..3 {
            search("Saved thread 511:", 1);
            let hit = visible();
            assert_eq!(
                hit[0].0.stringValue().to_string(),
                "Saved thread 511: café 👩🏽‍💻"
            );
            assert!(hit[0].1.isHidden() && !hit[0].1.isAccessibilityElement());
            assert_eq!(table.selectedRow(), -1);
            search("No fixture matches this", 0);
            search("", 512);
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
            assert!(
                reused + 1 >= before.len(),
                "only {reused}/{} visible labels survived filtering",
                before.len()
            );
        }
        println!(
            "AppKit recycled visible rows with current titles, selection and accessible badges"
        );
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
        assert_eq!(logo.size().width, 12.);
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
        assert_eq!(fields.len(), 5);
        for image in &fields[3..] {
            let image = image.downcast_ref::<NSImageView>().expect("row image");
            assert!(image.image().is_some() && !image.isHidden());
        }
        assert_eq!(
            fields[4]
                .accessibilityLabel()
                .expect("pin status")
                .to_string(),
            "Pinned"
        );
        assert!(!fields[3].isAccessibilityElement());
        let unpinned = table
            .viewAtColumn_row_makeIfNecessary(0, 128, true)
            .expect("unpinned thread");
        let inactive = unpinned.subviews().objectAtIndex(4);
        assert!(inactive.isHidden() && !inactive.isAccessibilityElement());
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
        for field in [&fields[2], &fields[4]] {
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
            editor
                .insertText_replacementRange(&NSString::from_str("- café 🍊"), NSRange::new(0, 2));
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
            field
                .insertText_replacementRange(&NSString::from_str("openai 5.4"), NSRange::new(0, 0));
        }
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
            model_frame.size.width <= 90.,
            "model spacing {model_frame:?}"
        );
        assert!(
            effort_frame.size.width <= 72.,
            "effort spacing {effort_frame:?}"
        );
        assert!(effort_frame.origin.x >= model_frame.origin.x + model_frame.size.width);
        assert_eq!(title("model"), "GPT-5.4");
        assert_eq!(title("effort"), "Medium");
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
        println!(
            "AppKit snooze, keyboard activation, inactive row, draft selection and Undo passed"
        );
        crate::shelves::fold(&window, "Settled");
        assert_eq!(table.numberOfRows(), 514);
        println!(
            "AppKit context menu settled a different row, ignored stale action and restored it"
        );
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
            field.insertText_replacementRange(
                &NSString::from_str("toggle sidebar"),
                NSRange::new(0, 0),
            );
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
        assert!(shortcut(&window, "N", 45, true));
        assert_eq!(table.numberOfRows(), 515);
        press(&window, "new");
        assert_eq!(table.numberOfRows(), 516);
        assert_eq!(table.selectedRow(), 128);
        check_hint(&draft(&window), false);
        assert!(control(&window, "hero").downcast::<NSTextField>().is_ok());
    }
}
