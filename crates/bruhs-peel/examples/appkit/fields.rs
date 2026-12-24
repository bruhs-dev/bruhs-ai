use super::mac::{
    control, draft, press, save_window, schedule_driver, send_key, shortcut, test_window,
};
use bruhs_models::logic::commands::COMPOSER_PLACEHOLDER;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSColorSpace, NSEventModifierFlags as Mod,
    NSForegroundColorAttributeName, NSPasteboard, NSPasteboardTypeString, NSText, NSTextField,
    NSTextInputClient, NSTextView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};
use std::path::{Path, PathBuf};

pub fn run(folder: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&folder)?;
    let temp = bruhs_os::temp::tempdir()?;
    let file = temp.path().join("workspace.json");
    let workspace = serde_json::json!({
        "appearance": {"scheme":"dark"},
        "custom_themes": {"dark":"ink", "themes":[{
            "bruhs-theme":1,"name":"Ink","modes":{"dark":{
                "field":"#fffdfc","text":"#fefefe","text-body":"#efefef",
                "field-placeholder":"#444455","accent":"#fefefe"
            }}
        }]},
        "threads":[{"id":"a","title":"Field colors","project_name":"","messages":[]}]
    });
    std::fs::write(&file, workspace.to_string())?;
    let model = bruhs_peel::open_snapshot(&file)?;
    drop(temp);
    schedule_driver(true, move || {
        let ok = std::panic::catch_unwind(|| check(&folder)).is_ok();
        std::process::exit(i32::from(!ok));
    });
    peel::run("Peel checks", 1280, 900, model)
}

pub(super) fn check_color(color: &NSColor, expected: [u8; 3], message: &str) {
    let rgb = color
        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
        .expect("sRGB field ink");
    let channels = [
        rgb.redComponent(),
        rgb.greenComponent(),
        rgb.blueComponent(),
    ];
    assert!(
        channels
            .into_iter()
            .zip(expected)
            .all(|(sample, byte)| (sample * 255. - f64::from(byte)).abs() < 2.),
        "{message}, got {channels:?}"
    );
}

fn first_letter_bottom(window: &NSWindow, field: &NSTextField) -> isize {
    let content = window.contentView().expect("window content");
    let area = field.convertRect_toView(field.bounds(), Some(&content));
    let letter = NSRect::new(
        NSPoint::new(area.origin.x + 2., area.origin.y - 2.),
        NSSize::new(7., area.size.height + 4.),
    );
    let image = content
        .bitmapImageRepForCachingDisplayInRect(letter)
        .expect("letter bitmap");
    content.cacheDisplayInRect_toBitmapImageRep(letter, &image);
    (0..image.pixelsHigh())
        .rev()
        .find(|y| {
            (0..image.pixelsWide()).any(|x| {
                image
                    .colorAtX_y(x, *y)
                    .and_then(|color| color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()))
                    .is_some_and(|color| color.greenComponent() < 0.4)
            })
        })
        .expect("drawn letter")
}

fn check_resting_text(window: &NSWindow, field: &NSTextField) {
    let editor = field.currentEditor().expect("focused field");
    editor.setSelectedRange(NSRange::new(editor.string().length(), 0));
    let editing = first_letter_bottom(window, field);
    assert!(window.makeFirstResponder(None));
    assert!(field.currentEditor().is_none());
    let resting = first_letter_bottom(window, field);
    assert_eq!(resting, editing, "field text moves when it takes focus");
    assert!(window.makeFirstResponder(Some(field)));
}

fn check_pasted_lines(field: &NSTextField) {
    // SAFETY: The mounted field accepts a nil sender, as keyboard navigation sends it.
    unsafe { field.selectText(None) };
    let editor = field
        .currentEditor()
        .and_then(|editor| editor.downcast::<NSTextView>().ok())
        .expect("field editor");
    let pasteboard = NSPasteboard::pasteboardWithUniqueName();
    pasteboard.clearContents();
    // SAFETY: AppKit owns this process-lifetime string constant.
    let text = unsafe { NSPasteboardTypeString };
    assert!(pasteboard.setString_forType(&NSString::from_str("wide\nwidth"), text));
    assert!(editor.readSelectionFromPasteboard(&pasteboard));
    assert_eq!(field.stringValue().to_string(), "wide width");
}

