use super::{
    local_inbox::{type_field, write},
    mac::{
        control, draft, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEvent, NSEventModifierFlags as Mod, NSEventType, NSTableView,
    NSTextField, NSTextView, NSWindow,
};
use objc2_foundation::{NSIndexSet, NSPoint, NSRange, NSSize};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn check_picker(w: &NSWindow, capture: impl Fn(&str)) {
    let field = |key| {
        control(w, key)
            .downcast::<NSTextField>()
            .expect("theme field")
    };
    let focused = |key| {
        assert!(
            w.firstResponder().as_deref() == Some(&*control(w, key)),
            "expected focus on {key}, got {:?}",
            w.firstResponder()
        )
    };
    let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
    let original = field("theme-role-canvas").stringValue();
    capture("editor");
    let read_swatch = |key, expected: [u8; 3]| {
        let swatch = control(w, key);
        let content = w.contentView().expect("content");
        let rect = swatch.convertRect_toView(swatch.bounds(), Some(&content));
        let rep = content
            .bitmapImageRepForCachingDisplayInRect(rect)
            .expect("swatch pixels");
        content.cacheDisplayInRect_toBitmapImageRep(rect, &rep);
        let sample = rep
            .colorAtX_y(rep.pixelsWide() / 2, rep.pixelsHigh() / 2)
            .expect("swatch center");
        let [r, g, b] = expected.map(|v| f64::from(v) / 255.);
        let reference = objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.)
            .colorUsingColorSpace(&rep.colorSpace())
            .expect("swatch color profile");
        let channels = |color: &objc2_app_kit::NSColor| {
            [
                color.redComponent(),
                color.greenComponent(),
                color.blueComponent(),
            ]
        };
        let got = channels(&sample);
        let want = channels(&reference);
        assert!(
            got.into_iter()
                .zip(want)
                .all(|(a, b)| (a - b).abs() * 255. < 2.),
            "{key} pixel {got:?}, expected {want:?}"
        );
    };
    read_swatch("theme-picker-accent", [223, 104, 21]);
    read_swatch("theme-picker-canvas", [20, 18, 16]);
    w.setContentSize(NSSize::new(680., 720.));
    capture("narrow-editor");
    let swatch = control(w, "theme-picker-canvas")
        .downcast::<NSButton>()
        .expect("color picker");
    assert!(swatch
        .cell()
        .expect("swatch cell")
        .accessibilityLabel()
        .expect("swatch label")
        .to_string()
        .contains("Choose Background color"));
    assert!(w.makeFirstResponder(Some(&swatch)));
    send_key(w, " ", 49, Mod::empty());
    focused("theme-picker-saturation");
    capture("narrow-picker");
    w.setContentSize(NSSize::new(1152., 814.));
    capture("picker");
    for (key, title) in [
        ("theme-picker-saturation", "Color saturation"),
        ("theme-picker-brightness", "Color brightness"),
        ("theme-picker-hue", "Color hue"),
    ] {
        let slider = control(w, key);
        assert_eq!(
            slider.accessibilityRole().expect("slider role").to_string(),
            "AXSlider"
        );
        assert_eq!(
            slider
                .accessibilityLabel()
                .expect("slider label")
                .to_string(),
            title
        );
        assert!(slider.visibleRect().size.height >= 20.);
        let value = || {
            slider
                .accessibilityValueDescription()
                .expect("spoken slider value")
                .to_string()
        };
        let start = value();
        assert!(slider.accessibilityPerformIncrement());
        assert_ne!(value(), start);
        assert!(slider.accessibilityPerformDecrement());
        assert_eq!(value(), start);
    }
    focused("theme-picker-saturation");
    send_key(w, "\u{f703}", 124, Mod::Function | Mod::Shift);
    assert_ne!(field("theme-picker-hex").stringValue(), original);
    send_key(w, "\t", 48, Mod::empty());
    focused("theme-picker-brightness");
    assert!(
        control(w, "theme-picker-brightness")
            .layer()
            .expect("brightness layer")
            .borderWidth()
            > 0.
    );
    assert_eq!(
        control(w, "theme-picker-saturation")
            .layer()
            .expect("saturation layer")
            .borderWidth(),
        0.
    );
    send_key(w, "\u{19}", 48, Mod::Shift);
    focused("theme-picker-saturation");
    send_key(w, "\t", 48, Mod::empty());
    focused("theme-picker-brightness");
    send_key(w, "\t", 48, Mod::empty());
    focused("theme-picker-hue");
    send_key(w, "\u{f729}", 115, Mod::Function);
    let surface = control(w, "theme-picker-saturation");
    let mouse = |kind, x, y| {
        let point = surface.convertPoint_toView(NSPoint::new(x, y), None);
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,point,Mod::empty(),0.,w.windowNumber(),None,1,1,1.
        ).expect("synthetic color drag")
    };
    surface.mouseDown(&mouse(NSEventType::LeftMouseDown, 0., 0.));
    assert_eq!(
        field("theme-picker-hex").stringValue().to_string(),
        "#ffffff"
    );
    let right = surface.bounds().size.width;
    surface.mouseDragged(&mouse(NSEventType::LeftMouseDragged, right, 0.));
    surface.mouseUp(&mouse(NSEventType::LeftMouseUp, right, 0.));
    assert_eq!(
        field("theme-picker-hex").stringValue().to_string(),
        "#ff0000"
    );
    type_field(w, "theme-picker-hex", "#292557");
    super::fields::check_color(&w.backgroundColor(), [41, 37, 87], "live color");
    assert_eq!(
        field("theme-picker-rgb").stringValue().to_string(),
        "41, 37, 87"
    );
    type_field(w, "theme-picker-rgb", "256, 18, 27");
    assert!(!control(w, "theme-picker-done")
        .downcast::<NSButton>()
        .expect("Done button")
        .isEnabled());
    capture("invalid-rgb");
    escape();
    focused("theme-picker-canvas");
    assert_eq!(field("theme-role-canvas").stringValue(), original);
    super::fields::check_color(&w.backgroundColor(), [20, 18, 16], "cancelled color");
    press(w, "theme-picker-canvas");
    w.setContentSize(NSSize::new(430., 720.));
    type_field(w, "theme-picker-rgb", "41 37 87");
    capture("compact-picker");
    enter(w);
    assert!(field("theme-role-canvas").currentEditor().is_some());
    read_swatch("theme-picker-canvas", [41, 37, 87]);
    assert_eq!(
        field("theme-role-canvas").stringValue().to_string(),
        "#292557"
    );
    w.setContentSize(NSSize::new(1152., 814.));
}

