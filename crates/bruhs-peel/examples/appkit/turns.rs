use super::mac::{control, draft, enter, save_window, schedule_driver, test_window};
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
        _ => Vec::new(),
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
            settle(directory, state, 0);
        });
        if result.is_err() {
            std::process::exit(1);
        }
    });
    peel::run("Peel checks", 1280, 900, model)
}

fn settle(directory: std::path::PathBuf, state: String, step: usize) {
    use dispatch2::{DispatchQueue, DispatchTime};
    if step < 30 {
        let next =
            DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
        DispatchQueue::main()
            .after(next, move || settle(directory, state, step + 1))
            .expect("schedule turn capture");
        return;
    }
    let window = test_window();
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join(format!("turn-{state}.png")));
    println!("AppKit {state} turn captured");
    std::process::exit(0);
}
