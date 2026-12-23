use super::*;
use objc2_app_kit::NSWindow;
use objc2_foundation::NSSize;
use std::cell::Cell;

const LINE: &str = "Paragraph 14 from the synthetic orchard log";
const CODE: &str = "let fruit";

thread_local! {
    static OFFSET: Cell<f64> = const { Cell::new(0.) };
    static PANEL: Cell<Option<f64>> = const { Cell::new(None) };
}

pub(super) fn run(root: bruhs_os::temp::TempDir, output: PathBuf, scene: String) {
    step(0, root, output, scene);
}

fn step(i: usize, root: bruhs_os::temp::TempDir, output: PathBuf, scene: String) {
    let grow = scene.contains("-grow");
    let result = std::panic::catch_unwind(|| {
        let window = test_window();
        if grow {
            grow_code(&window, i, &output, &scene)
        } else {
            keep_reading(&window, i, &output, &scene)
        }
    });
    if let Ok(true) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(110)).expect("frame"),
                move || step(i + 1, root, output, scene),
            )
            .expect("schedule transcript");
        return;
    }
    if result.is_ok() {
        println!("AppKit live transcript passed {scene}");
    }
    drop(root);
    std::process::exit(i32::from(result.is_err()));
}

fn reply(w: &NSWindow) -> objc2::rc::Retained<NSTextView> {
    control(w, "reply").downcast::<NSTextView>().expect("reply")
}

fn log(from: usize, to: usize) -> Event {
    Event::Text(
        (from..to)
            .map(|n| {
                format!("\n\nParagraph {n} from the synthetic orchard log, long enough to wrap once the window narrows to the width of a phone.")
            })
            .collect(),
    )
}

fn select_line(view: &NSTextView, scene: &str) {
    let at = align::find(view, LINE);
    let length = if scene.contains("-select") { 12 } else { 0 };
    view.setSelectedRange(NSRange::new(at, length));
    view.scrollPoint(NSPoint::new(0., align::line_y(view, at) - 8.));
}

fn keep_reading(w: &NSWindow, i: usize, output: &std::path::Path, scene: &str) -> bool {
    if i == 0 {
        replace(
            &draft(w),
            "Review the fruit counter in the orchard, then compare it with last week’s harvest and list what changed.",
        );
        press(w, "send");
        return true;
    }
    let view = reply(w);
    let resize = |width: f64| w.setContentSize(NSSize::new(width, 720.));
    let offset = || align::line_y(&view, align::find(&view, LINE)) - view.visibleRect().origin.y;
    align::check(&view, &format!("{scene} step {i}"));
    if i > 2 {
        let (before, now) = (OFFSET.get(), offset());
        println!("Reading line {scene} step {i}: {before:.2} to {now:.2}");
        assert!(
            (now - before).abs() < 2.,
            "the reading line moved from {before} to {now} at step {i}"
        );
        if scene.contains("-select") {
            let at = align::find(&view, LINE);
            assert_eq!(view.selectedRange(), NSRange::new(at, 12));
        }
    }
    capture(w, output, &format!("{scene}-{i}"));
    let read = || {
        tool(
            "read",
            "Read",
            serde_json::json!({"file_path":"src/fruit.rs"}),
        )
    };
    match i {
        1 => emit([
            Event::Text("Here is the log.\n\n```rust\nlet fruit = 7;\n```".into()),
            read(),
            log(0, 40),
        ]),
        2 => {
            assert!(w.makeFirstResponder(Some(&view)));
            select_line(&view, scene);
            OFFSET.set(offset());
            emit([log(40, 44)]);
        }
        3 => emit([Event::Thinking("Comparing the two harvests.".into())]),
        4 => {
            emit([Event::Thinking(" Then the totals.".into()), log(44, 46)]);
            resize(680.);
        }
        5 => emit([
            Event::Output {
                id: "read".into(),
                text: "const ORANGE: u32 = 7;".into(),
                error: false,
            },
            log(46, 48),
        ]),
        6 => resize(1280.),
        7 => {
            resize(680.);
            emit([log(48, 50)]);
        }
        8 => resize(1280.),
        9 => emit([Event::Done]),
        10 => resize(680.),
        11 => resize(1280.),
        _ => return false,
    }
    true
}

fn grow_code(w: &NSWindow, i: usize, output: &std::path::Path, scene: &str) -> bool {
    if i == 0 {
        replace(&draft(w), "Review the fruit counter.");
        press(w, "send");
        return true;
    }
    let view = reply(w);
    align::check(&view, &format!("{scene} step {i}"));
    if i > 1 {
        let y = align::line_y(&view, align::find(&view, CODE));
        let panel = align::line_y(&view, align::find(&view, "I found"));
        println!("Code line {scene} step {i}: {y:.2}, prose {panel:.2}");
        let first = PANEL.get().unwrap_or(y - panel);
        PANEL.set(Some(first));
        assert!(
            (y - panel - first).abs() <= 1.,
            "the first code line moved from {first} to {} at step {i}",
            y - panel
        );
    }
    capture(w, output, &format!("{scene}-{i}"));
    let text = |text: &str| emit([Event::Text(text.into())]);
    match i {
        1 => text("I found the **counter** in the orchard.\n\n```rust\nlet fruit"),
        2 => text(" = \"🍊\";"),
        3 => text("\nlet"),
        4 => text(" count = 7;"),
        5 => text("\n```"),
        6 => text("\n\nThe total is **seven**."),
        7 => emit([Event::Done]),
        _ => return false,
    }
    true
}