fn check_custom_cards(w: &NSWindow, capture: impl Fn(&str)) {
    let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
    let click = |key| {
        let button = control(w, key);
        button.scrollRectToVisible(button.bounds());
        assert!(w.makeFirstResponder(Some(&button)));
        send_key(w, " ", 49, Mod::empty());
    };
    let focused = |key| {
        assert!(
            w.firstResponder().as_deref() == Some(&*control(w, key)),
            "{key} should recover focus"
        )
    };
    press(w, "settings-add-theme");
    press(w, "settings-import-theme");
    let json = control(w, "theme-import-json")
        .downcast::<NSTextView>()
        .expect("theme source");
    write(
        &json,
        r##"{"bruhs-theme":1,"id":"forest","name":"Forest","modes":{"dark":{"canvas":"#163925","sidebar-label":"#ffcf86"},"light":{"canvas":"#faf6f1"}}}"##,
    );
    press(w, "theme-import-save");
    press(w, "settings-theme-Bruhs");
    let card = control(w, "custom-theme-0");
    card.scrollRectToVisible(card.bounds());
    for (key, expected) in [
        ("custom-theme-0", "Use Forest for light and dark modes"),
        ("custom-copy-0", "Edit a copy of Forest"),
        ("custom-edit-0", "Edit Forest"),
        ("custom-export-0", "Export Forest"),
        ("custom-remove-0", "Remove Forest"),
        ("custom-light-0", "Use Forest for Light mode"),
        ("custom-dark-0", "Use Forest for Dark mode"),
    ] {
        let button = control(w, key)
            .downcast::<NSButton>()
            .expect("theme action");
        let cell = button.cell().expect("button cell");
        assert_eq!(
            cell.accessibilityLabel()
                .expect("spoken theme action")
                .to_string(),
            expected
        );
        assert!(cell.isAccessibilityElement());
        assert!(button.bounds().size.height >= 26.);
        assert!(button.visibleRect().size.height >= 24., "{key}");
        if key == "custom-light-0" || key == "custom-dark-0" {
            assert_eq!(
                button.image().expect("custom variant swatch").size().width,
                20.
            );
        }
    }
    capture("custom");
    w.setContentSize(NSSize::new(680., 720.));
    card.scrollRectToVisible(card.bounds());
    capture("narrow-custom");
    w.setContentSize(NSSize::new(1152., 814.));
    click("custom-edit-0");
    let name = control(w, "theme-editor-name")
        .downcast::<NSTextField>()
        .expect("theme name input");
    assert!(name.currentEditor().is_some());
    assert_eq!(name.stringValue().to_string(), "Forest");
    capture("custom-edit");
    w.setContentSize(NSSize::new(680., 720.));
    capture("narrow-custom-edit");
    w.setContentSize(NSSize::new(1152., 814.));
    escape();
    focused("custom-edit-0");
    click("custom-remove-0");
    focused("theme-editor-cancel");
    escape();
    focused("custom-remove-0");
    click("custom-copy-0");
    let copy = control(w, "theme-editor-name")
        .downcast::<NSTextField>()
        .expect("theme name input");
    assert_eq!(copy.stringValue().to_string(), "Forest copy");
    escape();
    focused("custom-copy-0");
    click("custom-light-0");
    focused("custom-light-0");
    super::fields::check_color(&w.backgroundColor(), [20, 18, 16], "inactive light variant");
    click("custom-theme-0");
    focused("custom-theme-0");
    super::fields::check_color(&w.backgroundColor(), [22, 57, 37], "paired canvas");
    capture("custom-selected");
    click("custom-remove-0");
    press(w, "theme-confirm-remove");
    focused("settings-theme-library");
    assert!(find_control(w, "custom-theme-0").is_none());
    super::fields::check_color(&w.backgroundColor(), [20, 18, 16], "removed palette");
}

