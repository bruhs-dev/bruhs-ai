use super::mac::{
    control, draft, enter, find_control, press, save_window, schedule_driver, test_window,
};
use bruhs_models::{
    ids::ThreadId,
    secrets::{SecretDecision, SecretOperation, SecretRequest},
    vault::SavedSource,
};
use bruhs_peel::chat::{desktop, Event, Secret, SecretOutcome, Turn};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags, NSResponder, NSTextField, NSTextInputClient, NSTextView,
    NSView, NSWindow,
};
use objc2_foundation::{NSObjectProtocol, NSRange, NSString};
use std::{path::PathBuf, sync::Mutex, task::Poll};

static DELIVERY: Mutex<Delivery> = Mutex::new(Delivery::Waiting);
enum Delivery {
    Waiting,
    Pending(std::task::Waker),
    Released,
}

const CANARY: &str = "PRIVATE_APPKIT_SECRET_CANARY";
const TAB_STOPS: [&str; 7] = [
    "secret-value",
    "secret-reveal",
    "secret-once",
    "secret-save",
    "secret-saved",
    "secret-forget",
    "secret-decline",
];

static DECISIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Script(std::vec::IntoIter<Event>);

impl Turn for Script {
    fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<Event> {
        self.0.next().map_or(Poll::Pending, Poll::Ready)
    }
}

fn request() -> SecretRequest {
    SecretRequest {
        id: "probe".into(),
        thread_id: ThreadId::try_from("00000000-0000-4000-8000-000000000001").expect("thread"),
        operation: SecretOperation {
            name: "Deploy token".into(),
            reason: "Publish the fixture site to production.".into(),
            env_var: "DEPLOY_TOKEN".into(),
            command: vec!["deploy".into(), "--prod".into()],
        },
        cwd: "/tmp/fixture-site".into(),
        saved_available: true,
        storage_unavailable: false,
        connection: None,
        saved_source: Some(SavedSource::Project),
    }
}

fn secret(compact: bool) -> Event {
    let mut request = request();
    if compact {
        request.operation.reason = "Review the deployment. ".repeat(10_000) + "Final reason.";
        request
            .operation
            .command
            .push("x".repeat(12_000) + "FinalCommand");
    }
    Event::Secret(Secret::new(request, move |decision| {
        let note = match decision {
            SecretDecision::Provide { value, save } => {
                format!("provide {} {save}", value == CANARY)
            }
            SecretDecision::UseSaved => "saved".into(),
            SecretDecision::UseConnection { .. } => "connection".into(),
            SecretDecision::ForgetSaved => "forget".into(),
            SecretDecision::Decline => "decline".into(),
        };
        DECISIONS.lock().expect("decisions").push(note);
        std::future::poll_fn(move |cx| {
            let mut delivery = DELIVERY.lock().expect("delivery");
            if compact || matches!(*delivery, Delivery::Released) {
                return Poll::Ready(SecretOutcome::Resolved);
            }
            *delivery = Delivery::Pending(cx.waker().clone());
            Poll::Pending
        })
    }))
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule secret step");
}

fn wait(step: usize, ready: fn(&NSWindow) -> bool, then: fn(PathBuf), directory: PathBuf) {
    let window = test_window();
    if ready(&window) {
        return after(0, move |_| {
            let result = std::panic::catch_unwind(|| then(directory));
            if result.is_err() {
                std::process::exit(1);
            }
        });
    }
    assert!(step < 300, "credential card did not settle");
    after(step, move |step| wait(step, ready, then, directory));
}

fn shown(window: &NSWindow) -> bool {
    find_control(window, "secret-title").is_some()
}

fn closed(window: &NSWindow) -> bool {
    find_control(window, "secret-title").is_none()
}

fn masked(window: &NSWindow) -> bool {
    find_control(window, "secret-value")
        .is_some_and(|field| field.isKindOfClass(objc2::class!(NSSecureTextField)))
}

fn unmasked(window: &NSWindow) -> bool {
    find_control(window, "secret-value")
        .is_some_and(|field| !field.isKindOfClass(objc2::class!(NSSecureTextField)))
}

fn field(window: &NSWindow) -> Retained<NSTextField> {
    control(window, "secret-value")
        .downcast::<NSTextField>()
        .expect("credential field")
}

fn focused(window: &NSWindow) -> Option<String> {
    let responder: Retained<NSResponder> = window.firstResponder()?;
    let mut view = responder.downcast::<NSView>().ok();
    while let Some(current) = view {
        if let Some(id) = NSAccessibility::accessibilityIdentifier(&*current) {
            let id = id.to_string();
            if !id.is_empty() {
                return Some(id);
            }
        }
        // SAFETY: The view belongs to the test window on the main thread.
        view = unsafe { current.superview() };
    }
    None
}

