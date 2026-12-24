#[path = "transcript/cards.rs"]
mod cards;
#[path = "transcript/matched.rs"]
mod matched;
#[path = "transcript/opened.rs"]
mod opened;
#[path = "transcript/reading.rs"]
mod reading;
#[path = "transcript/snippet.rs"]
mod snippet;
use super::{
    align,
    creation::{capture, replace},
    mac::{control, draft, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{agent::DEFAULT_AGENT_MODEL, logic::transcript::ToolCall};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, Event, FileStore, Turn};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSTextView};
use objc2_foundation::{NSPoint, NSRange};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    path::PathBuf,
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

fn click_disclosure(window: &objc2_app_kit::NSWindow, button: &NSButton) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    let frame = button.bounds();
    let point = button.convertPoint_toView(
        NSPoint::new(frame.size.width - 6., frame.size.height / 2.),
        None,
    );
    let hit = window
        .contentView()
        .expect("content")
        .hitTest(point)
        .expect("activity hit");
    assert!(
        hit.isDescendantOf(button),
        "the chevron at {point:?} must hit the disclosure"
    );
    let mouse = |kind| {
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 1, 1, 1.,
        ).expect("disclosure click")
    };
    window.postEvent_atStart(&mouse(NSEventType::LeftMouseUp), true);
    window.sendEvent(&mouse(NSEventType::LeftMouseDown));
}

#[derive(Default)]
struct Stream {
    events: VecDeque<Event>,
    waker: Option<Waker>,
    started: Option<Instant>,
    batch: usize,
}

thread_local! {static STREAM:RefCell<Stream>=RefCell::default();}

struct Provider;
impl Turn for Provider {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Event> {
        STREAM.with_borrow_mut(|stream| {
            stream.waker = Some(cx.waker().clone());
            let Some(event) = stream.events.pop_front() else {
                return Poll::Pending;
            };
            stream.started.get_or_insert_with(Instant::now);
            if stream.events.is_empty() {
                let start = stream.started.take().expect("batch clock");
                stream.batch += 1;
                let batch = stream.batch;
                DispatchQueue::main().exec_async(move || {
                    let window = test_window();
                    window.contentView().expect("test window").displayIfNeeded();
                    println!(
                        "Transcript batch {batch} poll to display {} μs",
                        start.elapsed().as_micros()
                    );
                });
            }
            Poll::Ready(event)
        })
    }
}

fn emit(events: impl IntoIterator<Item = Event>) {
    let wake = STREAM.with_borrow_mut(|s| {
        assert!(s.events.is_empty(), "previous batch pending");
        s.events.extend(events);
        s.waker.take().expect("waiting for synthetic provider")
    });
    wake.wake();
}

fn tool(id: &str, tool: &str, input: serde_json::Value) -> Event {
    Event::Tool(ToolCall {
        id: id.into(),
        tool: tool.into(),
        input,
        output: None,
        is_error: false,
        text_offset: None,
    })
}

struct Driver {
    root: bruhs_os::temp::TempDir,
    output: PathBuf,
    scene: String,
    thinking_y: std::sync::OnceLock<f64>,
    deadline: Instant,
}

