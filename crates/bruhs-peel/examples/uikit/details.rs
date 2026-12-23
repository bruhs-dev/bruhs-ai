use super::*;
use crate::projects::preferences::{activate, button, check_permissions, spoken};

thread_local! {
    static OTHER: Cell<Option<Retained<UITextView>>> = const { Cell::new(None) };
    static KEYBOARD: Cell<f64> = const { Cell::new(0.) };
    static STEP: Cell<u8> = const { Cell::new(0) };
    static ANCHOR: Cell<Option<NSRange>> = const { Cell::new(None) };
    static COMPLETE: Cell<bool> = const { Cell::new(false) };
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(crate) fn offline() -> bool {
    std::env::args().any(|arg| arg == "--details-offline")
}

pub(crate) fn enabled() -> bool {
    offline() || std::env::args().any(|arg| arg == "--details")
}

fn transcript(root: &UIView) -> Option<Retained<UITextView>> {
    control(root, "history")?.downcast().ok()
}

fn measure(root: &UIView, key: &str) -> f64 {
    let label = control(root, key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .downcast::<UILabel>()
        .expect("label");
    let font = label.font().expect("font");
    // SAFETY: The main-thread label owns the UIFont being measured.
    let size = unsafe { font.pointSize() };
    let bounds = label.bounds().size;
    let needed = label.intrinsicContentSize();
    println!(
        "DETAILS_LABEL {key} pt={size} required={}x{} bounds={}x{}",
        needed.width, needed.height, bounds.width, bounds.height
    );
    assert!(needed.width <= bounds.width + 1. && needed.height <= bounds.height + 1.);
    size
}

fn select(history: &UITextView) {
    let text = history.text().to_string();
    let index = text.find(SELECTION).expect("Unicode selection");
    let range = NSRange::new(
        text[..index].encode_utf16().count(),
        SELECTION.encode_utf16().count(),
    );
    assert!(history.becomeFirstResponder());
    select_range(history, range);
    history.layoutIfNeeded();
    let start = history.selectedTextRange().expect("selected").start();
    let mut offset = history.contentOffset();
    offset.y = history.caretRectForPosition(&start).origin.y - 60.;
    history.setContentOffset(offset);
    ANCHOR.set(Some(range));
}

fn verify(history: &UITextView) {
    let range = ANCHOR.get().expect("selected transcript range");
    let actual = selected(history);
    println!(
        "DETAILS_POSITION selected={actual:?} expected={range:?} offset={} bottom={}",
        history.contentOffset().y,
        history.contentSize().height - history.bounds().size.height
    );
    assert_eq!(actual, range, "Details lost the reader’s selection");
    assert_eq!(
        history.text().substringWithRange(actual).to_string(),
        SELECTION
    );
    let start = history.selectedTextRange().expect("selected").start();
    let y = history.caretRectForPosition(&start).origin.y - history.contentOffset().y;
    println!("DETAILS_LINE y={y}");
    assert!((y - 60.).abs() < 2., "Details moved the reader to {y}");
}

fn permissions(root: &UIView) -> bool {
    if control(root, "grant-count").is_none() {
        return false;
    }
    check_permissions(root, true);
    assert_eq!(spoken(root, "access-title"), "Connection details");
    assert_eq!(spoken(root, "computer"), "Test laptop");
    assert_eq!(
        spoken(root, "host-status"),
        if offline() { "Offline" } else { "Connected" }
    );
    for id in [
        "settings-host",
        "revoke-pairing",
        "forget-connection",
        "disconnect",
    ] {
        assert!(control(root, id).is_none(), "unexpected {id}");
    }
    let size = measure(root, "access-title");
    if peel::ios_text_scale() >= 2. {
        assert!(size >= 22.);
    }
    println!(
        "DETAILS_ACCESS host={} grants={}",
        spoken(root, "host-status"),
        spoken(root, "grant-count")
    );
    true
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    assert!(control(root, "message").is_none());
    match STEP.get() {
        0 => {
            if control(root, "directory").is_some() {
                recovery::select_running(root)?;
                STEP.set(1);
            }
        }
        1 => {
            let history = transcript(root)?;
            WAITER.with_borrow(|w| w.as_ref().map(|_| ()))?;
            if offline() {
                activate(root, "refresh");
            } else {
                history.setContentOffset(Default::default());
            }
            STEP.set(2);
        }
        2 => {
            let history = transcript(root)?;
            if offline() && spoken(root, "status") != "Offline" {
                return None;
            }
            if review::hold_at("thread") {
                return None;
            }
            let state = if offline() {
                "Reply unavailable"
            } else {
                "Read only"
            };
            assert_eq!(
                spoken(root, "reply-access"),
                format!("{state}. View connection details")
            );
            measure(root, "title");
            measure(root, "status");
            KEYBOARD.set(root.keyboardLayoutGuide().layoutFrame().origin.y);
            select(&history);
            STEP.set(3);
        }
        3 => {
            let history = transcript(root)?;
            if review::hold_at("selected") {
                return None;
            }
            verify(&history);
            START.set(Some(Instant::now()));
            activate(root, "reply-access");
            STEP.set(4);
        }
        4 => {
            control(root, "read")?;
            assert!(control(root, "history").is_none());
            println!("DETAILS_OPEN us={}", START.get()?.elapsed().as_micros());
            COMPLETE.set(permissions(root));
            if !offline() {
                let mut page = PROBE.with_borrow_mut(|p| p.page.take()).expect("snapshot");
                append(&mut page, 0);
                FRAME.set(Some(page));
                WAITER
                    .with_borrow_mut(Option::take)
                    .expect("subscriber")
                    .wake();
            }
            STEP.set(5);
        }
        5 => {
            if !offline() && WAITER.with_borrow(Option::is_none) {
                return None;
            }
            if review::hold_at("grants") {
                return None;
            }
            let last = control(root, "terminal-input")?;
            if let Some(scroll) = last
                .superview()
                .and_then(|v| v.downcast::<UIScrollView>().ok())
            {
                let mut offset = scroll.contentOffset();
                offset.y = (scroll.contentSize().height - scroll.bounds().size.height).max(0.);
                scroll.setContentOffset(offset);
                println!("DETAILS_SCROLL y={}", offset.y);
            }
            STEP.set(6);
        }
        6 => {
            if review::hold_at("lower") {
                return None;
            }
            assert!(control(root, "history").is_none());
            assert!(button(root, "back").isEnabled());
            START.set(Some(Instant::now()));
            activate(root, "back");
            STEP.set(7);
        }
        7 => {
            let history = transcript(root)?;
            println!("DETAILS_RETURN us={}", START.get()?.elapsed().as_micros());
            assert_eq!(
                history.text().to_string().matches(FRAMES[0]).count(),
                usize::from(!offline())
            );
            STEP.set(8);
        }
        8 => {
            let history = transcript(root)?;
            if review::hold_at("returned") {
                return None;
            }
            verify(&history);
            assert!(COMPLETE.get(), "Details omitted pairing information");
            assert!(
                history.isFirstResponder(),
                "selection handles lost on return"
            );
            assert!(!history.isEditable());
            let keyboard = root.keyboardLayoutGuide().layoutFrame().origin.y;
            println!(
                "DETAILS_FOCUS active=true keyboard={keyboard} before={}",
                KEYBOARD.get()
            );
            assert!((keyboard - KEYBOARD.get()).abs() < 1.);
            activate(root, "reply-access");
            STEP.set(9);
        }
        9 => {
            control(root, "read")?;
            let other = UITextView::new(root.mtm());
            other.setEditable(false);
            other.setSelectable(true);
            let mut frame = root.bounds();
            frame.size.width = 12.;
            frame.size.height = 12.;
            other.setFrame(frame);
            root.addSubview(&other);
            assert!(other.becomeFirstResponder());
            OTHER.set(Some(other));
            activate(root, "back");
            STEP.set(10);
        }
        10 => {
            let history = transcript(root)?;
            let other = OTHER.take().expect("other focused control");
            assert!(
                other.isFirstResponder(),
                "return stole focus from another control"
            );
            assert!(!history.isFirstResponder());
            verify(&history);
            other.resignFirstResponder();
            other.removeFromSuperview();
            select_range(&history, NSRange::new(ANCHOR.get()?.location, 0));
            assert!(!history.isFirstResponder());
            activate(root, "reply-access");
            STEP.set(11);
        }
        11 => {
            control(root, "read")?;
            activate(root, "back");
            STEP.set(12);
        }
        12 => {
            let history = transcript(root)?;
            assert!(!history.isFirstResponder(), "unfocused reading took focus");
            assert!(history
                .selectedTextRange()
                .is_none_or(|range| range.isEmpty()));
            assert!(
                (root.keyboardLayoutGuide().layoutFrame().origin.y - KEYBOARD.get()).abs() < 1.
            );
            println!("DETAILS_FOCUS other=true plain=false");
            let reads = READS.load(Ordering::SeqCst);
            println!("DETAILS_COMPLETE reads={reads}");
            if offline() {
                assert!(reads >= 2);
                return Some("paired-details-offline");
            }
            assert_eq!(reads, 1);
            assert!(!CLOSED.get());
            return Some("paired-details");
        }
        _ => unreachable!(),
    }
    None
}