fn contains_field(item: &AnyObject, field: &AnyObject, cell: &AnyObject, depth: u8) -> bool {
    if std::ptr::eq(item, field) || std::ptr::eq(item, cell) {
        return true;
    }
    depth > 0
        && item
            .downcast_ref::<NSView>()
            .and_then(|v| v.accessibilityChildren())
            .is_some_and(|children| {
                children
                    .iter()
                    .any(|child| contains_field(&child, field, cell, depth - 1))
            })
}

fn grouped(window: &NSWindow, field: &NSTextField) {
    let group = control(window, "secret-card");
    assert_eq!(
        NSAccessibility::accessibilityRole(&*group)
            .expect("group role")
            .to_string(),
        "AXGroup"
    );
    let members = NSAccessibility::accessibilityChildren(&*group).expect("group members");
    let group: &AnyObject = group.as_ref();
    let cell = field.cell().expect("field cell");
    let field: &AnyObject = field.as_ref();
    let cell: &AnyObject = cell.as_ref();
    assert!(
        members
            .iter()
            .any(|member| contains_field(&member, field, cell, 3)),
        "the credential field is a member of the card group"
    );
    for member in members.iter() {
        let parent: Option<Retained<AnyObject>> =
            // SAFETY: Every accessibility child answers accessibilityParent on the main thread.
            unsafe { objc2::msg_send![&*member, accessibilityParent] };
        assert!(
            parent.is_some_and(|parent| std::ptr::eq(&*parent, group)),
            "every card member reports the card group as its parent"
        );
    }
}

fn shown_value(field: &NSTextField) -> String {
    NSAccessibility::accessibilityValue(field)
        .and_then(|value| {
            let value: &AnyObject = &value;
            value.downcast_ref::<NSString>().map(ToString::to_string)
        })
        .unwrap_or_default()
}

fn long_card(directory: PathBuf) {
    let window = test_window();
    let field = field(&window);
    grouped(&window, &field);
    let outer = field
        .enclosingScrollView()
        .expect("scrollable credential card");
    let height = window.contentView().expect("content").bounds().size.height;
    assert!(outer.frame().size.height <= height * 0.6 + 1.);
    for (key, end) in [
        ("secret-reason", "Final reason."),
        ("secret-operation", "FinalCommand"),
    ] {
        let review = control(&window, key)
            .downcast::<NSTextView>()
            .expect("selectable review");
        let scroll = review.enclosingScrollView().expect("review scroll");
        scroll.scrollRectToVisible(scroll.bounds());
        let text = review.string().to_string();
        assert!(text.contains(end), "truncated {key}");
        let last = text.encode_utf16().count();
        review.scrollRangeToVisible(NSRange::new(last - 1, 1));
        assert!(
            scroll.documentVisibleRect().origin.y > 0.,
            "cannot reach end of {key}"
        );
    }
    let decline = control(&window, "secret-decline");
    decline.scrollRectToVisible(decline.bounds());
    assert!(decline.visibleRect().size.height >= decline.bounds().size.height - 1.);
    assert!(window.makeFirstResponder(Some(&decline)));
    assert_eq!(focused(&window).as_deref(), Some("secret-decline"));
    save_window(&window, &directory.join("compact-credential.png"));
    press(&window, "secret-decline");
    wait(
        0,
        closed,
        |_| {
            assert_eq!(*DECISIONS.lock().expect("decisions"), ["decline"]);
            println!("AppKit compact credential review passed");
            std::process::exit(0);
        },
        directory,
    );
}