impl Driver {
    fn run(self, i: usize) {
        let result = std::panic::catch_unwind(|| self.step(i));
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(110)).expect("frame"),
                    move || self.run(next),
                )
                .expect("schedule transcript");
            return;
        }
        if result.is_ok() {
            println!("AppKit live transcript passed {}", self.scene);
        }
        drop(self.root);
        std::process::exit(i32::from(result.is_err()));
    }

    fn step(&self, i: usize) -> Option<usize> {
        assert!(Instant::now() < self.deadline, "stalled at {i}");
        let window = test_window();
        let w = &*window;
        let automatic = self.scene.ends_with("-auto");
        let width = self
            .scene
            .trim_end_matches("-tail")
            .trim_end_matches("-auto");
        let save = |name: &str| capture(w, &self.output, &format!("general-{width}-{name}"));
        if automatic && !matched::ready(w, width, i) {
            return Some(i);
        }
        if i == 0 {
            if self.scene.contains("-zoom") {
                for _ in 0..3 {
                    assert!(shortcut(w, "=", 24, false));
                }
                let content = w.contentView().expect("content");
                let zoom = content.frame().size.width / content.bounds().size.width;
                println!("Transcript zoom {zoom:.2}");
                assert!(zoom > 1.2, "zoom stayed at {zoom}");
            }
            if automatic {
                super::window_image::prepare_timed_scene(w);
            }
            replace(&draft(w), "Review the fruit counter.");
            press(w, "send");
            return Some(1);
        }
        let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
        let content = w.contentView().expect("content");
        content.displayIfNeeded();
        align::check(&view, &format!("{} step {i}", self.scene));
        if self.scene != "wide-fit" {
            align::check_chevrons(&view, &format!("{} step {i}", self.scene));
        }
        let text = view.string().to_string();
        let scroll = view.enclosingScrollView().expect("scroll");
        let jump = scroll
            .subviews()
            .to_vec()
            .into_iter()
            .find(|v| {
                v.accessibilityIdentifier()
                    .is_some_and(|id| id.to_string() == "scroll-to-end")
            })
            .expect("jump control")
            .downcast::<NSButton>()
            .expect("jump button");
        let distance = || {
            view.bounds().size.height - view.visibleRect().origin.y - view.visibleRect().size.height
        };
        let label = |key: &str| {
            NSAccessibility::accessibilityLabel(&*control(w, key))
                .expect("action name")
                .to_string()
        };
        let action = |suffix: &str| {
            view.subviews()
                .to_vec()
                .into_iter()
                .filter_map(|v| v.downcast::<NSButton>().ok())
                .find(|b| {
                    b.accessibilityLabel()
                        .is_some_and(|name| name.to_string().ends_with(suffix))
                })
                .unwrap_or_else(|| panic!("missing {suffix:?} in {text:?}"))
        };
        let select = || {
            let at = text.find("🍊").expect("emoji");
            NSRange::new(text[..at].encode_utf16().count(), 2)
        };
        let long = self.scene.ends_with("-tail");
        let resize = self.scene == "wide-fit";
        match i {
            1 => {
                assert!(jump.isHidden());
                if !long {
                    let pending = control(w, "working-thinking");
                    let frame = pending.convertRect_toView(pending.bounds(), Some(&view));
                    self.thinking_y
                        .set(frame.origin.y)
                        .expect("one pending turn");
                    save("pending");
                }
                emit([
                    Event::Thinking("Reviewing the local fixture.".into()),
                    Event::Text(snippet::initial(resize)),
                    tool(
                        "read",
                        "Read",
                        serde_json::json!({"file_path":"src/fruit.rs"}),
                    ),
                ]);
            }
            2 => {
                assert_eq!(label("copy-snippet-0"), "Copy Rust code so far");
                assert!(
                    text.contains("Thought process") && text.contains("Reading"),
                    "{text}"
                );
                if !long {
                    save("progress");
                    snippet::check(w, &view);
                    let thought = action("Thought process, expand activity");
                    let frame = thought.convertRect_toView(thought.bounds(), Some(&view));
                    let previous = self.thinking_y.get().expect("pending row");
                    println!("First response {frame:?}, pending y={previous}");
                    assert!(
                        (frame.origin.y - previous).abs() <= 6.,
                        "Thinking jumped when the reply began"
                    );
                }
                emit([
                    Event::Output {
                        id: "read".into(),
                        text: "const ORANGE: u32 = 7;".into(),
                        error: false,
                    },
                    Event::Text("\nlet count = 7;\n```\n\nThe total is **seven**.".into()),
                    tool(
                        "check",
                        "Bash",
                        serde_json::json!({"command":"cargo test","description":"Verify the count"}),
                    ),
                ]);
            }
            3 => {
                assert!(
                    text.find("seven").expect("answer") < text.find("Read ").expect("activity")
                );
                assert_eq!(label("copy-snippet-0"), "Copy Rust code");
                if long {
                    emit([Event::Text(
                        (0..32)
                            .map(|n| format!("\n\nParagraph {n} from the synthetic orchard log."))
                            .collect(),
                    )]);
                    return Some(6);
                }
                save("activity");
                snippet::check(w, &view);
                if resize {
                    assert!(w.makeFirstResponder(Some(&view)));
                    view.setSelectedRange(select());
                    snippet::press_wrap(w);
                    return Some(10);
                }
                if !automatic {
                    let wrap = label("wrap-snippet-0");
                    press(w, "wrap-snippet-0");
                    assert_ne!(label("wrap-snippet-0"), wrap);
                    press(w, "wrap-snippet-0");
                    assert_eq!(label("wrap-snippet-0"), wrap);
                }
                emit([
                    Event::Output {
                        id: "check".into(),
                        text: "Tests passed.".into(),
                        error: false,
                    },
                    Event::Output {
                        id: "detached".into(),
                        text: "A follow-up check failed.".into(),
                        error: true,
                    },
                ]);
            }
            4 => {
                save("orphan");
                let title = "Used Tool result (failed)";
                assert!(text.contains(title));
                let result = action("Used Tool result (failed), expand activity");
                assert!(!result.isAccessibilityExpanded());
                let frame = result.frame();
                let right = frame.origin.x + frame.size.width;
                let inset = view.textContainerInset().width;
                let edge = view.bounds().size.width - inset;
                println!("Activity target {frame:?}, reading edge {edge}, inset {inset}");
                assert!(
                    (edge - right).abs() < 16.,
                    "disclosure does not reach the reading edge"
                );
                assert!(frame.size.width > (edge - inset) * 0.7);
                assert!(view
                    .accessibilityChildren()
                    .is_some_and(|children| children.iter().any(|child| child
                        .downcast_ref::<NSButton>()
                        .is_some_and(|b| std::ptr::eq(b, &*result)))));
                if automatic {
                    assert!(w.makeFirstResponder(Some(&view)));
                    view.setSelectedRange(select());
                    emit([Event::Done]);
                    return Some(5);
                }
                assert!(result.accessibilityPerformPress());
                let expanded = action("Used Tool result (failed), collapse activity");
                assert!(expanded.isAccessibilityExpanded());
                assert!(view
                    .string()
                    .to_string()
                    .contains("A follow-up check failed."));
                save("expanded");
                assert!(expanded.accessibilityPerformPress());
                assert!(!view
                    .string()
                    .to_string()
                    .contains("A follow-up check failed."));
                let closed = action("Used Tool result (failed), expand activity");
                click_disclosure(w, &closed);
                assert!(view
                    .string()
                    .to_string()
                    .contains("A follow-up check failed."));
                let opened = action("Used Tool result (failed), collapse activity");
                assert!(opened.isAccessibilityExpanded() && opened.accessibilityPerformPress());
                assert!(!view
                    .string()
                    .to_string()
                    .contains("A follow-up check failed."));
                let group = action("Read 1 file, ran 1 command and used 1 tool, collapse activity");
                assert!(group.isAccessibilityExpanded());
                println!(
                    "Work summary {width} {:?}, text inset {inset}",
                    group.frame()
                );
                assert!(group.frame().size.height <= 28., "work summary wrapped");
                assert!(group.accessibilityPerformPress());
                assert!(!view.string().to_string().contains(title));
                save("collapsed");
                let closed = action("Read 1 file, ran 1 command and used 1 tool, expand activity");
                assert!(!closed.isAccessibilityExpanded());
                assert!(closed.accessibilityPerformPress());
                assert!(view.string().to_string().contains(title));
                assert!(w.makeFirstResponder(Some(&view)));
                view.setSelectedRange(select());
                emit([Event::Done]);
            }
            5 => {
                assert!(find_control(w, "working-status").is_none());
                assert_eq!(
                    view.selectedRange(),
                    select(),
                    "preserve code selection as activity moves"
                );
                assert!(
                    text.find("Thought process").expect("thinking")
                        < text.find("I found").expect("answer")
                );
                view.setSelectedRange(NSRange::new(0, 0));
                let title = control(w, "title")
                    .downcast::<objc2_app_kit::NSTextField>()
                    .expect("chat title");
                assert_eq!(
                    title.lineBreakMode(),
                    objc2_app_kit::NSLineBreakMode::ByTruncatingTail
                );
                assert_eq!(title.stringValue().to_string(), "Review the fruit counter.");
                let hint = "Review the fruit counter.\nDouble click to rename";
                assert_eq!(label("title"), hint);
                assert_eq!(title.toolTip().expect("title tooltip").to_string(), hint);
                super::turns::hover_reply(w, "Review the fruit counter.");
                save("done");
                let summary = if automatic {
                    "Read 1 file, ran 1 command and used 1 tool, expand activity"
                } else {
                    "Read 1 file, ran 1 command and used 1 tool, collapse activity"
                };
                assert_eq!(action(summary).isAccessibilityExpanded(), !automatic);
                let thought = action("Thought process, expand activity").frame();
                let work = action(summary).frame();
                let separation = work.origin.y - thought.origin.y;
                println!("Completed heading separation {separation} pt");
                assert!(
                    (32. ..=36.).contains(&separation),
                    "activity row spacing {separation}"
                );
                if !self.scene.starts_with("compact-zoom") {
                    let threads = control(w, "threads")
                        .downcast::<objc2_app_kit::NSTableView>()
                        .expect("threads");
                    assert_eq!(threads.selectedRow(), 0, "the latest turn must be first");
                }
                assert_eq!(text.contains("Used Tool result (failed)"), !automatic);
                super::turns::hover_reply(w, "The total is seven");
                for name in ["Copy response", "Export reply", "Fork from this response"] {
                    let button = action(name);
                    assert!(button.isAccessibilityElement() && !button.isHidden());
                    assert_eq!(
                        button.toolTip().expect("reply action hint").to_string(),
                        name
                    );
                    assert_eq!(button.image().expect("reply icon").size().width, 14.);
                }
                save("actions");
                super::turns::hover_reply(w, "Review the fruit counter.");
                let copy = action("Copy response");
                assert!(copy.image().is_none() && copy.toolTip().is_none());
                assert!(w.makeFirstResponder(Some(&copy)));
                assert!(copy.image().is_some());
                assert!(w.makeFirstResponder(Some(&view)));
                return None;
            }
            6 => {
                assert!(
                    distance().abs() < 1. && jump.isHidden(),
                    "tail {}",
                    distance()
                );
                save("tail");
                assert!(w.makeFirstResponder(Some(&view)));
                view.scrollPoint(NSPoint::new(0., 0.));
                content.displayIfNeeded();
                assert!(!jump.isHidden());
                assert_eq!(
                    jump.accessibilityLabel().expect("jump label").to_string(),
                    "Scroll to end"
                );
                let frame = jump.frame();
                assert!(
                    (frame.origin.x + frame.size.width / 2. - scroll.bounds().size.width / 2.)
                        .abs()
                        <= 1.
                );
                assert_eq!(frame.size.height, 28.);
                save("earlier");
                view.setSelectedRange(select());
                emit([Event::Text("\n\nMore fruit".into())]);
            }
            7 => {
                assert_eq!(view.selectedRange(), select());
                assert!(view.visibleRect().origin.y.abs() < 1.);
                let bottom = view.bounds().size.height - view.visibleRect().size.height;
                view.scrollPoint(NSPoint::new(0., bottom - 100.));
                assert!(jump.isHidden());
                view.scrollPoint(NSPoint::new(0., bottom - 101.));
                assert!(!jump.isHidden());
                assert!(w.makeFirstResponder(Some(&jump)));
                assert!(jump.accessibilityPerformPress());
                assert!(
                    w.firstResponder().as_deref() == Some(&*view),
                    "jump must return focus to the transcript"
                );
                assert!(!jump.accessibilityPerformPress());
                assert!(jump.isHidden() && distance().abs() < 1.);
                emit([Event::Text("\n\nLast fruit".into())]);
            }
            8 => {
                assert!(text.contains("Last fruit"));
                assert!(distance().abs() < 1. && jump.isHidden());
                emit([Event::Done]);
            }
            9 => {
                assert!(distance().abs() < 1. && jump.isHidden());
                return None;
            }
            10..=12 => {
                assert_eq!(view.selectedRange(), select());
                assert_eq!(label("wrap-snippet-0"), "Unwrap Rust code");
                snippet::check(w, &view);
                if i == 12 {
                    #[cfg(feature = "test-support")]
                    snippet::copy(w, &view);
                    assert!(w.firstResponder().as_deref() == Some(&view));
                    save("restored");
                    return None;
                }
                save(if i == 10 { "before-resize" } else { "narrow" });
                w.setContentSize(objc2_foundation::NSSize::new(
                    if i == 10 { 680. } else { 1280. },
                    720.,
                ));
            }
            _ => unreachable!(),
        }
        Some(i + 1)
    }
}

