use super::*;
use objc2_foundation::NSSize;

const CSV: &str = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";

pub(super) fn run(done: impl FnOnce() + Send + 'static) {
    const STEPS: [Step; 8] = [
        ("life-first", invalid),
        ("life-notice", import),
        ("life-notice", review),
        ("life-privacy-text", workout),
        ("life-records", handoff),
        ("draft", check_prompt),
        ("life-privacy-text", restored),
        ("life-records", deleted),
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

fn pressed(key: &str) -> bool {
    let button = control(&test_window(), key)
        .downcast::<objc2_app_kit::NSButton>()
        .expect("privacy toggle");
    objc2_app_kit::NSAccessibility::accessibilityValue(&*button)
        .expect("announced toggle state")
        .downcast::<objc2_foundation::NSNumber>()
        .expect("numeric toggle state")
        .boolValue()
}

fn quick_entry(expected: &str) {
    let window = test_window();
    let action = control(&window, "life-primary-entry")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("primary entry");
    let name = objc2_app_kit::NSAccessibility::accessibilityLabel(&*action)
        .expect("accessible entry action")
        .to_string();
    assert_eq!(name, expected);
    assert!(window.makeFirstResponder(Some(&action)));
    send_key(&window, " ", 49, Mod::empty());
    let field = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("entry field");
    assert!(
        field.currentEditor().is_some(),
        "Entry action did not focus the form"
    );
}

fn invalid() {
    let window = test_window();
    press(&window, "life-privacy");
    quick_entry("Add transaction");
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
    assert!(!pressed("life-access"));
    assert!(!pressed("life-amounts"));
    capture("review");
    press(&window, "life-spend");
    let account = control(&window, "life-peer-first")
        .downcast::<NSTextField>()
        .expect("account name beside transactions");
    let merchant = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("merchant");
    assert_eq!(
        objc2_app_kit::NSAccessibility::accessibilityLabel(&*account)
            .expect("account label")
            .to_string(),
        bruhs_models::finance_copy::ACCOUNT_NAME.label
    );
    let left = merchant.convertRect_toView(merchant.bounds(), None);
    let right = account.convertRect_toView(account.bounds(), None);
    assert!(left.origin.x + left.size.width < right.origin.x);
    assert!((left.origin.y - right.origin.y).abs() < 2.);
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("paired transactions");
    assert_eq!(rows.numberOfRows(), 2);
    assert!(rows.visibleRect().size.height >= 104.);
    capture("paired");
    super::super::local_inbox::type_field(&window, "life-peer-first", "Checking");
    enter(&window);
    let amount = control(&window, "life-peer-second")
        .downcast::<NSTextField>()
        .expect("account amount");
    assert!(amount.currentEditor().is_some());
    press(&window, "life-account");
    let retained = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("retained account");
    assert_eq!(retained.stringValue().to_string(), "Checking");
    let transactions = control(&window, "life-peer-records")
        .downcast::<NSTableView>()
        .expect("transactions beside account");
    assert_eq!(transactions.numberOfRows(), 2);
    capture("account-draft");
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
    assert!(pressed("life-access"));
    assert!(!pressed("life-amounts"));
    capture("privacy");
    press(&window, "life-health");
    press(&window, "life-providers");
    window.setContentSize(NSSize::new(540., 580.));
    quick_entry("Log workout");
    window.setContentSize(NSSize::new(1280., 900.));
    super::super::local_inbox::type_field(&window, "life-first", "Walk");
    super::super::local_inbox::type_field(&window, "life-second", "30");
    enter(&window);
}

fn handoff() {
    let window = test_window();
    assert!(!pressed("life-access"));
    let count = control(&window, "life-value-1")
        .downcast::<NSTextField>()
        .expect("workout total");
    assert_eq!(count.stringValue().to_string(), "1");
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
    let cell = rows
        .viewAtColumn_row_makeIfNecessary(0, 1, true)
        .expect("Rent row");
    let button = cell
        .subviews()
        .to_vec()
        .into_iter()
        .find(|v| {
            objc2_app_kit::NSAccessibility::accessibilityIdentifier(&**v)
                .is_some_and(|key| key.to_string() == "life-delete-record")
        })
        .expect("inline delete action")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("delete button");
    let name = objc2_app_kit::NSAccessibility::accessibilityLabel(&*button)
        .expect("accessible delete name")
        .to_string();
    assert!(
        name.contains("Delete transaction") && name.contains("Rent"),
        "{name}"
    );
    assert!(button.visibleRect().size.width >= 24.);
    assert!(objc2_app_kit::NSAccessibility::accessibilityPerformPress(
        &*button
    ));
    assert!(!objc2_app_kit::NSAccessibility::accessibilityPerformPress(
        &*button
    ));
}

fn deleted() {
    let window = test_window();
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("remaining transaction");
    assert_eq!(rows.numberOfRows(), 1);
    assert!(window.firstResponder().as_deref() == Some(&*rows));
    send_key(&window, "\u{f729}", 115, Mod::Function);
    enter(&window);
    let detail = control(&window, "life-detail")
        .downcast::<NSTextView>()
        .expect("remaining transaction");
    assert!(detail.string().to_string().contains("Coffee"));
    capture("deleted");
}