fn card(directory: PathBuf) {
    let window = test_window();
    let secure = field(&window);
    assert!(
        secure.isKindOfClass(objc2::class!(NSSecureTextField)),
        "credential field is a native secure field"
    );
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*secure)
            .expect("credential label")
            .to_string(),
        "Credential"
    );
    let title = control(&window, "secret-title")
        .downcast::<NSTextField>()
        .expect("title label")
        .stringValue()
        .to_string();
    assert_eq!(title, "Credential needed: Deploy token");
    grouped(&window, &secure);
    let field_frame = secure.convertRect_toView(secure.bounds(), None);
    let editor = draft(&window);
    let editor = editor.convertRect_toView(editor.bounds(), None);
    assert!(
        field_frame.origin.y >= editor.origin.y + editor.size.height,
        "card sits above the composer"
    );
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("turn-secret.png"));

    let mut chain = Vec::new();
    let mut view: Option<Retained<NSView>> =
        Some(Retained::into_super(Retained::into_super(secure.clone())));
    for _ in 0..400 {
        let Some(current) = view else { break };
        if let Some(id) = NSAccessibility::accessibilityIdentifier(&*current) {
            let id = id.to_string();
            if chain.first() == Some(&id) {
                break;
            }
            chain.push(id);
        }
        // SAFETY: Peel set this key view loop on the test window's live views, on the main thread.
        view = unsafe { current.nextKeyView() };
    }
    let order: Vec<usize> = TAB_STOPS
        .iter()
        .map(|key| {
            chain
                .iter()
                .position(|id| id == key)
                .unwrap_or_else(|| panic!("{key} is not in the key view loop: {chain:?}"))
        })
        .collect();
    assert!(
        order.windows(2).all(|pair| pair[0] < pair[1]),
        "card keys out of order: {chain:?}"
    );
    for key in &TAB_STOPS[1..] {
        let button = control(&window, key);
        assert!(
            window.makeFirstResponder(Some(&button)),
            "{key} accepts keyboard focus"
        );
        assert_eq!(focused(&window).as_deref(), Some(*key));
    }
    assert!(window.makeFirstResponder(Some(&secure)));
    super::mac::send_key(&window, "\t", 48, NSEventModifierFlags::empty());
    assert_ne!(
        focused(&window).as_deref(),
        Some("secret-value"),
        "Tab leaves the credential field"
    );

    assert!(window.makeFirstResponder(Some(&secure)));
    let editor = secure
        .currentEditor()
        .and_then(|editor| editor.downcast::<NSTextView>().ok())
        .expect("secure field editor");
    // SAFETY: The field editor is a live NSTextView on the main thread and
    // (0, 0) is a valid range in its empty storage.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(CANARY), NSRange::new(0, 0));
    }
    assert!(
        !shown_value(&secure).contains(CANARY),
        "value hidden from VoiceOver"
    );
    assert!(
        editor.undoManager().is_none_or(|undo| !undo.canUndo()),
        "secure typing keeps no undo"
    );
    assert!(
        !NSAccessibility::accessibilityValue(&*editor)
            .and_then(|value| {
                let value: &AnyObject = &value;
                value.downcast_ref::<NSString>().map(ToString::to_string)
            })
            .unwrap_or_default()
            .contains(CANARY),
        "field editor hides the value from VoiceOver"
    );
    press(&window, "secret-reveal");
    wait(0, unmasked, revealed, directory);
}

fn revealed(directory: PathBuf) {
    let window = test_window();
    let shown = field(&window);
    assert_eq!(
        shown.stringValue().to_string(),
        CANARY,
        "Show keeps the typed value"
    );
    grouped(&window, &shown);
    assert!(window.makeFirstResponder(None));
    save_window(&window, &directory.join("turn-secret-shown.png"));
    press(&window, "secret-reveal");
    wait(0, masked, hidden, directory);
}

fn hidden(directory: PathBuf) {
    let window = test_window();
    let secure = field(&window);
    assert_eq!(
        secure.stringValue().to_string(),
        CANARY,
        "Hide keeps the typed value"
    );
    grouped(&window, &secure);
    assert!(
        !shown_value(&secure).contains(CANARY),
        "the masked value stays hidden from VoiceOver"
    );
    assert!(window.makeFirstResponder(Some(&secure)));
    enter(&window);
    wait(
        0,
        |_| matches!(*DELIVERY.lock().expect("delivery"), Delivery::Pending(_)),
        submitting,
        directory,
    );
}

fn submitting(directory: PathBuf) {
    let window = test_window();
    let secure = field(&window);
    assert!(
        !secure.isEnabled(),
        "the native credential field still accepts input during delivery"
    );
    assert_eq!(secure.stringValue().length(), 0);
    let reveal = control(&window, "secret-reveal");
    assert!(!reveal.isAccessibilityEnabled());
    assert!(
        secure.currentEditor().is_none(),
        "disabled credential retained its field editor"
    );
    let Delivery::Pending(waker) =
        std::mem::replace(&mut *DELIVERY.lock().expect("delivery"), Delivery::Released)
    else {
        panic!("expected pending delivery");
    };
    waker.wake();
    wait(0, closed, answered, directory);
}

fn answered(_: PathBuf) {
    let window = test_window();
    assert_eq!(
        *DECISIONS.lock().expect("decisions"),
        ["provide true false"]
    );
    assert!(find_control(&window, "secret-value").is_none());
    println!("AppKit credential card passed");
    std::process::exit(0);
}

/// Open the private credential card, capture `turn-secret.png` in
/// `directory`, check its native secure field and Tab order, show and hide
/// the typed value (capturing `turn-secret-shown.png`), then answer with
/// Return.
pub fn run(directory: PathBuf, compact: bool) -> std::io::Result<()> {
    let mut once = Some(vec![
        Event::Text("I need the deploy token to publish.".into()),
        secret(compact),
    ]);
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        Box::new(Script(once.take().unwrap_or_default().into_iter()))
    });
    schedule_driver(true, move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let editor: Retained<NSTextView> = draft(&window);
            assert!(window.makeFirstResponder(Some(&editor)));
            // SAFETY: The editor is a live NSTextView on the main thread and
            // (0, 0) is a valid range in its empty storage.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("Publish the fixture site"),
                    NSRange::new(0, 0),
                );
            }
            enter(&window);
            wait(0, shown, if compact { long_card } else { card }, directory);
        });
        if result.is_err() {
            std::process::exit(1);
        }
    });
    let (width, height) = if compact { (760, 560) } else { (1280, 900) };
    peel::run("Peel checks", width, height, model)
}
