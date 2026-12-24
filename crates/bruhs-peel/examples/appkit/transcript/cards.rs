use super::*;
use objc2_app_kit::NSWindow;

const ROWS: [(&str, &str, &str); 4] = [
    ("edit", "Edited src/fruit.rs", "- "),
    ("write", "Wrote notes/harvest.md", "+ "),
    ("question", "Asked a question", "Which fruit"),
    ("wrapped", "Edited src/basket.rs", "- "),
];

fn toggle(w: &NSWindow, title: &str, open: bool) {
    let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
    let verb = if open { "expand" } else { "collapse" };
    let name = format!("{title}, {verb} activity");
    let names: Vec<_> = view
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|child| child.downcast::<NSButton>().ok())
        .collect();
    let row = names
        .iter()
        .find(|b| {
            b.accessibilityLabel()
                .is_some_and(|l| l.to_string() == name)
        })
        .unwrap_or_else(|| panic!("missing {name:?} in {:?}", view.string().to_string()));
    assert!(row.accessibilityPerformPress());
}

fn settle(w: &NSWindow) {
    assert!(w.makeFirstResponder(None));
    let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
    let end = view.bounds().size.height - view.visibleRect().size.height;
    view.scrollPoint(objc2_foundation::NSPoint::new(0., end.max(0.)));
    super::super::turns::hover_reply(w, "Review the fruit counter.");
    w.contentView().expect("content").displayIfNeeded();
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
            .expect("schedule cards");
        return;
    }
    if result.is_ok() {
        println!("AppKit opened cards passed {scene}");
    }
    drop(root);
    std::process::exit(i32::from(result.is_err()));
}

fn advance(w: &NSWindow, i: usize, folder: &std::path::Path, scene: &str) -> Option<usize> {
    let width = scene.trim_end_matches("-cards");
    match i {
        0 => {
            replace(&draft(w), "Review the fruit counter.");
            press(w, "send");
        }
        1 => {
            assert!(w.makeFirstResponder(None));
            let calls: serde_json::Value =
                serde_json::from_str(include_str!("cards.json")).expect("cards");
            let mut events = Vec::new();
            for call in calls.as_array().expect("calls") {
                let text = |key: &str| call[key].as_str().expect("text").to_owned();
                events.push(tool(&text("id"), &text("tool"), call["input"].clone()));
                events.push(Event::Output {
                    id: text("id"),
                    text: text("output"),
                    error: false,
                });
            }
            events.push(Event::Text("Done.".into()));
            events.push(Event::Done);
            emit(events);
        }
        2 if find_control(w, "working-status").is_some() => return Some(i),
        2 => {
            let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
            assert!(view.string().to_string().contains("3 changed files"));
            settle(w);
            capture(w, folder, &format!("general-{width}-files"));
            toggle(w, "Edited 3 files and used 1 tool", true);
        }
        3 => toggle(w, ROWS[0].1, true),
        _ => {
            let (name, title, text) = ROWS[i - 4];
            let view = control(w, "reply").downcast::<NSTextView>().expect("reply");
            assert!(view.string().to_string().contains(text), "{title}");
            settle(w);
            capture(w, folder, &format!("general-{width}-{name}"));
            if name == "edit" {
                let whole = view.string();
                let start =
                    whole.rangeOfString(&objc2_foundation::NSString::from_str("PANDAN: u32 = 4"));
                let end = whole.rangeOfString(&objc2_foundation::NSString::from_str("LYCHEE: u32"));
                let range =
                    NSRange::new(start.location, end.location + end.length - start.location);
                assert!(w.makeFirstResponder(Some(&view)));
                view.setSelectedRange(range);
                assert_eq!(
                    whole.substringWithRange(range).to_string(),
                    "PANDAN: u32 = 4;\n+ const PANDAN: u32 = 5;\n+ const LYCHEE: u32"
                );
                view.displayIfNeeded();
                capture(w, folder, &format!("general-{width}-selected"));
                view.setSelectedRange(NSRange::new(0, 0));
                assert!(w.makeFirstResponder(None));
            }
            toggle(w, title, false);
            toggle(w, ROWS.get(i - 3)?.1, true);
        }
    }
    Some(i + 1)
}
