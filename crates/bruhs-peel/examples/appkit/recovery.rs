use super::mac::{control, draft, enter, press, test_window};
use bruhs_peel::chat::{desktop_with_recovery, Event, Turn};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSApplication, NSButton, NSTableView, NSTextInputClient, NSTextView};
use objc2_foundation::{MainThreadMarker, NSRange, NSString};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    task::{Context, Poll},
    time::Duration,
};

pub fn run() -> io::Result<()> {
    for first in ["quit", "exit"] {
        let dir = bruhs_os::temp::tempdir()?;
        for step in [first, "reopen"] {
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg("--recover-child")
                .arg(dir.path())
                .arg(step)
                .status()?;
            assert!(status.success(), "AppKit recovery failed at {step}");
        }
        println!("AppKit {first} and relaunch preserved the interruption, queue edit, prior draft and focus");
    }
    let dir = bruhs_os::temp::tempdir()?;
    let status = std::process::Command::new(std::env::current_exe()?)
        .arg("--recover-child")
        .arg(dir.path())
        .arg("scratch")
        .status()?;
    assert!(status.success(), "AppKit scratch chat failed");
    saved_shortcut()
}

struct Running(VecDeque<Event>);
impl Turn for Running {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        self.0.pop_front().map_or(Poll::Pending, Poll::Ready)
    }
}

