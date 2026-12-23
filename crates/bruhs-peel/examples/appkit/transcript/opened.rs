use super::*;
use objc2_app_kit::NSWindow;

const THINKING: &str = "Reviewing the local fixture before counting. The orchard keeps two baskets, so I will read the counter first, then run its checks and compare both totals with the notes from last week.";
const REPLY: &str = "I found the **counter** in the orchard.\n\n```rust\nlet fruit = \"🍊\";\nlet count = 7;\n```\n\nThe total is **seven**.";
const GROUP: &str = "Read 1 file, ran 1 command and used 1 tool";
const THOUGHT: &str = "Thought process";
const ROWS: [(&str, &str, &str); 3] = [
    (
        "read",
        "Read src/fruit.rs",
        "const ORANGE: u32 = 7;\nconst PANDAN: u32 = 4;",
    ),
    (
        "command",
        "Ran cargo",
        "running 2 tests\ntest count ... ok\ntest total ... ok\nTests passed.",
    ),
    (
        "failed",
        "Used Tool result (failed)",
        "A follow-up check failed.",
    ),
];

fn output((id, _, text): (&str, &str, &str), error: bool) -> Event {
    Event::Output {
        id: id.into(),
        text: text.into(),
        error,
    }
}

fn toggle(w: &NSWindow, title: &str, open: bool) {
    let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
    let verb = if open { "expand" } else { "collapse" };
    let name = format!("{title}, {verb} activity");
    let row = view
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|child| child.downcast::<NSButton>().ok())
        .find(|button| {
            button
                .accessibilityLabel()
                .is_some_and(|label| label.to_string() == name)
        })
        .unwrap_or_else(|| panic!("missing {name:?} in {:?}", view.string().to_string()));
    assert_eq!(row.isAccessibilityExpanded(), !open);
    assert!(row.accessibilityPerformPress(), "press {name}");
}

pub(super) fn run(root: bruhs_os::temp::TempDir, folder: PathBuf, scene: String) {
    step(0, root, folder, scene);
}

fn step(i: usize, root: bruhs_os::temp::TempDir, folder: PathBuf, scene: String) {
    let result = std::panic::catch_unwind(|| advance(&test_window(), i, &folder, &scene));
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(110)).expect("frame"),
                move || step(next, root, folder, scene),
            )
            .expect("schedule opened activity");
        return;
    }
    if result.is_ok() {
        println!("AppKit opened activity passed {scene}");
    }
    drop(root);
    std::process::exit(i32::from(result.is_err()));
}

fn advance(w: &NSWindow, i: usize, folder: &std::path::Path, scene: &str) -> Option<usize> {
    let width = scene.trim_end_matches("-open");
    let shows = |text: &str| {
        let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
        align::check(&view, &format!("{scene} step {i}"));
        align::check_chevrons(&view, &format!("{scene} step {i}"));
        view.string().to_string().contains(text)
    };
    let save = |name: &str| {
        assert!(w.makeFirstResponder(None));
        super::super::turns::hover_reply(w, "Review the fruit counter.");
        w.contentView().expect("content").displayIfNeeded();
        capture(w, folder, &format!("general-{width}-{name}"));
    };
    match i {
        0 => {
            replace(&draft(w), "Review the fruit counter.");
            press(w, "send");
        }
        1 => {
            assert!(w.makeFirstResponder(None));
            let command = serde_json::json!({
                "command": "cargo test", "description": "Verify the count"
            });
            emit([
                Event::Thinking(THINKING.into()),
                Event::Text(REPLY.into()),
                tool(
                    "read",
                    "Read",
                    serde_json::json!({"file_path": "src/fruit.rs"}),
                ),
                output(ROWS[0], false),
                tool("command", "Bash", command),
                output(ROWS[1], false),
                output(ROWS[2], true),
                Event::Done,
            ]);
        }
        2 if find_control(w, "working-status").is_some() => return Some(i),
        2 => {
            assert!(!shows(THINKING));
            toggle(w, THOUGHT, true);
        }
        3 => {
            assert!(shows(THINKING));
            save("thinking");
            toggle(w, THOUGHT, false);
            toggle(w, GROUP, true);
        }
        4 => {
            assert!(!shows(THINKING) && shows(ROWS[2].1));
            save("group");
            toggle(w, ROWS[0].1, true);
        }
        _ => {
            let (name, title, text) = ROWS[i - 5];
            let first = text.lines().next().expect("output");
            assert!(shows(first), "{title} stayed closed");
            save(name);
            toggle(w, title, false);
            assert!(!shows(first), "{title} stayed open");
            toggle(w, ROWS.get(i - 4)?.1, true);
        }
    }
    Some(i + 1)
}
