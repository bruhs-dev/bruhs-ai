use super::*;
use objc2_foundation::NSSize;

const CSV: &str = "Coffee, Food, -5.25, client meeting\nRent, Home, -1200";

pub(super) fn run(done: impl FnOnce() + Send + 'static) {
    const STEPS: [Step; 13] = [
        ("life-first", invalid),
        ("life-notice", import),
        ("life-notice", review),
        ("life-privacy-text", workout),
        ("life-records", handoff),
        ("draft", check_prompt),
        ("life-privacy-text", restored),
        ("life-records", deleted),
        ("life-budget-count", saved_budget),
        ("life-notice", imported_card),
        ("life-observations", observations),
        ("life-observation-empty", after_observation),
        ("life-observation-empty", reloaded_observation),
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
            if suffix.is_empty() && matches!(name, "review" | "reopened") {
                show_on_dashboard(&help);
            }
            let (bottom, viewport) = last_line(&help);
            println!("CSV help {name}{suffix}: {bottom} of {viewport:?}");
            assert!(
                viewport.origin.y.abs() < 1. && bottom <= viewport.size.height + 1.,
                "Clipped import instructions at {width}x{height}"
            );
        }
        if suffix.is_empty() && matches!(name, "invalid" | "imported") {
            compare_dashboard(name);
        }
        let content = window.contentView().expect("window content");
        super::super::mac::save_view(&content, &dir.join(format!("{name}{suffix}.png")));
    }
}

fn last_line(document: &NSTextView) -> (f64, objc2_foundation::NSRect) {
    // SAFETY: The live text view owns its layout objects on the main thread.
    let (layout, container) = unsafe {
        (
            document.layoutManager().expect("layout manager"),
            document.textContainer().expect("text container"),
        )
    };
    layout.ensureLayoutForTextContainer(&container);
    let glyph = layout.glyphIndexForCharacterAtIndex(document.string().length() - 1);
    let rect = layout.boundingRectForGlyphRange_inTextContainer(
        objc2_foundation::NSRange::new(glyph, 1),
        &container,
    );
    let viewport = document.visibleRect();
    let bottom = document.textContainerOrigin().y + rect.origin.y + rect.size.height;
    (bottom, viewport)
}

fn check_dashboard_controls() {
    let window = test_window();
    let marker = objc2::MainThreadMarker::new().expect("main thread");
    for key in [
        "life-entries",
        "life-privacy",
        "life-insights",
        "life-providers",
        "life-spend",
        "life-account",
        "life-budget",
        "life-income",
        "life-holding",
        "life-csv",
    ] {
        let button = control(&window, key)
            .downcast::<objc2_app_kit::NSButton>()
            .expect("navigation button");
        let title = button.title();
        let measure = NSTextField::labelWithString(&title, marker);
        measure.setFont(button.font().as_deref());
        let required = measure.cell().expect("button title").cellSize().width;
        let visible = button.visibleRect().size;
        assert!(
            visible.width >= required && visible.height >= 30.,
            "{key} needs {required}pt, has {visible:?}"
        );
        let cell = button.cell().expect("navigation button cell");
        let label = objc2_app_kit::NSAccessibility::accessibilityLabel(&*cell)
            .expect("accessible page label");
        assert!(button.isEnabled() && label.to_string().starts_with(&title.to_string()));
    }
}

fn show_on_dashboard(view: &objc2_app_kit::NSView) {
    let page = control(&test_window(), "life-dashboard")
        .downcast::<objc2_app_kit::NSScrollView>()
        .expect("Finance scroll area")
        .documentView()
        .expect("Finance dashboard");
    page.scrollRectToVisible(view.convertRect_toView(view.bounds(), Some(&page)));
}

