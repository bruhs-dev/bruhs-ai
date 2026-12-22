use super::*;
use objc2_foundation::NSSize;

const CSV: &str = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";

pub(super) fn run(done: impl FnOnce() + Send + 'static) {
    const STEPS: [Step; 7] = [
        ("life-first", invalid),
        ("life-notice", import),
        ("life-notice", review),
        ("life-privacy-text", workout),
        ("life-records", handoff),
        ("draft", check_prompt),
        ("life-privacy-text", restored),
    ];
    advance(&STEPS, done);
}

type Step = (&'static str, fn());

fn advance(steps: &'static [Step], done: impl FnOnce() + Send + 'static) {
    let Some((&(key, step), remaining)) = steps.split_first() else {
        done();
        return;
    };
    wait(key, Instant::now(), step, move || advance(remaining, done));
}

fn capture(name: &str) {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(2).expect("capture directory"));
    let window = test_window();
    for (width, height, suffix) in [(540., 580., "-short"), (1280., 900., "")] {
        window.setContentSize(NSSize::new(width, height));
        if matches!(name, "invalid" | "imported" | "review" | "reopened") {
            let help = control(&window, "life-summary")
                .downcast::<NSTextView>()
                .expect("local import instructions");
            assert!(help.string().to_string().ends_with("Nothing is uploaded."));
            // SAFETY: The live text view owns its layout objects on the main thread.
            let (layout, container) = unsafe {
                (
                    help.layoutManager().expect("layout manager"),
                    help.textContainer().expect("text container"),
                )
            };
            layout.ensureLayoutForTextContainer(&container);
            let glyph = layout.glyphIndexForCharacterAtIndex(help.string().length() - 1);
            let rect = layout.boundingRectForGlyphRange_inTextContainer(
                objc2_foundation::NSRange::new(glyph, 1),
                &container,
            );
            let viewport = help.visibleRect();
            let bottom = help.textContainerOrigin().y + rect.origin.y + rect.size.height;
            println!("CSV help {name}{suffix}: {bottom} of {viewport:?}");
            assert!(
                viewport.origin.y.abs() < 1. && bottom <= viewport.size.height + 1.,
                "Clipped import instructions at {width}x{height}"
            );
        }
        let content = window.contentView().expect("window content");
        super::super::mac::save_view(&content, &dir.join(format!("{name}{suffix}.png")));
    }
}

fn invalid() {
    let window = test_window();
    press(&window, "life-csv");
    replace("", "Personal");
}

fn replace(old: &str, new: &str) {
    let window = test_window();
    let editor = control(&window, "life-first")
        .downcast::<NSTextView>()
        .expect("CSV editor");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().to_string(), old);
    assert_eq!(
        objc2_app_kit::NSAccessibility::accessibilityLabel(&*editor)
            .expect("label")
            .to_string(),
        "Finance CSV rows"
    );
    super::super::local_inbox::write(&editor, new);
    press(&window, "life-save");
}

fn notice(expected: &str) {
    let message = control(&test_window(), "life-notice")
        .downcast::<NSTextView>()
        .expect("result");
    assert_eq!(message.string().to_string(), expected);
}

fn import() {
    notice("No valid CSV rows found.");
    capture("invalid");
    replace("Personal", CSV);
}

fn review() {
    notice("Imported 2 transactions locally.");
    let window = test_window();
    let editor = control(&window, "life-first")
        .downcast::<NSTextView>()
        .expect("editor");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().length(), 0);
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("transactions");
    assert_eq!(rows.numberOfRows(), 2);
    capture("imported");
    assert!(window.makeFirstResponder(Some(&rows)));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    let saved = control(&window, "life-detail")
        .downcast::<NSTextView>()
        .expect("selected transaction")
        .string()
        .to_string();
    assert!(
        saved.contains("Coffee") && saved.contains("5.25"),
        "{saved}"
    );
    capture("review");
    press(&window, "life-privacy");
    press(&window, "life-access");
}

fn workout() {
    let window = test_window();
    let state = control(&window, "life-privacy-text")
        .downcast::<NSTextView>()
        .expect("privacy");
    assert!(state
        .string()
        .to_string()
        .contains("Exact amounts are hidden."));
    capture("privacy");
    press(&window, "life-health");
    super::super::local_inbox::type_field(&window, "life-first", "Walk");
    super::super::local_inbox::type_field(&window, "life-second", "30");
    enter(&window);
}

fn handoff() {
    let window = test_window();
    capture("workout");
    press(&window, "life-privacy");
    let state = control(&window, "life-privacy-text")
        .downcast::<NSTextView>()
        .expect("privacy");
    assert!(state.string().to_string().contains("Agent access is off."));
    press(&window, "life-ask");
}

fn check_prompt() {
    let window = test_window();
    let text = draft(&window).string().to_string();
    assert!(text.starts_with("untouched draft\n\n") && text.contains("[amount redacted]"));
    assert!(!text.contains("5.25") && !text.contains("Health (") && !text.contains("Workouts:"));
    capture("handoff");
    navigate(&window, "Life");
}

fn restored() {
    let window = test_window();
    press(&window, "life-health");
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("workouts");
    assert_eq!(rows.numberOfRows(), 1);
    press(&window, "life-finance");
    press(&window, "life-csv");
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("transactions");
    assert_eq!(rows.numberOfRows(), 2);
    capture("reopened");
}
