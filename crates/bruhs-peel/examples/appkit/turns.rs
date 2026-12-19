use super::mac::{control, draft, enter, press, save_window, schedule_driver, test_window};
use bruhs_models::logic::transcript::ToolCall;
use bruhs_peel::chat::{desktop, Event, Permission, Turn};
use objc2_app_kit::{NSTextInputClient, NSTextView};
use objc2_foundation::{NSRange, NSString};
use std::task::Poll;

struct Script(std::vec::IntoIter<Event>);

impl Turn for Script {
    fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<Event> {
        self.0.next().map_or(Poll::Pending, Poll::Ready)
    }
}

fn bash(id: &str, command: &str, output: Option<&str>, is_error: bool) -> Event {
    Event::Tool(ToolCall {
        id: id.into(),
        tool: "Bash".into(),
        input: serde_json::json!({ "command": command }),
        output: output.map(Into::into),
        text_offset: None,
        is_error,
    })
}

fn script(state: &str) -> Vec<Event> {
    match state {
        "live" => vec![
            Event::Thinking("Check the fixture before answering.".into()),
            bash("one", "cargo test -p fixture", Some("ok"), false),
            bash("two", "git status --short", None, false),
        ],
        "approval" => vec![
            bash("one", "ls", Some("Cargo.toml"), false),
            Event::Permission(Permission::new(
                "review".into(),
                "Bash",
                &serde_json::json!({"command":"rm -rf target/fixture"}),
                |_| std::future::ready(true),
            )),
        ],
        "failed" => vec![
            bash("one", "cargo build", Some("error: linker failed"), true),
            Event::Text("The build stopped before linking.".into()),
            Event::Failed("Provider error: the model is overloaded. Try again shortly.".into()),
        ],
        "limited" => vec![
            Event::Session(Some("fixture-session".into())),
            Event::Text("Started the task.".into()),
            Event::Limited(Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
                    + 7_200_000,
            )),
            Event::Failed("Claude AI usage limit reached".into()),
        ],
        "meta" => finished(84_000),
        "ring-normal" => finished(84_000),
        "ring-caution" => finished(160_000),
        "ring-warning" => finished(190_000),
        _ => Vec::new(),
    }
}

fn presses(state: &str) -> Vec<&'static str> {
    match state {
        "limited" => vec!["details-toggle", "detail-activity"],
        _ => Vec::new(),
    }
}

fn finished(context: u64) -> Vec<Event> {
    let usage = bruhs_models::api::UsageInfo {
        input_tokens: 12_400,
        output_tokens: 860,
        context_tokens: Some(context),
        ..Default::default()
    };
    vec![
        Event::Text("Committed as `4240f6bbf` on main.".into()),
        Event::Usage(usage),
        Event::Result {
            answer: String::new(),
            duration_ms: 3_000,
            usage: Some(usage),
        },
        Event::Done,
    ]
}

fn hover_reply(window: &objc2_app_kit::NSWindow, needle: &str) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    let reply = control(window, "reply")
        .downcast::<NSTextView>()
        .expect("transcript");
    let text = reply.string().to_string();
    let at = text.find(needle).expect("hover target");
    let start = text[..at].encode_utf16().count();
    // SAFETY: The range lies inside the transcript and a null actual range is allowed.
    let screen = unsafe {
        reply.firstRectForCharacterRange_actualRange(NSRange::new(start, 1), std::ptr::null_mut())
    };
    let rect = window.convertRectFromScreen(screen);
    let point = objc2_foundation::NSPoint::new(
        rect.origin.x + rect.size.width / 2.,
        rect.origin.y + rect.size.height / 2.,
    );
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved,
        point,
        NSEventModifierFlags::empty(),
        0.,
        window.windowNumber(),
        None,
        0,
        0,
        0.,
    )
    .expect("pointer event");
    // SAFETY: A main-thread NSTextView answers mouseMoved: with an NSEvent.
    unsafe {
        let _: () = objc2::msg_send![&*reply, mouseMoved: &*event];
    }
}

/// Capture one live turn state, `turn-<state>.png`, in `directory`.
pub fn run(directory: std::path::PathBuf, state: String) -> std::io::Result<()> {
    let events = script(&state);
    let mut once = Some(events);
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        Box::new(Script(once.take().unwrap_or_default().into_iter()))
    });
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let editor: objc2::rc::Retained<NSTextView> = draft(&window);
            assert!(window.makeFirstResponder(Some(&editor)));
            // SAFETY: The editor is a live NSTextView on the main thread and (0, 0) is a valid range in its empty storage.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("Check the fixture and report back"),
                    NSRange::new(0, 0),
                );
            }
            enter(&window);
            let _ = control(&window, "reply");
            let pending = presses(&state);
            settle(directory, state, pending, 0);
        });
        if result.is_err() {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 900, model)
}

fn settle(
    directory: std::path::PathBuf,
    state: String,
    mut pending: Vec<&'static str>,
    step: usize,
) {
    use dispatch2::{DispatchQueue, DispatchTime};
    if step < 30 {
        let next =
            DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
        DispatchQueue::main()
            .after(next, move || settle(directory, state, pending, step + 1))
            .expect("schedule turn capture");
        return;
    }
    let window = test_window();
    if !pending.is_empty() {
        press(&window, pending.remove(0));
        return settle(directory, state, pending, 0);
    }
    assert!(window.makeFirstResponder(None));
    if state == "meta" {
        save_window(&window, &directory.join("turn-meta-rest.png"));
        hover_reply(&window, "Committed");
        settle(directory, "meta-hover".into(), pending, 24);
        return;
    }
    save_window(&window, &directory.join(format!("turn-{state}.png")));
    println!("AppKit {state} turn captured");
    std::process::exit(0);
}