fn compare_dashboard(name: &str) {
    use objc2_app_kit::{NSAccessibility, NSScrollView};
    use objc2_foundation::NSPoint;
    let window = test_window();
    let scroll = control(&window, "life-dashboard")
        .downcast::<NSScrollView>()
        .expect("Scrollable CSV dashboard");
    assert_eq!(
        scroll
            .accessibilityLabel()
            .expect("Finance label")
            .to_string(),
        "Finance"
    );
    let result = control(&window, "life-notice")
        .downcast::<NSTextField>()
        .expect("single-line result");
    let size = result.cell().expect("result cell").cellSize();
    let visible = result.bounds().size;
    println!("Finance result {name} needs {size:?}, visible={visible:?}");
    assert!(size.width <= visible.width && size.height <= visible.height);
    let tree = crate::search_details::accessible_values(&window.contentView().expect("content"));
    assert!(tree.contains(&result.stringValue().to_string()));
    assert!(tree.iter().any(|value| value == "Dismiss"));
    let page = scroll.documentView().expect("Finance cards");
    let before = page.visibleRect();
    let position = |key| {
        let view = control(&window, key);
        view.convertRect_toView(view.bounds(), Some(&page))
    };
    let transaction = position("life-ledger-title");
    let account = position("life-peer-title");
    let budget = position("life-budget-title");
    let csv = position("life-import-title");
    let submit = position("life-save");
    let source = position("life-source-title");
    assert!(page.isFlipped());
    assert!(transaction.origin.x < account.origin.x);
    assert!((transaction.origin.y - account.origin.y).abs() < 1.);
    assert!(transaction.origin.y < budget.origin.y && budget.origin.y < csv.origin.y);
    assert!(csv.origin.y < submit.origin.y && submit.origin.y < source.origin.y);
    println!(
        "Finance CSV {name} page={:?} viewport={before:?} submit={submit:?}",
        page.bounds()
    );
    assert!(submit.origin.y + submit.size.height <= before.origin.y + before.size.height + 1.);
    assert!(csv.origin.y >= before.origin.y && submit.size.height >= 30.);
    if name == "invalid" {
        page.scrollPoint(NSPoint::new(
            0.,
            page.bounds().size.height - before.size.height,
        ));
        assert!(
            source.origin.y + source.size.height
                <= page.visibleRect().origin.y + before.size.height + 1.
        );
        dashboard_capture("invalid-dashboard");
    } else {
        page.scrollPoint(NSPoint::new(0., 0.));
        check_dashboard_controls();
        dashboard_capture("imported-dashboard");
        page.scrollPoint(NSPoint::new(0., transaction.origin.y - 13.));
        let records = position("life-records");
        let top = page.visibleRect().origin.y;
        assert!(
            records.origin.y >= top
                && records.origin.y + records.size.height <= top + before.size.height + 1.
        );
        assert!(csv.origin.y + csv.size.height <= top + before.size.height);
        for key in [
            "life-save",
            "life-manual-status",
            "life-import-status",
            "life-bank-status",
        ] {
            let rect = position(key);
            let bottom = rect.origin.y + rect.size.height - top;
            println!(
                "Finance review {key} bottom={bottom} viewport={}",
                before.size.height
            );
            assert!(
                rect.origin.y >= top && bottom <= before.size.height + 1.,
                "Finance source status clipped: {key}"
            );
        }
        println!(
            "Finance review at y={top} transactions={records:?} budgets={budget:?} import={csv:?}"
        );
        dashboard_capture("review-dashboard");
    }
    page.scrollPoint(before.origin);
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
    let message = control(&test_window(), "life-notice");
    if let Some(label) = message.downcast_ref::<NSTextField>() {
        assert_eq!(label.stringValue().to_string(), expected);
    } else {
        let text = message.downcast::<NSTextView>().expect("result");
        assert_eq!(text.string().to_string(), expected);
        let (bottom, visible) = last_line(&text);
        assert!(visible.origin.y.abs() < 1. && bottom <= visible.size.height + 1.);
    }
}

