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
    compare_accessibility(light);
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

fn compare_accessibility(light: bool) {
    use objc2::Message;
    use objc2_foundation::MainThreadMarker;
    use peel::reference::ButtonGroup;
    use std::{cell::RefCell, rc::Rc};

    let window = test_window();
    let content = window.contentView().expect("content");
    let screen = window.convertRectToScreen(content.convertRect_toView(content.bounds(), None));
    let session = Rc::new(RefCell::new(Session::new(
        reference_controls(light),
        screen.size.width,
        screen.size.height,
    )));
    let model = session.clone();
    let mut group = ButtonGroup::new(MainThreadMarker::new().expect("main thread"), move |key| {
        model
            .try_borrow_mut()
            .is_ok_and(|mut ui| ui.input(key, Input::Activate))
    });
    let sync = |group: &mut ButtonGroup, focus| {
        let ui = session.borrow();
        group.sync(&ui, screen, focus);
        let children = group
            .root()
            .accessibilityChildren()
            .expect("accessible children");
        assert_eq!(children.len(), 6);
        for (index, key) in ["day", "week", "month", "reset", "cancel", "save"]
            .into_iter()
            .enumerate()
        {
            let button = control(&window, key)
                .downcast::<NSButton>()
                .expect("native button");
            let drawn = group.button(key).expect("drawn button");
            assert!(drawn.isAccessibilityElement());
            assert!(std::ptr::eq(
                &*children.objectAtIndex(index),
                drawn.as_ref()
            ));
            assert!(std::ptr::eq(
                &*drawn.accessibilityParent().expect("drawn group"),
                group.root().as_ref()
            ));
            assert_eq!(
                drawn.accessibilityRole(),
                button.accessibilityRole(),
                "role {key}"
            );
            assert_eq!(
                drawn.accessibilityLabel(),
                button.accessibilityLabel(),
                "label {key}"
            );
            assert_eq!(
                drawn.isAccessibilityEnabled(),
                button.isAccessibilityEnabled(),
                "enabled {key}"
            );
            assert_eq!(
                drawn.isAccessibilityFocused(),
                focus == Some(key),
                "focus {key}"
            );
            let a = drawn.accessibilityFrame();
            let b = button.accessibilityFrame();
            for diff in [
                a.origin.x - b.origin.x,
                a.origin.y - b.origin.y,
                a.size.width - b.size.width,
                a.size.height - b.size.height,
            ] {
                assert!(diff.abs() <= 0.5, "AX frame {key} {a:?} vs {b:?}");
            }
            if index < 3 {
                let value = |v: objc2::rc::Retained<objc2::runtime::AnyObject>| {
                    v.downcast::<NSNumber>()
                        .expect("selected number")
                        .boolValue()
                };
                assert_eq!(
                    value(drawn.accessibilityValue().expect("drawn value")),
                    value(button.accessibilityValue().expect("native value"))
                );
            }
        }
    };
    sync(&mut group, None);
    let save = group.button("save").expect("original save").retain();
    let original = save.accessibilityFrame();
    let mut moved = screen;
    moved.origin.x -= 37.;
    group.sync(&session.borrow(), moved, Some("save"));
    assert_eq!(save.accessibilityFrame().origin.x, original.origin.x - 37.);
    assert!(save.isAccessibilityFocused());
    sync(&mut group, None);
    for key in ["month", "save", "reset"] {
        assert!(
            group
                .button(key)
                .expect("drawn button")
                .accessibilityPerformPress(),
            "drawn {key}"
        );
        press(&window, key);
        let focus = session.borrow_mut().take_focus();
        sync(&mut group, focus);
        assert!(std::ptr::eq(
            group.button("save").expect("updated save"),
            &*save
        ));
        if key == "save" {
            assert!(!save.accessibilityPerformPress());
        }
    }
    assert!(group
        .button("cancel")
        .expect("cancel")
        .accessibilityPerformPress());
    press(&window, "cancel");
    group.sync(&session.borrow(), screen, None);
    assert_eq!(
        group
            .root()
            .accessibilityChildren()
            .expect("after cancel")
            .len(),
        5
    );
    assert!(group.button("save").is_none());
    assert!(save.accessibilityParent().is_none());
    assert!(!save.accessibilityPerformPress());
    assert!(group
        .button("reset")
        .expect("reset")
        .accessibilityPerformPress());
    press(&window, "reset");
    sync(&mut group, None);
    let current = group.button("save").expect("remounted save").retain();
    assert!(!std::ptr::eq(&*current, &*save));
    assert!(!save.accessibilityPerformPress());
    drop(group);
    assert_eq!(Rc::strong_count(&session), 1);
    assert!(current.accessibilityParent().is_none());
    assert!(!current.accessibilityPerformPress());
    assert!(save.accessibilityParent().is_none());
    assert!(!save.accessibilityPerformPress());
}