pub fn child(dir: PathBuf, step: String) -> io::Result<()> {
    if step == "scratch" {
        return scratch(dir);
    }
    if step == "send-shortcut" {
        return saved_shortcut();
    }
    let expected = step.clone();
    let model = desktop_with_recovery(
        &dir,
        &dir,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        move |request| {
            assert_ne!(
                expected, "reopen",
                "opening restored work retriggered a turn"
            );
            assert_eq!(request.prompt, "Running");
            Box::new(Running([Event::Text("Partial **reply** 🍊".into())].into()))
        },
    )?;
    DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(|| check(dir, step)).is_err() {
            std::process::exit(1)
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

fn check(dir: PathBuf, step: String) {
    let window = test_window();
    let edit = |text: &str| {
        let input = draft(&window);
        // SAFETY: Replace the full contents of the mounted editor on the main thread.
        unsafe {
            input.insertText_replacementRange(
                &NSString::from_str(text),
                NSRange::new(0, input.string().length()),
            )
        };
    };
    if step == "reopen" {
        let input = draft(&window);
        assert!(window.firstResponder().as_deref() == Some(&*input));
        assert_eq!(input.string().to_string(), "Unfinished edit");
        let transcript = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("reply")
            .string()
            .to_string();
        assert!(
            transcript.contains("Partial reply 🍊")
                && transcript.ends_with("Interrupted by restart"),
            "{transcript}"
        );
        press(&window, "queue-cancel");
        assert_eq!(draft(&window).string().to_string(), "Draft 🍊");
        edit("");
        assert_eq!(
            control(&window, "send")
                .downcast::<NSButton>()
                .expect("send")
                .title()
                .to_string(),
            "Resume"
        );
        let queue = control(&window, "queued")
            .downcast::<NSTableView>()
            .expect("queue");
        assert_eq!(queue.numberOfRows(), 1);
        assert!(window.makeFirstResponder(Some(&queue)));
        enter(&window);
        assert_eq!(draft(&window).string().to_string(), "Queued text");
        quit();
        return;
    }
    for text in ["Running", "Queued text"] {
        edit(text);
        enter(&window);
    }
    edit("Draft 🍊");
    let queue = control(&window, "queued")
        .downcast::<NSTableView>()
        .expect("queue");
    assert!(window.makeFirstResponder(Some(&queue)));
    enter(&window);
    edit("Unfinished edit");
    DispatchQueue::main().exec_async(move || {
        if step == "exit" {
            wait_for_checkpoint(dir, 0)
        } else {
            quit()
        }
    });
}

fn quit() {
    NSApplication::sharedApplication(MainThreadMarker::new().expect("main")).terminate(None);
}

fn wait_for_checkpoint(dir: PathBuf, step: usize) {
    let installed = std::fs::read_dir(dir.join("peel")).is_ok_and(|files| {
        files.flatten().any(|file| {
            file.path().extension().is_some_and(|ext| ext == "json")
                && std::fs::read_to_string(file.path()).is_ok_and(|data| {
                    data.contains("Unfinished edit") && data.contains("Partial **reply**")
                })
        })
    });
    if installed {
        std::process::exit(0)
    }
    if step >= 300 {
        eprintln!("Live checkpoint missing");
        std::process::exit(1)
    }
    DispatchQueue::main()
        .after(
            DispatchTime::try_from(Duration::from_millis(20)).expect("delay"),
            move || wait_for_checkpoint(dir, step + 1),
        )
        .expect("schedule");
}

fn saved_shortcut() -> io::Result<()> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().canonicalize()?;
    let store = project.join("desktop-state.json");
    std::fs::write(
        &store,
        r#"{"threads":[],"send_shortcut":"mod-enter-multiline"}"#,
    )?;
    let model = desktop_with_files(
        Some(&project),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_live_store(store),
        |request| {
            assert_eq!(request.prompt, "first\nsecond\nline");
            Box::new(Running(VecDeque::new()))
        },
    )?;
    super::mac::schedule_driver(true, || {
        if std::panic::catch_unwind(check_shortcut).is_err() {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

fn click_task(window: &objc2_app_kit::NSWindow, editor: &NSTextView, offset: usize) {
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};
    // SAFETY: The UTF-16 offset is inside the attached text view and the output range is optional.
    let screen = unsafe {
        editor.firstRectForCharacterRange_actualRange(NSRange::new(offset, 1), std::ptr::null_mut())
    };
    let rect = window.convertRectFromScreen(screen);
    assert!(rect.size.width > 0. && rect.size.height > 0.);
    let point = objc2_foundation::NSPoint::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    );
    let mouse = |kind| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("task marker click")
    };
    let up = mouse(NSEventType::LeftMouseUp);
    window.postEvent_atStart(&up, true);
    window.sendEvent(&mouse(NSEventType::LeftMouseDown));
    // SAFETY: Foundation exports an immutable default mode for the main run loop.
    let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
    if let Some(release) = window.nextEventMatchingMask_untilDate_inMode_dequeue(
        NSEventMask::LeftMouseUp,
        Some(&objc2_foundation::NSDate::distantPast()),
        mode,
        true,
    ) {
        assert_eq!(release.windowNumber(), window.windowNumber());
        window.sendEvent(&up);
    }
}

fn check_draft_lines(editor: &NSTextView, source: &str) {
    let measure = |needle: &str| {
        let at = source[..source.find(needle).expect("list body")]
            .encode_utf16()
            .count();
        // SAFETY: Each offset points inside this editor's current text. The line range output is optional.
        unsafe {
            let layout = editor.layoutManager().expect("editor layout");
            let container = editor.textContainer().expect("editor container");
            let glyph = layout.glyphIndexForCharacterAtIndex(at);
            let line =
                layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut());
            let body = layout
                .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
            (line, body.origin.x, layout.locationForGlyphAtIndex(glyph).y)
        }
    };
    let (first, x, _) = measure("🍊");
    let (second, y, b) = measure("Review");
    let (_, _, a) = measure("Bold");
    let step = f64::from(bruhs_ui::tokens::CHAT_COMPOSER_LINE_HEIGHT);
    println!("AppKit list lines {first:?} {second:?} bodies {x} {y} baselines {a} {b}");
    assert!(
        (a - b).abs() < 0.51,
        "emoji must not move the baseline of adjacent text"
    );
    assert!(
        (first.size.height - step).abs() < 0.51
            && (second.size.height - step).abs() < 0.51
            && (second.origin.y - first.origin.y - step).abs() < 0.51,
        "the draft must use the composer line height with emoji and symbols"
    );
    assert!(
        (x - 23.2).abs() < 0.6 && (y - x).abs() < 0.6,
        "task bodies need the shared list gutter"
    );
}

fn check_wrapped_item(editor: &NSTextView) {
    // SAFETY: The editor contains an ASCII task with at least two visual lines.
    unsafe {
        let layout = editor.layoutManager().expect("task layout");
        let container = editor.textContainer().expect("task container");
        let mut row = NSRange::new(0, 0);
        let start = layout.glyphIndexForCharacterAtIndex(6);
        let first = layout.lineFragmentRectForGlyphAtIndex_effectiveRange(start, &mut row);
        let next = row.location + row.length;
        assert!(
            next < layout.numberOfGlyphs(),
            "expected a soft wrap in the task"
        );
        let second =
            layout.lineFragmentRectForGlyphAtIndex_effectiveRange(next, std::ptr::null_mut());
        let x = |glyph| {
            layout
                .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
                .origin
                .x
        };
        println!(
            "AppKit task wrap at {next} starts {} and {}",
            x(start),
            x(next)
        );
        assert!(
            (x(start) - x(next)).abs() < 0.51 && (x(next) - 23.2).abs() < 0.51,
            "a wrapped task must align under its body"
        );
        assert!(
            (second.origin.y
                - first.origin.y
                - f64::from(bruhs_ui::tokens::CHAT_COMPOSER_LINE_HEIGHT))
            .abs()
                < 0.51
        );
    }
}

fn check_shortcut() {
    let window = test_window();
    let editor = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    let edit = |value: &str| {
        // SAFETY: The replacement covers the live main-thread editor's full UTF-16 range.
        unsafe {
            editor.insertText_replacementRange(
                &NSString::from_str(value),
                NSRange::new(0, editor.string().length()),
            );
        }
    };
    let undo = editor.undoManager().expect("composer undo");
    let capture = |name: &str| {
        if let Some(path) = std::env::var_os("PEEL_DRAFT_CAPTURE") {
            let path = PathBuf::from(path);
            super::mac::save_view(&editor, &path.join(name));
            let viewport = editor.enclosingScrollView().expect("viewport");
            super::mac::save_view(&viewport, &path.join(format!("visible-{name}")));
        }
    };
    let wrapped = format!("- [ ] {}done", "carrot ".repeat(15));
    edit(&wrapped);
    check_wrapped_item(&editor);
    capture("wrapped.png");
    let original = window.contentView().expect("content").bounds().size;
    let wide = editor.bounds().size.width;
    let selected = NSRange::new(6, 6);
    editor.setSelectedRange(selected);
    window.setContentSize(objc2_foundation::NSSize::new(590., 740.));
    assert!(editor.bounds().size.width < wide);
    check_wrapped_item(&editor);
    capture("wrapped-narrow.png");
    assert_eq!(editor.selectedRange(), selected);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    window.setContentSize(original);
    assert_eq!(editor.selectedRange(), selected);
    assert_eq!(editor.string().to_string(), wrapped);
    let snippet = format!("```js\nconst label = '{}';\n```", "a".repeat(43));
    edit(&snippet);
    let language = control(&window, "draft-header-0");
    assert!(language.frame().origin.x > wide * 0.5);
    let chosen = NSRange::new(snippet.find("label").expect("variable"), 5);
    editor.setSelectedRange(chosen);
    for width in [590., 460., original.width] {
        window.setContentSize(objc2_foundation::NSSize::new(width, original.height));
        assert_eq!(draft(&window), editor);
        assert_eq!(control(&window, "draft-header-0"), language);
        assert_eq!(
            language.frame().origin.x > editor.bounds().size.width * 0.5,
            width == original.width
        );
        assert_eq!(editor.selectedRange(), chosen);
        assert_eq!(editor.string().to_string(), snippet);
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        capture(&format!("snippet-{width}.png"));
        let viewport = editor.enclosingScrollView().expect("composer viewport");
        assert!(
            editor.bounds().size.height <= viewport.frame().size.height + 0.5,
            "unexpected scrollbar at {width}: editor {:?}, viewport {:?}",
            editor.bounds(),
            viewport.frame()
        );
    }
    println!("AppKit live code selection and menu placement survived narrow widths");
    let deep = (0..11)
        .map(|depth| format!("{}- [ ] Child", "  ".repeat(depth)))
        .collect::<Vec<_>>()
        .join("\n");
    edit(&deep);
    let last_indent = || {
        // SAFETY: The draft is nonempty and the final character is part of a list paragraph.
        unsafe {
            let storage = editor.textStorage().expect("storage");
            storage
                .attribute_atIndex_effectiveRange(
                    objc2_app_kit::NSParagraphStyleAttributeName,
                    storage.length() - 1,
                    std::ptr::null_mut(),
                )
                .expect("list style")
                .downcast::<objc2_app_kit::NSParagraphStyle>()
                .expect("paragraph")
                .headIndent()
        }
    };
    let initial = last_indent();
    window.setContentSize(objc2_foundation::NSSize::new(460., 740.));
    let narrow = last_indent();
    println!("AppKit resized list indent {initial} to {narrow}");
    assert!(
        initial > narrow && narrow > 0.,
        "a resized list must leave room for its body"
    );
    window.setContentSize(original);
    assert!((initial - last_indent()).abs() < 0.5);
    assert_eq!(editor.string().to_string(), deep);
    assert_eq!(draft(&window), editor);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    edit("");
    let table = control(&window, "threads");
    let shortcut = |key, code, shift| {
        assert!(super::mac::shortcut(&window, key, code, shift));
        assert_eq!(draft(&window), editor);
        assert_eq!(control(&window, "threads"), table);
        assert!(window.firstResponder().as_deref() == Some(&*editor));
    };
    let rich = "- [x] 🍊 **Bold** and *italic*\n- [ ] Review ~~obsolete~~ and `code`";
    edit(rich);
    undo.undo();
    undo.redo();
    let code = rich[..rich.find("code").expect("inline code")]
        .encode_utf16()
        .count();
    let code_rect = || {
        // SAFETY: The first code character is inside the unmodified editor storage.
        unsafe {
            editor
                .firstRectForCharacterRange_actualRange(NSRange::new(code, 1), std::ptr::null_mut())
        }
    };
    editor.setSelectedRange(NSRange::new(editor.string().length(), 0));
    let exposed = code_rect();
    capture("code.png");
    let selection = NSRange::new(6, 2);
    editor.setSelectedRange(selection);
    let concealed = code_rect();
    assert!(
        concealed.size.width > 0. && exposed.origin.x > concealed.origin.x,
        "the code span must move with its hidden opening backtick"
    );
    capture("draft.png");
    assert!(
        (editor.bounds().size.height - editor.visibleRect().size.height).abs() < 0.51,
        "two rich rows must fit without a scrollbar"
    );
    check_draft_lines(&editor, rich);
    // SAFETY: The attached editor owns the layout manager for this main-thread probe.
    let layout = unsafe { editor.layoutManager() }.expect("composer layout");
    // SAFETY: Both offsets point into the live editor's UTF-16 storage and the keys are AppKit constants.
    unsafe {
        let storage = editor.textStorage().expect("composer storage");
        for (needle, key) in [
            ("obsolete", objc2_app_kit::NSStrikethroughStyleAttributeName),
            ("code", objc2_app_kit::NSBackgroundColorAttributeName),
        ] {
            let offset = rich[..rich.find(needle).expect("styled word")]
                .encode_utf16()
                .count();
            assert!(
                storage
                    .attribute_atIndex_effectiveRange(key, offset, std::ptr::null_mut())
                    .is_some(),
                "missing {key} for {needle}"
            );
        }
    }
    let hidden = |at| {
        layout
            .propertyForGlyphAtIndex(layout.glyphIndexForCharacterAtIndex(at))
            .contains(objc2_app_kit::NSGlyphProperty::ControlCharacter)
    };
    assert!(
        hidden(0) && hidden(1) && hidden(2) && hidden(4),
        "composer still draws the raw task prefix and brackets"
    );
    assert!(!hidden(3));
    assert!(hidden(code - 1) && hidden(code + 4));
    assert!(
        hidden(9) && hidden(10),
        "inactive bold delimiters still visible"
    );
    editor.setSelectedRange(NSRange::new(12, 0));
    capture("bold.png");
    assert!(
        !hidden(9) && !hidden(10),
        "caret did not reveal source delimiters"
    );
    editor.setSelectedRange(selection);
    assert!(hidden(9) && hidden(10));
    assert_eq!(editor.string().to_string(), rich);
    editor.setSelectedRange(NSRange::new(0, editor.string().length()));
    let board = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
    let types = editor.writablePasteboardTypes();
    // SAFETY: This private pasteboard receives the editor's selection immediately.
    let string = unsafe {
        board.declareTypes_owner(&types, None);
        objc2_app_kit::NSPasteboardTypeString
    };
    assert!(editor.writeSelectionToPasteboard_types(&board, &types));
    let copied = board.stringForType(string).expect("copied draft");
    board.clearContents();
    assert_eq!(copied.to_string(), rich);
    edit("");
    undo.undo();
    undo.redo();
    let tasks = "- [x] 🍊\n- [ ] Review";
    let checked = "- [x] 🍊\n- [x] Review";
    edit(tasks);
    undo.undo();
    undo.redo();
    let selection = NSRange::new(6, 2);
    editor.setSelectedRange(selection);
    let marker = tasks[..tasks.find("[ ]").expect("unchecked marker")]
        .encode_utf16()
        .count();
    click_task(&window, &editor, marker + 1);
    assert_eq!(
        editor.string().to_string(),
        checked,
        "draft checkbox click did not toggle the second task"
    );
    assert_eq!(editor.selectedRange(), selection);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    undo.undo();
    assert_eq!(editor.string().to_string(), tasks);
    undo.redo();
    assert_eq!(editor.string().to_string(), checked);
    editor.setSelectedRange(selection);
    click_task(&window, &editor, marker + 1);
    assert_eq!(editor.string().to_string(), tasks);
    assert_eq!(editor.selectedRange(), selection);
    click_task(&window, &editor, marker + 3);
    assert_eq!(
        editor.string().to_string(),
        tasks,
        "adjacent space toggled the task"
    );
    assert_ne!(
        editor.selectedRange(),
        selection,
        "ordinary mouse selection with key window {}",
        window.isKeyWindow()
    );
    println!("AppKit draft task toggles, Unicode selection, adjacent click, undo and redo passed");
    edit("");
    undo.undo();
    undo.redo();
    edit("猫 draft");
    undo.undo();
    assert!(editor.string().is_empty());
    undo.redo();
    assert_eq!(editor.string().to_string(), "猫 draft");
    editor.setSelectedRange(NSRange::new(0, 1));
    shortcut("b", 11, false);
    assert_eq!(editor.string().to_string(), "**猫** draft");
    assert_eq!(editor.selectedRange(), NSRange::new(2, 1));
    undo.undo();
    assert_eq!(editor.string().to_string(), "猫 draft");
    undo.redo();
    assert_eq!(editor.string().to_string(), "**猫** draft");
    editor.setSelectedRange(NSRange::new(2, 1));
    shortcut("b", 11, false);
    assert_eq!(editor.string().to_string(), "猫 draft");
    assert_eq!(editor.selectedRange(), NSRange::new(0, 1));
    shortcut("i", 34, false);
    assert_eq!(editor.string().to_string(), "*猫* draft");
    edit("🍊 café");
    for (key, code, shift, delimiter) in [("s", 1, true, "~~"), ("e", 14, false, "`")] {
        editor.setSelectedRange(NSRange::new(3, 4));
        shortcut(key, code, shift);
        assert_eq!(
            editor.string().to_string(),
            format!("🍊 {delimiter}café{delimiter}")
        );
        assert_eq!(editor.selectedRange(), NSRange::new(3 + delimiter.len(), 4));
        shortcut(key, code, shift);
        assert_eq!(editor.string().to_string(), "🍊 café");
    }
    edit("");
    undo.removeAllActions();
    shortcut("b", 11, false);
    assert!(editor.string().is_empty());
    edit("猫");
    assert_eq!(
        editor.string().to_string(),
        "**猫**",
        "pending bold was dropped"
    );
    assert_eq!(editor.selectedRange(), NSRange::new(3, 0));
    shortcut("b", 11, false);
    assert_eq!(editor.selectedRange(), NSRange::new(5, 0));
    edit("");
    undo.removeAllActions();
    shortcut("b", 11, false);
    // SAFETY: The focused main-thread editor is empty and the committed string replaces the three marked units.
    unsafe {
        editor.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("mao"),
            NSRange::new(3, 0),
            NSRange::new(0, 0),
        );
        assert!(NSTextInputClient::hasMarkedText(&*editor));
        super::mac::shortcut(&window, "b", 11, false);
        assert!(NSTextInputClient::hasMarkedText(&*editor));
        assert_eq!(editor.string().to_string(), "mao");
        editor.insertText_replacementRange(&NSString::from_str("猫"), NSRange::new(0, 3));
    }
    assert_eq!(
        editor.string().to_string(),
        "**猫**",
        "pending mark lost on IME commit"
    );
    undo.undo();
    assert!(
        editor.string().is_empty(),
        "IME formatting must undo as one action"
    );
    shortcut("i", 34, false);
    // SAFETY: The marked range is inside this live, empty main-thread editor.
    unsafe {
        editor.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("犬"),
            NSRange::new(1, 0),
            NSRange::new(0, 0),
        );
        NSTextInputClient::unmarkText(&*editor);
    }
    assert_eq!(
        editor.string().to_string(),
        "*犬*",
        "pending mark lost on unmark"
    );
    undo.undo();
    assert!(editor.string().is_empty(), "unmark must undo as one action");
    println!("AppKit rich composer shortcut, selection, undo and pending marks passed");
    edit("first\nsecond🍊line");
    editor.setSelectedRange(NSRange::new(12, 2));
    enter(&window);
    assert_eq!(
        editor.string().to_string(),
        "first\nsecond\nline",
        "Return sent the draft"
    );
    assert_eq!(editor.selectedRange(), NSRange::new(13, 0));
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert!(super::mac::shortcut(&window, "\r", 36, false));
    assert_eq!(editor.string().length(), 0);
    edit("one\ntwo");
    enter(&window);
    assert_eq!(editor.string().to_string(), "one\ntwo\n");
    assert!(super::mac::find_control(&window, "queued").is_none());
    assert!(super::mac::shortcut(&window, "\r", 36, false));
    let queue = control(&window, "queued")
        .downcast::<NSTableView>()
        .expect("queued follow-up");
    assert_eq!(queue.numberOfRows(), 1);
    edit("single line");
    enter(&window);
    assert_eq!(queue.numberOfRows(), 2);
    assert_eq!(editor.string().length(), 0);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    println!("AppKit saved send shortcut preserved selection, newlines, queue and focus");
    quit();
}

