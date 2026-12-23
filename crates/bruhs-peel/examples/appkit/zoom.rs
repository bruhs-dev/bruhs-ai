use super::{
    local_inbox::write,
    mac::{control, draft, find_control, press, save_view, schedule_driver, shortcut, test_window},
};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSButton, NSTextField, NSWindow};
use objc2_foundation::{NSPoint, NSRange, NSSize};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1.01, "{what} expected {b}, got {a}");
}

fn scale(w: &NSWindow, expected: f64) {
    let content = w.contentView().expect("content");
    let bounds = content.bounds();
    let frame = content.frame();
    close(
        bounds.size.width * expected,
        frame.size.width,
        "logical width",
    );
    close(
        bounds.size.height * expected,
        frame.size.height,
        "logical height",
    );
    let pixels = content.convertRectToBacking(bounds);
    close(
        pixels.size.width,
        frame.size.width * w.backingScaleFactor(),
        "backing width",
    );
    close(
        pixels.size.height,
        frame.size.height * w.backingScaleFactor(),
        "backing height",
    );
}

fn capture(w: &NSWindow, folder: &Path, name: &str) {
    save_view(
        &w.contentView().expect("content"),
        &folder.join(format!("{name}.png")),
    );
}

fn check_button(w: &NSWindow, key: &str, expected: f64) {
    let root = w.contentView().expect("content");
    let button = control(w, key).downcast::<NSButton>().expect("zoom button");
    button.scrollRectToVisible(button.bounds());
    root.layoutSubtreeIfNeeded();
    let rect = button.convertRect_toView(button.bounds(), None);
    let size = root.frame().size;
    assert!(
        rect.origin.x >= 0.
            && rect.origin.y >= 0.
            && rect.origin.x + rect.size.width <= size.width + 1.
            && rect.origin.y + rect.size.height <= size.height + 1.,
        "clipped {key} at {rect:?}"
    );
    close(rect.size.width, 26. * expected, "zoom target width");
    close(rect.size.height, 28. * expected, "zoom target height");
    let center = NSPoint::new(
        rect.origin.x + rect.size.width / 2.,
        rect.origin.y + rect.size.height / 2.,
    );
    let hit = root.hitTest(center).expect("hit at button center");
    assert!(
        hit.isDescendantOf(&button),
        "{key} misses its visual hit target"
    );
    let cell = button.cell().expect("zoom cell");
    assert!(cell.isAccessibilityElement());
    assert!(cell
        .accessibilityLabel()
        .expect("zoom label")
        .to_string()
        .contains(&format!("{:.0}%", expected * 100.)));
    let frame = cell.accessibilityFrame();
    let screen = w.convertRectToScreen(rect);
    close(frame.origin.x, screen.origin.x, "accessibility x");
    close(frame.origin.y, screen.origin.y, "accessibility y");
    close(
        frame.origin.x + frame.size.width,
        screen.origin.x + screen.size.width,
        "accessibility right edge",
    );
    close(
        frame.origin.y + frame.size.height,
        screen.origin.y + screen.size.height,
        "accessibility top edge",
    );
}

fn check_labels(w: &NSWindow) {
    for key in ["title", "notice", "notice-detail"] {
        if let Some(control) = find_control(w, key) {
            let field = control.downcast::<NSTextField>().expect("readable label");
            let measured = field.cell().expect("label cell").cellSize().width;
            let width = field.bounds().size.width;
            assert!(
                measured <= width + 4.,
                "{key} clipped at zoom, {width} points for {measured} points of text"
            );
        }
    }
}