fn check(folder: &Path) {
    let window = test_window();
    let editor = draft(&window);
    let text: &NSText = &editor;
    assert!(window.makeFirstResponder(Some(&editor)));
    save_window(&window, &folder.join("composer.png"));
    check_color(
        &editor.textColor().expect("composer text"),
        [0; 3],
        "composer foreground must switch to black",
    );
    check_color(
        &editor.insertionPointColor(),
        [0; 3],
        "composer caret must be visible",
    );
    check_color(
        &editor.backgroundColor(),
        [255, 253, 252],
        "composer field fill",
    );
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*editor)
            .expect("composer label")
            .to_string(),
        COMPOSER_PLACEHOLDER
    );
    let hint = editor
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|view| view.downcast::<NSTextField>().ok())
        .find(|label| label.stringValue().to_string() == COMPOSER_PLACEHOLDER)
        .expect("composer hint");
    assert!(!hint.isHidden());
    check_color(
        &hint.textColor().expect("hint ink"),
        [68, 68, 85],
        "composer placeholder",
    );
    assert!(editor.string().is_empty());
    // SAFETY: This fixture owns the focused editor. Its empty string starts at UTF-16 offset zero.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("Keep 🍊"), NSRange::new(0, 0));
    }
    assert!(hint.isHidden());
    let selected = NSRange::new(5, 2);
    text.setSelectedRange(selected);
    assert!(shortcut(&window, ",", 43, false));
    let search = control(&window, "settings-search")
        .downcast::<NSTextField>()
        .expect("Settings search");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*search)
            .expect("search label")
            .to_string(),
        "Search"
    );
    check_color(
        &search.textColor().expect("search ink"),
        [0; 3],
        "search foreground must switch to black",
    );
    save_window(&window, &folder.join("settings.png"));
    let placeholder = search
        .placeholderAttributedString()
        .expect("search placeholder");
    assert!(placeholder.length() > 0);
    // SAFETY: Offset zero is in the nonempty placeholder, and no effective range is requested.
    let hint_color = unsafe {
        placeholder.attribute_atIndex_effectiveRange(
            NSForegroundColorAttributeName,
            0,
            std::ptr::null_mut(),
        )
    }
    .expect("search hint ink")
    .downcast::<NSColor>()
    .expect("hint color");
    check_color(&hint_color, [68, 68, 85], "search placeholder");
    assert!(shortcut(&window, "f", 3, false));
    let field = search
        .currentEditor()
        .expect("focused search")
        .downcast::<NSTextView>()
        .expect("field editor");
    send_key(&window, "width", 13, Mod::empty());
    assert_eq!(search.stringValue().to_string(), "width");
    assert!(window.firstResponder().as_deref() == Some(&*field));
    check_color(
        &field.textColor().expect("typed ink"),
        [0; 3],
        "typed search text",
    );
    check_color(
        &field.insertionPointColor(),
        [0; 3],
        "search caret must be visible",
    );
    save_window(&window, &folder.join("search.png"));
    check_resting_text(&window, &search);
    check_pasted_lines(&search);
    send_key(&window, "\u{1b}", 53, Mod::empty());
    assert!(search.stringValue().is_empty());
    press(&window, "settings-close");
    assert_eq!(draft(&window), editor);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(text.selectedRange(), selected);
    assert_eq!(editor.string().to_string(), "Keep 🍊");
    save_window(&window, &folder.join("restored.png"));
    let undo = editor.undoManager().expect("composer undo");
    assert!(undo.canUndo());
    undo.undo();
    assert!(editor.string().is_empty());
    assert!(!hint.isHidden());
    assert!(undo.canRedo());
    undo.redo();
    assert_eq!(editor.string().to_string(), "Keep 🍊");
    assert!(shortcut(&window, "s", 1, false));
    let button = control(&window, "stash");
    let label = if let Some(count) = button.downcast_ref::<NSButton>() {
        assert_eq!(count.title().to_string(), "1");
        assert!(count.image().is_some());
        check_color(
            &count.contentTintColor().expect("saved prompt count ink"),
            [0; 3],
            "saved prompt count must be visible",
        );
        count.accessibilityLabel()
    } else {
        super::mac::drawn_button(&button).accessibilityLabel()
    };
    assert_eq!(
        label.expect("saved prompt button name").to_string(),
        "Saved prompts (1)"
    );
    save_window(&window, &folder.join("saved.png"));
    press(&window, "stash");
    control(&window, "saved-prompts");
    press(&window, "close-prompts");
    println!("AppKit field colors, selection and undo passed");
}