fn check_custom_css(w: &NSWindow, capture: impl Fn(&str)) {
    let editor = |key| {
        control(w, key)
            .downcast::<NSTextView>()
            .expect("theme text")
    };
    let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
    let toggle = || press(w, "theme-css-toggle");
    toggle();
    let field = editor("theme-css");
    assert!(w.firstResponder().as_deref() == Some(&*field));
    assert!(field.visibleRect().size.height > 60.);
    capture("css");
    w.setContentSize(NSSize::new(680., 720.));
    capture("narrow-css");
    w.setContentSize(NSSize::new(1152., 814.));
    write(&field, ":root {");
    enter(w);
    assert_eq!(field.string().to_string(), ":root {\n  ");
    send_key(w, "\t", 48, Mod::empty());
    assert_eq!(field.string().to_string(), ":root {\n    ");
    send_key(w, "\u{19}", 48, Mod::Shift);
    assert_eq!(field.string().to_string(), ":root {\n  ");
    let source=":root.dark {\n  --bruhs-canvas: #153548 !important;\n}\n[data-slot=sidebar] { background: #203330; }";
    write(&field, source);
    super::fields::check_color(&w.backgroundColor(), [21, 53, 72], "CSS canvas");
    let position = || {
        control(w, "theme-css-position")
            .downcast::<NSTextField>()
            .expect("cursor")
            .stringValue()
            .to_string()
    };
    field.setSelectedRange(NSRange::new(0, 0));
    assert_eq!(position(), "Ln 1, Col 1");
    field.setSelectedRange(NSRange::new(15, 0));
    assert_eq!(position(), "Ln 2, Col 3");
    let clear = control(w, "theme-css-clear")
        .downcast::<NSButton>()
        .expect("clear");
    assert_eq!(
        clear
            .cell()
            .expect("clear button cell")
            .accessibilityLabel()
            .expect("spoken Clear name")
            .to_string(),
        "Clear CSS"
    );
    clear.scrollRectToVisible(clear.bounds());
    capture("styled");
    escape();
    assert!(w.firstResponder().as_deref() == Some(&*control(w, "theme-css-toggle")));
    press(w, "settings-import-theme");
    let json = editor("theme-import-json");
    assert!(w.firstResponder().as_deref() == Some(&*json));
    capture("import");
    w.setContentSize(NSSize::new(680., 720.));
    capture("narrow-import");
    w.setContentSize(NSSize::new(1152., 814.));
    write(&json, "{broken");
    press(w, "theme-import-save");
    assert!(find_control(w, "theme-import-error").is_some());
    capture("import-error");
    escape();
    assert!(w.firstResponder().as_deref() == Some(&*control(w, "settings-import-theme")));
    let field = editor("theme-css");
    assert_eq!(field.string().to_string(), source);
    assert!(w.makeFirstResponder(Some(&field)));
    let clear = control(w, "theme-css-clear");
    assert!(w.makeFirstResponder(Some(&clear)));
    send_key(w, " ", 49, Mod::empty());
    assert!(w.firstResponder().as_deref() == Some(&*field));
    assert!(field.string().length() == 0);
    assert_eq!(position(), "Ln 1, Col 1");
    toggle();
    super::fields::check_color(&w.backgroundColor(), [20, 18, 16], "cleared CSS");
    press(w, "settings-import-theme");
    let json = editor("theme-import-json");
    write(
        &json,
        r##"{"bruhs-theme":1,"name":"Tide","modes":{"dark":{"canvas":"#173047"}}}"##,
    );
    press(w, "theme-import-save");
    super::fields::check_color(&w.backgroundColor(), [23, 48, 71], "imported canvas");
    assert!(w.firstResponder().as_deref() == Some(&*control(w, "settings-theme-library")));
    capture("imported");
    press(w, "settings-add-theme");
    assert!(!control(w, "theme-editor-save")
        .downcast::<NSButton>()
        .expect("theme save")
        .isEnabled());
    press(w, "settings-import-theme");
    let duplicate = editor("theme-import-json");
    let replacement = r##"{"bruhs-theme":1,"name":"Tide","modes":{"dark":{"canvas":"#292557"}}}"##;
    write(&duplicate, replacement);
    press(w, "theme-import-save");
    assert!(w.firstResponder().as_deref() == Some(&*control(w, "theme-import-cancel")));
    capture("import-review");
    escape();
    assert_eq!(
        editor("theme-import-json").string().to_string(),
        replacement
    );
    press(w, "theme-import-save");
    press(w, "theme-import-copy");
    super::fields::check_color(
        &w.backgroundColor(),
        [23, 48, 71],
        "copy preserves current theme",
    );
    press(w, "settings-close");
    assert_eq!(draft(w).string().to_string(), "Review the garden plan");
}