fn dismiss_notice(editor: &str, keyboard: bool) {
    use objc2_app_kit::{NSAccessibility, NSButton};
    let window = test_window();
    let dismiss = control(&window, "life-notice-dismiss")
        .downcast::<NSButton>()
        .expect("Dismiss");
    let cell = dismiss.cell().expect("dismiss cell");
    assert_eq!(
        cell.accessibilityLabel()
            .expect("dismiss label")
            .to_string(),
        "Dismiss"
    );
    assert!(dismiss.bounds().size.width >= cell.cellSize().width);
    if keyboard {
        assert!(window.makeFirstResponder(Some(&dismiss)));
        send_key(&window, " ", 49, Mod::empty());
    } else {
        assert!(cell.isAccessibilityElement());
        use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSRunLoop};
        let _ = cell.accessibilityPerformPress();
        let deadline = Instant::now() + Duration::from_secs(2);
        while find_control(&window, "life-notice-dismiss").is_some() && Instant::now() < deadline {
            // SAFETY: The default run loop mode lives for the process.
            let mode = unsafe { NSDefaultRunLoopMode };
            NSRunLoop::currentRunLoop()
                .runMode_beforeDate(mode, &NSDate::dateWithTimeIntervalSinceNow(0.02));
        }
    }
    assert!(find_control(&window, "life-notice").is_none());
    assert!(find_control(&window, "life-notice-dismiss").is_none());
    assert!(window.firstResponder().as_deref() == Some(&*control(&window, editor)));
}

fn import() {
    notice("No valid CSV rows found.");
    capture("invalid");
    let window = test_window();
    window.setContentSize(NSSize::new(540., 580.));
    notice("No valid CSV rows found.");
    dismiss_notice("life-first", true);
    dashboard_capture("invalid-dismissed-short");
    window.setContentSize(NSSize::new(1280., 900.));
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
    dismiss_notice("life-first", false);
    let page = control(&window, "life-dashboard")
        .downcast::<objc2_app_kit::NSScrollView>()
        .expect("dashboard")
        .documentView()
        .expect("cards");
    let title = control(&window, "life-ledger-title");
    let top = title
        .convertRect_toView(title.bounds(), Some(&page))
        .origin
        .y
        - 13.;
    page.scrollPoint(objc2_foundation::NSPoint::new(0., top));
    dashboard_capture("result-dismissed");
    show_on_dashboard(&rows);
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
    let transactions = control(&window, "life-spend");
    show_on_dashboard(&transactions);
    assert!(window.makeFirstResponder(Some(&transactions)));
    send_key(&window, " ", 49, Mod::empty());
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
    show_on_dashboard(&rows);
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
    press(&window, "life-spend");
    budget();
}

fn dashboard_capture(name: &str) {
    let dir = std::path::PathBuf::from(std::env::args_os().nth(2).expect("capture directory"));
    super::super::mac::save_view(
        &test_window().contentView().expect("content"),
        &dir.join(format!("{name}.png")),
    );
}

fn check_fields(window: &objc2_app_kit::NSWindow) {
    for key in [
        "life-first",
        "life-second",
        "life-third",
        "life-peer-first",
        "life-peer-second",
        "life-budget-category",
        "life-budget-limit",
        "life-income-name",
        "life-income-amount",
        "life-holding-symbol",
        "life-holding-value",
    ] {
        let field = control(window, key)
            .downcast::<NSTextField>()
            .expect("finance field");
        let font = field.font().expect("field font").fontName().to_string();
        assert!(!font.starts_with('.'), "{key} uses {font}");
        // SAFETY: The framed field stays in the window during this check.
        let frame = unsafe { field.superview() }.expect("field frame");
        let layer = frame.layer().expect("field layer");
        let outer = frame.bounds().size.height;
        assert!((outer - 36.).abs() < 0.5, "{key} is {outer} points high");
        assert!(layer.borderWidth() >= 1. && layer.cornerRadius() > 0.);
        let inner = field.frame();
        let line = field.intrinsicContentSize().height;
        let middle = inner.origin.y + line / 2.;
        println!("field {key} font={font} height={outer} text middle={middle}");
        assert!(
            (middle - outer / 2.).abs() <= 1.,
            "{key} text sits at {middle}"
        );
        for y in [2., outer - 2.] {
            // SAFETY: The frame's superview stays in the window during this check.
            let parent = unsafe { frame.superview() }.expect("frame parent");
            let point = frame.convertPoint_toView(
                objc2_foundation::NSPoint::new(inner.origin.x + 4., y),
                Some(&parent),
            );
            let hit = frame.hitTest(point).expect("field press");
            assert!(hit.isDescendantOf(&field), "{key} ignores a press at {y}");
        }
    }
}