struct Scene {
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let win = test_window();
        let w = &*win;
        let control_key = if (3..=7).contains(&step) || (10..=11).contains(&step) {
            "zoom-value"
        } else {
            "draft"
        };
        if find_control(w, control_key).is_none() {
            return Some(step);
        }
        let selected = NSRange::new(6, 4);
        let text = "Draft text remains selected 🍊";
        let check_draft = || {
            let editor = draft(w);
            assert_eq!(editor.string().to_string(), text);
            assert_eq!(editor.selectedRange(), selected, "lost the draft selection");
            assert!(
                w.firstResponder().as_deref() == Some(&*editor),
                "lost draft focus"
            );
        };
        let settings = |factor: f64| {
            scale(w, factor);
            let value = control(w, "zoom-value")
                .downcast::<NSTextField>()
                .expect("zoom percentage");
            assert_eq!(
                value.stringValue().to_string(),
                format!("{:.0}%", factor * 100.)
            );
            for key in ["zoom-more", "zoom-less"] {
                check_button(w, key, factor);
            }
        };
        let photo = |name| capture(w, &self.dir, name);
        match step {
            0 => {
                scale(w, 1.5);
                photo("launch-150");
                check_labels(w);
                assert!(shortcut(w, "0", 29, false));
                scale(w, 1.);
                let editor = draft(w);
                assert!(w.makeFirstResponder(Some(&editor)));
                write(&editor, text);
                editor.setSelectedRange(selected);
                photo("original");
                assert!(shortcut(w, "=", 24, false));
            }
            1 => {
                scale(w, 1.1);
                check_draft();
                assert!(shortcut(w, "+", 24, true));
            }
            2 => {
                scale(w, 1.25);
                check_draft();
                photo("chat-125");
                assert!(shortcut(w, ",", 43, false));
            }
            3 => {
                settings(1.25);
                photo("settings-125");
                press(w, "zoom-more");
            }
            4 => {
                settings(1.5);
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "zoom-more")));
                photo("settings-150");
                w.setContentSize(NSSize::new(680., 720.));
            }
            5 => {
                settings(1.5);
                photo("narrow-150");
                press(w, "zoom-reset");
            }
            6 => {
                settings(1.);
                assert!(find_control(w, "zoom-reset").is_none());
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "zoom-more")));
                assert!(shortcut(w, "-", 27, false));
            }
            7 => {
                settings(0.9);
                photo("narrow-90");
                press(w, "settings-close");
            }
            8 => {
                scale(w, 0.9);
                check_draft();
                w.setContentSize(NSSize::new(1152., 814.));
                assert!(shortcut(w, "0", 29, false));
            }
            9 => {
                scale(w, 1.);
                check_draft();
                photo("restored");
                for _ in 0..8 {
                    assert!(shortcut(w, "=", 24, false));
                }
                scale(w, 3.);
                check_draft();
                photo("chat-300");
                check_labels(w);
                assert!(shortcut(w, ",", 43, false));
            }
            10 => {
                settings(3.);
                photo("settings-300");
                for _ in 0..12 {
                    assert!(shortcut(w, "-", 27, false));
                }
            }
            11 => {
                settings(0.67);
                photo("settings-67");
                press(w, "settings-close");
            }
            12 => {
                scale(w, 0.67);
                check_draft();
                photo("chat-67");
                assert!(shortcut(w, "0", 29, false));
                check_draft();
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(Instant::now() < self.deadline, "zoom stalled at {step}");
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(155)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule zoom step");
            return;
        }
        if result.is_ok() {
            println!("AppKit workspace zoom passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let source = dir.join("zoom-workspace.json");
    let data = serde_json::json!({
        "zoom": 1.5,
        "appearance": {"scheme":"dark"},
        "threads":[{"id":"a","title":"Garden plan","project_name":"Orchard",
        "messages":[{"role":"user","content":"Where should I plant the pear trees?"},
        {"role":"assistant","content":"Choose a sunny location with room for both crowns.\n\n- Keep the roots moist while planting.\n- Water deeply as the soil settles."}]
        }]
    });
    std::fs::write(&source, serde_json::to_vec(&data)?)?;
    let model = bruhs_peel::open_snapshot(&source)?;
    schedule_driver(true, move || {
        Scene {
            dir,
            deadline: Instant::now() + Duration::from_secs(15),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
