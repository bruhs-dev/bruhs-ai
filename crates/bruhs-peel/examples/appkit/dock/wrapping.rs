use super::{control, enter, press, send_key, Mod};
use objc2_app_kit::{NSAccessibility, NSButton, NSWindow};

pub(super) fn check(window: &NSWindow, folder: Option<&std::path::Path>) {
    press(window, "settings-show-search");
    send_key(window, "word wrap", 13, Mod::empty());
    enter(window);
    let wrap = || {
        control(window, "settings-word-wrap")
            .downcast::<NSButton>()
            .expect("word wrap")
    };
    assert!(window.firstResponder().as_deref() == Some(&*wrap()));
    for (row, name) in [
        (2, "Off"),
        (1, "Code, diffs, and previews"),
        (0, "Diffs and previews (default)"),
    ] {
        press(window, "settings-word-wrap");
        let list = control(window, "wrap-choices")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("word wrap options");
        let current = list.selectedRow();
        for _ in current..row {
            send_key(window, "\u{f701}", 125, Mod::Function);
        }
        for _ in row..current {
            send_key(window, "\u{f700}", 126, Mod::Function);
        }
        assert_eq!(list.selectedRow(), row);
        enter(window);
        let label = wrap()
            .accessibilityLabel()
            .expect("spoken wrap setting")
            .to_string();
        assert_eq!(label, format!("Word wrap, {name}"));
        assert!(window.firstResponder().as_deref() == Some(&*wrap()));
        if name == "Off" {
            if let Some(dir) = folder {
                super::super::mac::save_window(window, &dir.join("wrap-compact.png"));
            }
        }
    }
    browser(window, folder);
    println!("AppKit compact Word wrap search, selected labels and restore passed");
}

fn browser(window: &NSWindow, folder: Option<&std::path::Path>) {
    press(window, "settings-browser");
    press(window, "browser-zoom");
    let choices = control(window, "browser-choices")
        .downcast::<objc2_app_kit::NSTableView>()
        .expect("zoom menu");
    assert_eq!(choices.selectedRow(), 3);
    send_key(window, "\u{f701}", 125, Mod::Function);
    enter(window);
    let zoom = control(window, "browser-zoom")
        .downcast::<NSButton>()
        .expect("zoom");
    assert!(
        zoom.title().to_string().contains("110%"),
        "{}",
        zoom.title()
    );
    assert!(zoom
        .accessibilityLabel()
        .expect("zoom label")
        .to_string()
        .contains("110%"));
    press(window, "browser-viewport");
    if let Some(dir) = folder {
        super::super::mac::save_window(window, &dir.join("browser-compact.png"));
    }
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(super::find_control(window, "browser-choices").is_none());
    window.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
    if let Some(dir) = folder {
        super::super::mac::save_window(window, &dir.join("browser-wide.png"));
    }
    window.setContentSize(objc2_foundation::NSSize::new(650., 700.));
    press(window, "browser-frame-rate");
    send_key(window, "\u{f701}", 125, Mod::Function);
    enter(window);
    let rate = control(window, "browser-frame-rate")
        .downcast::<NSButton>()
        .expect("frame rate");
    assert!(rate
        .accessibilityLabel()
        .expect("recording label")
        .to_string()
        .contains("60 fps"));
    for key in ["browser-show-keys", "browser-show-clicks"] {
        let check = control(window, key)
            .downcast::<NSButton>()
            .expect("recording switch");
        assert!(check.image().is_some());
        assert!(check
            .accessibilityLabel()
            .expect("off label")
            .to_string()
            .ends_with(", off"));
        assert_eq!(check.state(), objc2_app_kit::NSControlStateValueOff);
        press(window, key);
        assert_eq!(check.state(), objc2_app_kit::NSControlStateValueOn);
        assert!(check
            .accessibilityLabel()
            .expect("on label")
            .to_string()
            .ends_with(", on"));
    }
    if let Some(dir) = folder {
        super::super::mac::save_view(
            &window.contentView().expect("recording window"),
            &dir.join("browser-recording.png"),
        );
    }
    press(window, "settings-appearance");
    for (name, key, target) in [
        ("Blueberry", "theme-light-family", 2),
        ("Light", "theme-scheme", 1),
        ("Dark", "theme-scheme", 2),
    ] {
        press(window, key);
        let menu = control(window, "theme-choices")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("theme choices");
        let current = menu.selectedRow();
        assert!(current >= 0);
        for _ in current..target {
            send_key(window, "\u{f701}", 125, Mod::Function);
        }
        for _ in target..current {
            send_key(window, "\u{f700}", 126, Mod::Function);
        }
        assert_eq!(menu.selectedRow(), target);
        enter(window);
        let chosen = control(window, key)
            .downcast::<NSButton>()
            .expect("theme choice");
        assert!(
            chosen
                .accessibilityLabel()
                .expect("spoken theme")
                .to_string()
                .contains(name),
            "expected {name}, got {}",
            chosen.title()
        );
        if name != "Blueberry" {
            use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
            let palette = if name == "Light" {
                ThemeFamily::Ocean.palette(ThemeMode::Light)
            } else {
                ThemeFamily::Bruhs.palette(ThemeMode::Dark)
            };
            let rgb = |hex| {
                let peel::Rgb(r, g, b) = peel::Rgb::from_hex(hex);
                [r, g, b]
            };
            let label = control(window, "theme-scheme-label")
                .downcast::<objc2_app_kit::NSTextField>()
                .expect("Color scheme label");
            super::super::fields::check_color(
                &label.textColor().expect("label ink"),
                rgb(palette.text[1]),
                "live theme label",
            );
            super::super::fields::check_color(
                &window.backgroundColor(),
                rgb(palette.surface[0]),
                "live window color",
            );
        }
        if let Some(dir) = folder {
            super::super::mac::save_view(
                &window.contentView().expect("theme settings"),
                &dir.join(format!("theme-{name}.png")),
            );
        }
        if name == "Light" {
            press(window, "settings-close");
            use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
            use objc2_app_kit::{NSColor, NSForegroundColorAttributeName, NSTextView};
            let reply = control(window, "reply")
                .downcast::<NSTextView>()
                .expect("restored transcript");
            let value = reply.string().to_string();
            let offset = value[..value.find("A short saved result").expect("saved text")]
                .encode_utf16()
                .count();
            // SAFETY: The attribute key is an AppKit constant and offset is in this displayed string.
            let ink = unsafe {
                reply
                    .textStorage()
                    .expect("reply storage")
                    .attribute_atIndex_effectiveRange(
                        NSForegroundColorAttributeName,
                        offset,
                        std::ptr::null_mut(),
                    )
                    .expect("reply ink")
                    .downcast::<NSColor>()
                    .expect("color")
            };
            let peel::Rgb(r, g, b) =
                peel::Rgb::from_hex(ThemeFamily::Ocean.palette(ThemeMode::Light).text[1]);
            super::super::fields::check_color(&ink, [r, g, b], "restored reply");
            let editor = super::draft(window);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            if let Some(dir) = folder {
                super::super::mac::save_view(
                    &window.contentView().expect("light workspace"),
                    &dir.join("theme-restored.png"),
                );
            }
            assert!(super::super::mac::shortcut(window, ",", 43, false));
            press(window, "settings-appearance");
        }
    }
    typefaces(window, folder);
    println!("AppKit browser settings, zoom, accessibility and menu dismissal passed");
}