struct Scratch(PathBuf);

impl bruhs_peel::chat::ScratchHost for Scratch {
    fn managed(&self, path: &std::path::Path) -> bool {
        path.parent() == Some(&self.0)
    }

    fn create(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.0.join(id);
        std::fs::create_dir_all(&path).map_err(|error| error.to_string())?;
        Ok(path)
    }
}

fn scratch(dir: PathBuf) -> io::Result<()> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let root = dir.canonicalize()?;
    let store = root.join("desktop-state.json");
    let folders = root.join("scratch");
    std::fs::write(&store, r#"{"threads":[]}"#)?;
    let model = desktop_with_files(
        Some(&root),
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_scratch(Scratch(folders.clone()))
            .with_live_store(store.clone()),
        move |request| {
            assert_eq!(request.prompt, "inspect scratch");
            assert!(!request.project_scoped);
            assert_eq!(
                request.project_path.as_deref(),
                folders.join(&request.thread_id).to_str()
            );
            println!("AppKit scratch turn used its managed folder");
            Box::new(Running([Event::Done].into()))
        },
    )?;
    DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(|| {
            let window = test_window();
            press(&window, "new");
            let field = window
                .firstResponder()
                .expect("search focus")
                .downcast::<NSTextView>()
                .expect("field editor");
            // SAFETY: The main-thread command picker just mounted with an empty query.
            unsafe {
                field
                    .insertText_replacementRange(&NSString::from_str("scratch"), NSRange::new(0, 0))
            };
            let list = control(&window, "command-results")
                .downcast::<NSTableView>()
                .expect("picker");
            assert_eq!(list.numberOfRows(), 1);
            enter(&window);
            wait_for_scratch(store, None, 0);
        })
        .is_err()
        {
            std::process::exit(1)
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

fn wait_for_scratch(store: PathBuf, first: Option<String>, step: usize) {
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&store).expect("read workspace"))
            .expect("decode workspace");
    let id = doc["active_thread_id"].as_str().unwrap_or_default();
    let ready = doc["threads"].as_array().expect("threads").iter().any(|t| {
        t["id"] == id
            && t["run_locked"] == true
            && t["worktree_path"] == t["project_path"]
            && t["worktree_path"]
                .as_str()
                .is_some_and(|path| std::path::Path::new(path).ends_with(id))
    });
    if ready && first.as_deref() != Some(id) {
        let window = test_window();
        let editor = draft(&window);
        assert!(window.firstResponder().as_deref() == Some(&*editor));
        assert_eq!(editor.string().length(), 0);
        if first.is_some() {
            println!("AppKit scratch picker, Command-N, saved paths and focus passed");
            return quit();
        }
        // SAFETY: The focused main-thread editor is empty in this new conversation.
        unsafe {
            editor.insertText_replacementRange(
                &NSString::from_str("inspect scratch"),
                NSRange::new(0, 0),
            )
        };
        enter(&window);
        assert_eq!(editor.string().length(), 0);
        assert!(super::mac::shortcut(&window, "n", 45, false));
        return wait_for_scratch(store, Some(id.to_owned()), 0);
    }
    assert!(step < 250, "scratch chat did not save");
    DispatchQueue::main()
        .after(
            DispatchTime::try_from(Duration::from_millis(20)).expect("delay"),
            move || {
                if std::panic::catch_unwind(|| wait_for_scratch(store, first, step + 1)).is_err() {
                    std::process::exit(1)
                }
            },
        )
        .expect("schedule scratch check");
}