struct Scene {
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let ready = [
            "draft",
            "settings-add-theme",
            "theme-editor-name",
            "theme-role-canvas",
            "settings-theme-library",
            "theme-library",
            "theme-duplicate",
            "theme-editor-name",
            "theme-editor-save",
            "theme-role-canvas",
            "theme-role-filter",
            "theme-role-value",
            "theme-editor-save",
            "settings-theme-library",
            "draft",
            "settings-theme-Ocean",
            "settings-theme-Grove-Light",
            "appearance-advanced-fonts",
            "settings-font-code",
            "settings-font-prompt",
            "draft",
            "contrast-value",
            "theme-choices",
            "contrast-reset",
            "contrast-value",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                write(&chat, "Review the garden plan");
                assert!(shortcut(w, ",", 43, false));
            }
            1 => {
                capture("original");
                let fonts = control(w, "appearance-advanced-fonts");
                let frame = fonts.convertRect_toView(fonts.bounds(), None);
                assert!(
                    frame.origin.y >= 44. && frame.size.height >= 28.,
                    "Fonts is hidden at the reference desktop size, {frame:?}"
                );
                w.setContentSize(NSSize::new(680., 720.));
                capture("narrow-original");
                w.setContentSize(NSSize::new(1152., 814.));
                check_custom_cards(w, capture);
                press(w, "settings-add-theme");
            }
            2 => {
                let field = control(w, "theme-editor-name")
                    .downcast::<NSTextField>()
                    .expect("theme name");
                assert!(field.currentEditor().is_some(), "Theme name is not focused");
                check_picker(w, capture);
                type_field(w, "theme-editor-name", "Cancel me");
            }
            3 => {
                capture("preview");
                escape();
            }
            4 => {
                capture("cancelled");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "settings-add-theme")));
                press(w, "settings-theme-library");
            }
            5 => {
                capture("library");
                enter(w);
            }
            6 => press(w, "theme-duplicate"),
            7 => {
                type_field(w, "theme-editor-name", "Forest");
                type_field(w, "theme-role-canvas", "invalid");
            }
            8 => press(w, "theme-editor-save"),
            9 => {
                capture("invalid");
                type_field(w, "theme-role-canvas", "#163925");
                press(w, "theme-editor-advanced");
            }
            10 => {
                type_field(w, "theme-role-filter", "sidebar-label");
                enter(w);
            }
            11 => type_field(w, "theme-role-value", "#ffcf86"),
            12 => {
                capture("advanced");
                press(w, "theme-editor-save");
            }
            13 => {
                capture("saved");
                press(w, "settings-close");
            }
            14 => {
                assert_eq!(draft(w).string().to_string(), "Review the garden plan");
                capture("chat");
                assert!(shortcut(w, ",", 43, false));
            }
            15 => {
                let pair = control(w, "settings-theme-Ocean")
                    .downcast::<NSButton>()
                    .expect("Blueberry button");
                assert!(pair
                    .accessibilityLabel()
                    .expect("appearance control")
                    .to_string()
                    .contains("Use Blueberry for light and dark modes"));
                pair.scrollRectToVisible(pair.bounds());
                let cell = pair.cell().expect("theme button cell");
                assert!(cell.isAccessibilityElement());
                assert!(cell.isAccessibilityEnabled());
                assert_eq!(
                    cell.accessibilityLabel(),
                    pair.accessibilityLabel(),
                    "the exposed theme button cell needs its accessible name"
                );
                for key in [
                    "settings-theme-copy-Ocean",
                    "settings-theme-library",
                    "settings-close",
                    "settings-scheme-light",
                ] {
                    let button = control(w, key)
                        .downcast::<NSButton>()
                        .expect("appearance button");
                    let name = button.accessibilityLabel().expect("accessible button");
                    assert!(!name.is_empty(), "{key}");
                    assert_eq!(
                        button.cell().expect("button cell").accessibilityLabel(),
                        Some(name),
                        "{key}"
                    );
                }
                assert!(pair.bounds().size.height >= 27.);
                assert!(pair.visibleRect().size.height >= 27.);
                assert!(w.makeFirstResponder(Some(&pair)));
                send_key(w, " ", 49, Mod::empty());
                assert!(w.firstResponder().as_deref() == Some(&*pair));
                capture("pair");
                for key in ["theme-light-family", "theme-dark-family"] {
                    let picker = control(w, key)
                        .downcast::<NSButton>()
                        .expect("theme picker");
                    let name = picker
                        .cell()
                        .expect("picker cell")
                        .accessibilityLabel()
                        .expect("family name");
                    assert!(name.to_string().contains("Blueberry"));
                    press(w, key);
                    let options = control(w, "theme-choices")
                        .downcast::<NSTableView>()
                        .expect("theme options");
                    assert_eq!(options.selectedRow(), 2);
                    escape();
                    assert!(w.firstResponder().as_deref() == Some(&*control(w, key)));
                }
                press(w, "settings-theme-copy-Ocean");
                assert!(control(w, "theme-editor-name")
                    .downcast::<NSTextField>()
                    .expect("preset copy")
                    .stringValue()
                    .to_string()
                    .starts_with("Blueberry"));
                escape();
                assert!(
                    w.firstResponder().as_deref()
                        == Some(&*control(w, "settings-theme-copy-Ocean"))
                );
            }
            16 => {
                press(w, "settings-theme-Grove-Light");
                for key in ["settings-theme-Grove-Light", "settings-theme-Ocean-Dark"] {
                    let active = control(w, key).downcast::<NSButton>().expect("swatch");
                    assert!(active.title().to_string().contains('✓'));
                    assert!(active
                        .accessibilityLabel()
                        .expect("appearance control")
                        .to_string()
                        .contains("selected"));
                }
                capture("split");
                press(w, "settings-scheme-light");
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "settings-scheme-light"))
                );
                capture("light");
                press(w, "settings-scheme-dark");
                press(w, "settings-theme-Bruhs");
                press(w, "width-wide");
                press(w, "settings-close");
                assert!(shortcut(w, ",", 43, false));
                assert!(control(w, "width-wide")
                    .downcast::<NSButton>()
                    .expect("appearance control")
                    .title()
                    .to_string()
                    .contains('✓'));
            }
            17 => {
                assert!(find_control(w, "settings-font-code").is_none());
                let fonts = control(w, "appearance-advanced-fonts");
                fonts.scrollRectToVisible(fonts.bounds());
                press(w, "appearance-advanced-fonts");
                assert!(w.firstResponder().as_deref() == Some(&*fonts));
            }
            18 => {
                let code = control(w, "settings-font-code");
                code.scrollRectToVisible(code.bounds());
                capture("fonts");
                w.setContentSize(NSSize::new(680., 720.));
                code.scrollRectToVisible(code.bounds());
                capture("narrow-fonts");
                w.setContentSize(NSSize::new(1152., 814.));
                press(w, "settings-font-code");
                let list = control(w, "theme-choices")
                    .downcast::<NSTableView>()
                    .expect("typefaces");
                assert!(w.firstResponder().as_deref() == Some(&*list));
                let index = peel::FontFamily::available()
                    .iter()
                    .position(|face| face.name() == "Menlo")
                    .expect("macOS Menlo")
                    + 1;
                list.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(index),
                    false,
                );
                enter(w);
                press(w, "settings-separate-fonts");
            }
            19 => {
                for key in [
                    "settings-font-prompt",
                    "settings-font-code",
                    "settings-font-terminal",
                ] {
                    assert!(control(w, key)
                        .downcast::<NSButton>()
                        .expect("appearance control")
                        .title()
                        .to_string()
                        .contains("Menlo"));
                }
                let terminal = control(w, "settings-font-terminal");
                terminal.scrollRectToVisible(terminal.bounds());
                capture("separate");
                press(w, "appearance-advanced-fonts");
                assert!(find_control(w, "settings-font-interface").is_none());
                assert!(shortcut(w, "f", 3, false));
                type_field(w, "settings-search", "interface font");
                enter(w);
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "settings-font-interface"))
                );
                press(w, "settings-font-interface");
                escape();
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "settings-font-interface"))
                );
                press(w, "settings-close");
            }
            20 => {
                let chat = draft(w);
                assert_eq!(chat.string().to_string(), "Review the garden plan");
                assert_eq!(
                    chat.font()
                        .expect("prompt font")
                        .familyName()
                        .expect("prompt font family")
                        .to_string(),
                    "Menlo"
                );
                capture("shared-prompt");
                assert!(shortcut(w, ",", 43, false));
            }
            21 => {
                assert!(shortcut(w, "f", 3, false));
                type_field(w, "settings-search", "contrast");
                enter(w);
                let value = control(w, "contrast-value");
                assert!(w.firstResponder().as_deref() == Some(&*value));
                assert!(find_control(w, "contrast-reset").is_none());
                send_key(w, " ", 49, Mod::empty());
            }
            22 => {
                let options = control(w, "theme-choices")
                    .downcast::<NSTableView>()
                    .expect("contrast options");
                assert_eq!(options.selectedRow(), 10);
                for _ in 0..10 {
                    send_key(w, "\u{f701}", 125, Mod::Function);
                }
                assert_eq!(options.selectedRow(), 20);
                capture("contrast-options");
                enter(w);
            }
            23 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "contrast-value")));
                super::fields::check_color(&w.backgroundColor(), [8, 7, 6], "150% contrast window");
                for (key, label) in [
                    ("contrast-value", "Contrast, 150%"),
                    ("contrast-reset", "Reset contrast to 100%"),
                    ("contrast-more", "Increase contrast"),
                    ("contrast-less", "Decrease contrast"),
                    ("wrap-default", "Word wrap, Diffs and previews (default)"),
                ] {
                    let button = control(w, key)
                        .downcast::<NSButton>()
                        .expect("Interface control");
                    let name = button
                        .cell()
                        .expect("button cell")
                        .accessibilityLabel()
                        .expect("spoken value");
                    assert!(name.to_string().contains(label), "{name} at {key}");
                    assert!(button.bounds().size.height >= 30., "{key}");
                }
                press(w, "wrap-on");
                let wrap = control(w, "wrap-on")
                    .downcast::<NSButton>()
                    .expect("all wrapping");
                assert!(wrap.title().to_string().contains('✓'));
                wrap.scrollRectToVisible(wrap.bounds());
                capture("contrast");
                w.setContentSize(NSSize::new(430., 720.));
                let less = control(w, "contrast-less");
                less.scrollRectToVisible(less.bounds());
                capture("compact-contrast");
                assert!(w.makeFirstResponder(Some(&less)));
                send_key(w, " ", 49, Mod::empty());
                assert!(w.firstResponder().as_deref() == Some(&*less));
                press(w, "contrast-value");
                let options = control(w, "theme-choices")
                    .downcast::<NSTableView>()
                    .expect("contrast options");
                assert_eq!(options.selectedRow(), 19);
                escape();
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "contrast-value")));
                press(w, "contrast-reset");
            }
            24 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "contrast-value")));
                super::fields::check_color(
                    &w.backgroundColor(),
                    [20, 18, 16],
                    "default contrast window",
                );
                assert!(find_control(w, "contrast-reset").is_none());
                assert!(control(w, "wrap-on")
                    .downcast::<NSButton>()
                    .expect("all wrapping")
                    .title()
                    .to_string()
                    .contains('✓'));
                w.setContentSize(NSSize::new(1152., 814.));
                press(w, "settings-close");
            }
            25 => {
                assert_eq!(draft(w).string().to_string(), "Review the garden plan");
                assert!(shortcut(w, ",", 43, false));
                press(w, "settings-add-theme");
                check_custom_css(w, capture);
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Appearance stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(155)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Appearance step");
            return;
        }
        if result.is_ok() {
            println!("AppKit Appearance settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false));
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            dir,
            deadline: Instant::now() + Duration::from_secs(20),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