fn typefaces(window: &NSWindow, folder: Option<&std::path::Path>) {
    use objc2_app_kit::{NSTableView, NSText, NSTextField};
    use objc2_foundation::NSIndexSet;
    let choose = |key, name: &str| {
        press(window, key);
        let list = control(window, "theme-choices")
            .downcast::<NSTableView>()
            .expect("font families");
        let index = if name.is_empty() {
            0
        } else {
            peel::FontFamily::available()
                .iter()
                .position(|f| f.name() == name)
                .expect("standard macOS typeface")
                + 1
        };
        assert!(window.makeFirstResponder(Some(&list)));
        list.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(index), false);
        enter(window);
        let chosen = control(window, key).downcast::<NSButton>().expect("picker");
        assert!(
            chosen
                .accessibilityLabel()
                .expect("picker label")
                .to_string()
                .contains(if name.is_empty() { "Default" } else { name }),
            "unexpected selection {}",
            chosen.title()
        );
    };
    press(window, "appearance-advanced-fonts");
    choose("settings-font-interface", "Georgia");
    let title = control(window, "theme-scheme-label")
        .downcast::<NSTextField>()
        .expect("label");
    assert_eq!(
        title
            .font()
            .expect("displayed font")
            .familyName()
            .expect("font family")
            .to_string(),
        "Georgia"
    );
    choose("settings-font-code", "Menlo");
    press(window, "settings-separate-fonts");
    choose("settings-font-prompt", "Monaco");
    if let Some(dir) = folder {
        super::super::mac::save_view(
            &window.contentView().expect("typeface panel"),
            &dir.join("typefaces.png"),
        );
    }
    press(window, "settings-close");
    let editor = super::draft(window);
    let text: &NSText = &editor;
    assert_eq!(text.string().to_string(), "keep 🍊");
    assert_eq!(
        text.font()
            .expect("displayed font")
            .familyName()
            .expect("font family")
            .to_string(),
        "Monaco"
    );
    assert!(super::super::mac::shortcut(window, ",", 43, false));
    press(window, "settings-appearance");
    press(window, "appearance-advanced-fonts");
    for key in [
        "settings-font-interface",
        "settings-font-prompt",
        "settings-font-terminal",
        "settings-font-code",
    ] {
        choose(key, "");
    }
    press(window, "settings-separate-fonts");
    println!(
        "AppKit installed interface, code and independent draft faces, restore and reset passed"
    );
}