fn check_rows(window: &objc2_app_kit::NSWindow) {
    let middle = |view: &objc2_app_kit::NSView| {
        let bounds = view.convertRect_toView(view.bounds(), None);
        bounds.origin.y + bounds.size.height / 2.
    };
    for (field, button) in [
        ("life-peer-first", "life-peer-save"),
        ("life-budget-limit", "life-add-budget"),
        ("life-income-amount", "life-add-income"),
        ("life-holding-value", "life-add-holding"),
    ] {
        let offset = middle(&control(window, field)) - middle(&control(window, button));
        assert!(offset.abs() <= 1., "{button} sits {offset} from {field}");
    }
}

fn budget() {
    use super::super::local_inbox::type_field;
    use objc2_app_kit::{NSAccessibility, NSScrollView};
    let window = test_window();
    let scroll = control(&window, "life-dashboard")
        .downcast::<NSScrollView>()
        .expect("Finance dashboard");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*scroll)
            .expect("scroll label")
            .to_string(),
        "Finance"
    );
    let page = scroll.documentView().expect("finance cards");
    assert!(page.bounds().size.height > page.visibleRect().size.height);
    check_fields(&window);
    check_rows(&window);
    type_field(&window, "life-first", "Keep this draft");
    type_field(&window, "life-budget-category", "Greens");
    enter(&window);
    let amount = control(&window, "life-budget-limit")
        .downcast::<NSTextField>()
        .expect("limit");
    assert!(amount.currentEditor().is_some());
    assert!(amount.visibleRect().size.height >= 34.);
    assert_eq!(
        amount
            .accessibilityLabel()
            .expect("field label")
            .to_string(),
        "Monthly budget limit"
    );
    type_field(&window, "life-budget-limit", "12.34");
    dashboard_capture("new-budget");
    enter(&window);
}

fn saved_budget() {
    let window = test_window();
    let count = control(&window, "life-budget-count")
        .downcast::<NSTextField>()
        .expect("budget summary");
    assert!(count.stringValue().to_string().starts_with("1 budget,"));
    let name = control(&window, "life-budget-category")
        .downcast::<NSTextField>()
        .expect("budget category");
    assert!(name.currentEditor().is_some() && name.stringValue().length() == 0);
    let rows = control(&window, "life-import-rows")
        .downcast::<NSTextView>()
        .expect("CSV");
    assert!(window.makeFirstResponder(Some(&rows)));
    super::super::local_inbox::write(&rows, "Tea, Food, -4.75");
    let save = control(&window, "life-import-save");
    assert!(window.makeFirstResponder(Some(&save)));
    assert!(save.visibleRect().size.height >= 31.);
    dashboard_capture("import-from-dashboard");
    send_key(&window, " ", 49, Mod::empty());
}