pub(super) fn run(output: PathBuf, scene: String) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop-state.json");
    let mut threads = vec![];
    let updated = bruhs_models::EpochMs::now()
        .as_millis()
        .saturating_sub(1_000);
    for (i, name) in ["", "Orchard", "Harbor"].into_iter().enumerate() {
        let folder = root
            .path()
            .join(if name.is_empty() { "General" } else { name });
        fs::create_dir(&folder)?;
        threads.push(serde_json::json!({"id":format!("native-thread-{i:06}"),
            "title":(["New thread","Review release","Check logs"][i]),
            "project_name":name,"project_path":folder.canonicalize()?,"model_id":DEFAULT_AGENT_MODEL,
            "permission_mode":"default","updated_at_ms":updated,"pinned":false,"messages":[]}));
    }
    fs::write(&path,serde_json::json!({"threads":threads,"permission_mode":"default","current_model":DEFAULT_AGENT_MODEL}).to_string())?;
    let files = FileStore::new(|_, _| unreachable!(), |_| false)
        .with_window_capture(|| panic!("no capture"), |_| unreachable!());
    let services = crate::chat::with_tools(DesktopServices::new(files, crate::chat::dictation()))
        .with_shortcuts(crate::chat::voice_shortcuts())
        .with_voice(crate::chat::hold_to_talk())
        .with_live_store(path.clone())
        .with_desktop_workspace(path);
    let services = if scene.ends_with("-light-cards") {
        services.with_appearance(&serde_json::json!({"scheme": "light"}))
    } else {
        services
    };
    let model = desktop_with_files(
        Some(root.path()),
        None,
        DEFAULT_AGENT_MODEL.into(),
        |_| Ok(Default::default()),
        None,
        services,
        |_| Box::new(Provider),
    )?;
    if scene.contains("-read") || scene.contains("-grow") {
        let width = if scene.starts_with("wide") { 1280 } else { 680 };
        peel::assume_key_window(true);
        schedule_driver(false, move || reading::run(root, output, scene));
        return peel::run("Peel checks", width, 720, model);
    }
    let (width, height) = if scene.starts_with("wide") {
        (1280, 820)
    } else {
        (680, 720)
    };
    if scene.ends_with("-cards") {
        peel::assume_key_window(true);
        schedule_driver(false, move || cards::run(root, output, scene));
        return peel::run("Peel checks", width, height, model);
    }
    if scene.ends_with("-open") {
        peel::assume_key_window(true);
        schedule_driver(false, move || opened::run(root, output, scene));
        return peel::run("Peel checks", width, height, model);
    }
    let driver = Driver {
        root,
        output,
        scene,
        thinking_y: std::sync::OnceLock::new(),
        deadline: Instant::now() + Duration::from_secs(19),
    };
    peel::assume_key_window(true);
    schedule_driver(false, move || driver.run(0));
    peel::run("Peel checks", width, height, model)
}
