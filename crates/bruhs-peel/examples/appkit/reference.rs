use super::mac::{control, press, save_window, schedule_driver, send_key, test_window};
use bruhs_peel::reference_controls;
use objc2_app_kit::{NSAccessibility, NSButton, NSEventModifierFlags as Mod};
use objc2_foundation::NSNumber;
use peel::{reference::Renderer, App, Control, Input, Key, Session};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

pub fn run(directory: PathBuf, light: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(&directory)?;
    schedule_driver(true, move || {
        let passed = std::panic::catch_unwind(|| compare(&directory, light)).is_ok();
        if passed {
            println!("AppKit reference controls passed");
        }
        std::process::exit(i32::from(!passed));
    });
    peel::run("Peel checks", 384, 180, reference_controls(light))
}

fn compare(directory: &Path, light: bool) {
    let window = test_window();
    let size = window.contentView().expect("content").bounds().size;
    let scale = window.backingScaleFactor();
    std::fs::write(directory.join("scale.txt"), scale.to_string()).expect("display scale");
    let mut ui = Session::new(reference_controls(light), size.width, size.height);
    let mut renderer = Renderer::default();
    let mut capture = |ui: &Session<_>, state: &str, focus: Option<Key>| {
        compare_buttons(ui);
        if let Some(key) = focus {
            assert_eq!(
                window.firstResponder().as_deref(),
                Some(&**control(&window, key)),
                "focus {key}"
            );
        }
        let frame = renderer.render(ui, scale, focus).expect("CPU reference");
        let path = |host: &str| directory.join(format!("{state}-{host}.png"));
        frame
            .write_png(File::create(path("cpu")).expect("capture file"))
            .expect("CPU PNG");
        save_window(&window, &path("appkit"));
    };
    capture(&ui, "day", None);
    assert!(window.makeFirstResponder(Some(&control(&window, "day"))));
    send_key(&window, "\u{f703}", 124, Mod::Function);
    assert!(ui.input("day", Input::Right));
    let focus = ui.take_focus();
    assert_eq!(focus, Some("week"));
    capture(&ui, "week", focus);
    press(&window, "save");
    assert!(ui.input("save", Input::Activate));
    let focus = ui.take_focus();
    assert_eq!(focus, Some("reset"));
    capture(&ui, "saved", focus);
    assert!(!ui.input("save", Input::Activate));
    press(&window, "reset");
    assert!(ui.input("reset", Input::Activate));
    compare_buttons(&ui);
}

fn compare_buttons(ui: &Session<impl App>) {
    let window = test_window();
    let mut count = 0;
    for node in ui.nodes() {
        let Control::Button {
            title,
            radio,
            enabled,
            ..
        } = &node.control
        else {
            continue;
        };
        count += 1;
        let button = control(&window, node.key)
            .downcast::<NSButton>()
            .expect("button");
        let role = button
            .accessibilityRole()
            .expect("accessible role")
            .to_string();
        let bounds = button.frame();
        for (actual, expected) in [
            (bounds.origin.x, node.bounds.x),
            (
                ui.bounds().height - bounds.origin.y - bounds.size.height,
                node.bounds.y,
            ),
            (bounds.size.width, node.bounds.width),
            (bounds.size.height, node.bounds.height),
        ] {
            assert!(
                (actual - expected).abs() <= 0.5,
                "{} frame {actual} vs {expected}",
                node.key
            );
        }
        assert_eq!(button.title().to_string(), title.as_str());
        assert_eq!(
            button
                .accessibilityLabel()
                .expect("accessible name")
                .to_string(),
            node.control.accessibility_label().unwrap_or(title.as_str())
        );
        assert_eq!(button.isEnabled(), *enabled);
        if let Some((_, selected)) = radio {
            assert_eq!(role, "AXRadioButton");
            let value = button
                .accessibilityValue()
                .expect("selected")
                .downcast::<NSNumber>()
                .expect("number");
            assert_eq!(value.boolValue(), *selected);
        } else {
            assert_eq!(role, "AXButton");
        }
    }
    assert_eq!(count, 6);
}