fn imported_card() {
    use objc2_app_kit::NSAccessibility;
    let window = test_window();
    let editor = control(&window, "life-import-rows")
        .downcast::<NSTextView>()
        .expect("CSV");
    assert_eq!(editor.string().length(), 0);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert!(editor.visibleRect().size.height >= 70.);
    let rows = control(&window, "life-records")
        .downcast::<NSTableView>()
        .expect("transactions");
    assert_eq!(rows.numberOfRows(), 2);
    let retained = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("transaction");
    assert_eq!(retained.stringValue().to_string(), "Keep this draft");
    dashboard_capture("saved-import");
    let privacy = control(&window, "life-bank-privacy")
        .downcast::<NSTextField>()
        .expect("Bank privacy disclosure");
    privacy.scrollRectToVisible(privacy.bounds());
    dashboard_capture("sources");
    let tree = crate::search_details::accessible_values(&window.contentView().expect("content"));
    for (key, expected) in [
        ("life-source-title", "Finance sources"),
        ("life-manual-status", "Local"),
        ("life-import-status", "Available"),
        ("life-bank-status", "Disconnected"),
        (
            "life-bank-privacy",
            "No provider is connected and no data leaves this device.",
        ),
    ] {
        let field = control(&window, key)
            .downcast::<NSTextField>()
            .expect("Source field");
        assert_eq!(field.stringValue().to_string(), expected);
        assert!(
            field.visibleRect().size.height >= field.bounds().size.height - 1.,
            "{key} scrolled out of view"
        );
        assert!(
            tree.iter().any(|value| value == expected),
            "{key} missing from the window accessibility tree: {tree:?}"
        );
        assert!(!field.isAccessibilityHidden());
        let size = field.sizeThatFits(field.bounds().size);
        assert!(
            size.height <= field.bounds().size.height + 1.,
            "{key} clipped vertically, needs {size:?} in {:?}",
            field.bounds()
        );
    }
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    dismiss_notice("life-import-rows", true);
    super::super::local_inbox::type_field(&window, "life-budget-category", "Food");
    super::super::local_inbox::type_field(&window, "life-budget-limit", "10.00");
    enter(&window);
}

fn observations() {
    use objc2_app_kit::{NSAccessibility, NSButton};
    let window = test_window();
    let table = control(&window, "life-observations")
        .downcast::<NSTableView>()
        .expect("observations");
    show_on_dashboard(&table);
    assert_eq!(table.numberOfRows(), 1);
    let cell = table
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("observation");
    let text = cell
        .accessibilityLabel()
        .expect("evidence and disclaimer")
        .to_string();
    println!("Finance card {text}");
    for phrase in [
        "Food (USD) budget is at 100%",
        "Review the recent entries",
        "Evidence: 1000 of 1000",
        "not financial advice",
    ] {
        assert!(text.contains(phrase), "{text}");
    }
    let button = cell
        .subviews()
        .to_vec()
        .into_iter()
        .find(|v| {
            v.accessibilityIdentifier()
                .is_some_and(|k| k.to_string() == "life-observation-dismiss")
        })
        .expect("inline dismissal")
        .downcast::<NSButton>()
        .expect("dismiss button");
    let name = button
        .accessibilityLabel()
        .expect("dismissal label")
        .to_string();
    assert!(name.contains("Dismiss observation") && name.contains("Food"));
    assert!(button.visibleRect().size.height >= 24.);
    dashboard_capture("observation");
    assert!(button.accessibilityPerformPress());
    assert!(!button.accessibilityPerformPress());
}

fn after_observation() {
    let window = test_window();
    let field = control(&window, "life-first")
        .downcast::<NSTextField>()
        .expect("transaction");
    assert_eq!(field.stringValue().to_string(), "Keep this draft");
    assert!(find_control(&window, "life-observations").is_none());
    press(&window, "life-refresh");
}

fn reloaded_observation() {
    let window = test_window();
    assert!(find_control(&window, "life-observations").is_none());
    assert!(find_control(&window, "life-notice-dismiss").is_none());
    let empty = control(&window, "life-observation-empty");
    show_on_dashboard(&empty);
    dashboard_capture("observation-dismissed");
    println!("Inline observation dismissed and reloaded");
}
