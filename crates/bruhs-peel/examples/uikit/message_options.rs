use super::*;

static PINS: AtomicUsize = AtomicUsize::new(0);

const QUESTION: &str = "Outline?";
const AGE: &str = "1w ago, message options";
const LONG: &str = "1234w ago, message options";
const NOW: &str = "Now, message options";
const COPIED: &str = "Copied, message options";

thread_local! {
    static STEP: Cell<u8> = const {Cell::new(0)};
    static OLD_FILL: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
    static WRONG_CORNER: Cell<bool> = const {Cell::new(false)};
    static TIGHT: Cell<bool> = const {Cell::new(false)};
    static TOO_SMALL: Cell<bool> = const {Cell::new(false)};
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|a| a == "--message-options")
}

pub(super) fn catalog() -> Catalog {
    let mut thread = crate::catalog::threads().remove(0);
    thread.state = MobileThreadState::Idle;
    let mut page = crate::catalog::history(thread.clone());
    let now = bruhs_models::EpochMs::now().as_millis();
    for (message, (text, role, days)) in page.messages.iter_mut().zip([
        (QUESTION, "user", 10_i64),
        ("Two steps 🍊.", "assistant", 8640),
        ("OK.", "user", 0),
    ]) {
        message.role = role.into();
        message.text = text.into();
        message.full_bytes = text.len();
        message.duration_ms = None;
        message.at_ms = Some(now - days * 86_400_000);
    }
    let mut catalog = Catalog::new(vec![thread], Default::default(), move |id, before| {
        assert_eq!(id, "phone-0");
        assert_eq!(before, None);
        let mut next = page.clone();
        let message = &mut next.messages[0];
        match READS.fetch_add(1, Ordering::SeqCst) {
            0 => {}
            1 => {
                message.role = "assistant".into();
                message.text = "```rust\nlet n = 1;\n```".into();
                message.reference = "code".into();
            }
            2 => {
                message.text = "Outline?\nLine two".into();
                message.reference = "two-lines".into();
            }
            _ => panic!("unexpected history read"),
        }
        message.full_bytes = message.text.len();
        Ok(next)
    })
    .with_connection(read_only());
    catalog.set_pin_writer(Arc::new(|id, value| {
        assert_eq!(id, "phone-0");
        assert_eq!(PINS.fetch_add(1, Ordering::SeqCst), usize::from(!value));
        Ok(())
    }));
    catalog
}

fn locate(history: &UITextView, name: &str) -> Option<Retained<UIButton>> {
    history
        .subviews()
        .to_vec()
        .into_iter()
        .find(|view| {
            view.accessibilityLabel(history.mtm())
                .is_some_and(|s| s.to_string() == name)
        })?
        .downcast::<UIButton>()
        .ok()
}

fn checked(history: &UITextView, name: &str) -> Retained<UIButton> {
    let button = locate(history, name).expect("message options control");
    check_transcript_button(&button);
    assert!(button.isEnabled() && !button.isHidden());
    history.scrollRectToVisible_animated(button.frame(), false);
    history.layoutIfNeeded();
    button.layoutIfNeeded();
    let frame = button.frame();
    let w = frame.size.width;
    let h = frame.size.height;
    assert!(w >= 44. && h >= 44.);
    assert!(frame.origin.x >= 0. && frame.origin.x + w <= history.bounds().size.width + 1.);
    let top = frame.origin.y - history.contentOffset().y;
    assert!(top >= -1. && top + h <= history.bounds().size.height + 1.);
    for dx in [-18., 0., 18.] {
        let mut point = button.center();
        point.x += dx;
        assert_eq!(
            history.hitTest_withEvent(point, None).as_deref(),
            Some(button.as_ref() as &UIView)
        );
    }
    if let Some(title) = name.strip_suffix(", message options") {
        let label = button.titleLabel().expect("time");
        let font = label.font().expect("time font");
        let icon = button.currentImage().expect("options mark");
        // SAFETY: The retained font and image are queried on the UIKit thread.
        let (pt, glyph) = unsafe { (font.pointSize(), icon.size().width) };
        let need = label.intrinsicContentSize();
        let have = label.bounds().size;
        let scale = peel::ios_text_scale();
        println!("OPTIONS name={title} scale={scale} pt={pt} glyph={glyph} width={w} height={h} needed={}x{} available={}x{}",need.width,need.height,have.width,have.height);
        assert_eq!(
            button
                .currentTitle()
                .expect("time label")
                .to_string()
                .trim(),
            title
        );
        assert!(need.width <= have.width + 1. && need.height <= have.height + 1.);
        assert!(need.width + glyph <= w + 1.);
        if (pt - 12. * scale.clamp(1., 2.2)).abs() > 1. {
            TOO_SMALL.set(true);
        }
    }
    button
}

fn radius(fill: &UIView, corner: UIRectCorner) -> f64 {
    if let Some(mask) = fill.maskView() {
        assert!(!mask.isAccessibilityElement(mask.mtm()));
        assert!(!mask.isUserInteractionEnabled());
        assert_eq!(mask.frame(), fill.bounds());
        if mask.layer().maskedCorners().0 & corner.0 != 0 {
            assert_eq!(fill.layer().maskedCorners().0 & corner.0, 0);
            return mask.layer().cornerRadius();
        }
    }
    assert_ne!(fill.layer().maskedCorners().0 & corner.0, 0);
    fill.layer().cornerRadius()
}

fn corners(fill: &UIView, expected: f64, bubble: bool) -> f64 {
    let [tl, tr, bl, br] = [
        UIRectCorner::TopLeft,
        UIRectCorner::TopRight,
        UIRectCorner::BottomLeft,
        UIRectCorner::BottomRight,
    ]
    .map(|corner| radius(fill, corner));
    println!("CORNERS bubble={bubble} tl={tl} tr={tr} bl={bl} br={br}");
    assert!([tl, tr, bl].iter().all(|r| (r - expected).abs() <= 1.));
    if bubble {
        if (br - 6.).abs() > 0.5 {
            WRONG_CORNER.set(true);
        }
    } else {
        assert_eq!(br, expected, "code background inherited a message corner");
        assert!(fill.maskView().is_none());
    }
    tl
}

fn bubbles(history: &UITextView) {
    history.layoutIfNeeded();
    let mut fills = history.subviews().to_vec();
    fills.retain(|v| {
        !v.isUserInteractionEnabled()
            && !v.isHidden()
            && v.frame().size.width >= 44.
            && v.layer().cornerRadius() >= 10.
            && v.backgroundColor().is_some()
    });
    fills.sort_by(|a, b| a.frame().origin.y.total_cmp(&b.frame().origin.y));
    assert_eq!(fills.len(), 2, "one background per user message");
    OLD_FILL.with_borrow_mut(|first| {
        first.get_or_insert_with(|| fills[0].clone());
    });
    let scale = peel::ios_text_scale().clamp(1., 2.2);
    let text = history.text().to_string();
    for (fill, word) in fills.iter().zip([QUESTION, "OK."]) {
        let frame = fill.frame();
        let (w, h) = (frame.size.width, frame.size.height);
        let radius = corners(fill, 14. * scale, true);
        let at = text.find(word).expect("user message");
        let start = isize::try_from(text[..at].encode_utf16().count()).expect("short message");
        let pos = history
            .positionFromPosition_offset(&history.beginningOfDocument(), start)
            .expect("text origin");
        let caret = history.caretRectForPosition(&pos);
        let x = caret.origin.x - frame.origin.x;
        let y = caret.origin.y - frame.origin.y;
        let right = frame.origin.x + w;
        assert!(frame.origin.x >= 0. && right <= history.bounds().size.width);
        assert!(frame.origin.y >= -1. && frame.origin.y + h <= history.contentSize().height + 1.);
        println!("BUBBLE word={word} scale={scale} left={x} top={y} width={w} height={h} radius={radius}");
        if (x - 12. * scale).abs() > 1.
            || (y - 8. * scale).abs() > 1.
            || (radius - 14. * scale).abs() > 1.
            || (h - 40. * scale).abs() > 4.
        {
            TIGHT.set(true);
        }
    }
}

fn pin(root: &UIView, expected: &str) {
    let button = control(root, "pin").expect("local pin button");
    check_transcript_button(&button);
    assert_eq!(
        button
            .accessibilityLabel(root.mtm())
            .expect("pin name")
            .to_string(),
        expected
    );
    assert!(button.bounds().size.width >= 44. && button.bounds().size.height >= 44.);
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let stage = STEP.get();
    if stage == 0 {
        recovery::select_running(root)?;
        STEP.set(1);
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("transcript");
    assert!(control(root, "message").is_none());
    assert!(locate(&history, "Quote message").is_none());
    match stage {
        1 => {
            pin(root, "Pin");
            history.setContentOffset(Default::default());
            bubbles(&history);
            checked(&history, LONG);
            checked(&history, AGE);
        }
        2 => {
            if review::hold_at("options") {
                return None;
            }
            if std::env::args().any(|a| a == "--options-resize") {
                STEP.set(6);
                return None;
            }
            checked(&history, AGE).sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            message_action(&history, QUESTION, true);
            checked(&history, "Copy message");
        }
        3 => {
            if review::hold_at("expanded") {
                return None;
            }
            let copy = checked(&history, "Copy message");
            let board = UIPasteboard::pasteboardWithUniqueName();
            peel::set_test_pasteboard(Some(board.clone()));
            copy.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            peel::set_test_pasteboard(None);
            // SAFETY: Only this simulator fixture owns and removes the named private pasteboard.
            let text = unsafe {
                let text = board.string().expect("private copy").to_string();
                UIPasteboard::removePasteboardWithName(&board.name());
                text
            };
            assert_eq!(text, QUESTION);
            println!("OPTIONS_COPY private=true matched=true");
            message_action(&history, QUESTION, false);
            checked(&history, COPIED);
        }
        4 => {
            if review::hold_at("copied") {
                return None;
            }
        }
        5 => {
            if locate(&history, COPIED).is_some() {
                return None;
            }
            checked(&history, AGE);
            checked(&history, NOW).sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            message_action(&history, "OK.", true)
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            checked(&history, NOW);
            STEP.set(8);
            return None;
        }
        6 | 7 => {
            let larger = stage == 6;
            if (peel::ios_text_scale() > 2.) != larger {
                return None;
            }
            if review::hold_at(if larger { "larger" } else { "smaller" }) {
                return None;
            }
            bubbles(&history);
            checked(&history, LONG);
            checked(&history, AGE);
        }
        8 => {
            press(root, "refresh");
        }
        9 => {
            if !history.text().to_string().contains("let n = 1;") {
                return None;
            }
            history.layoutIfNeeded();
            OLD_FILL.with_borrow(|first| {
                let fill = first.as_ref().expect("original user fill");
                assert_eq!(
                    fill.superview().as_deref(),
                    Some(history.as_ref() as &UIView)
                );
                corners(fill, 12., false);
            });
            press(root, "refresh");
        }
        _ => {
            if !history.text().to_string().contains("Line two") {
                return None;
            }
            history.layoutIfNeeded();
            let fill = OLD_FILL.take().expect("reused code fill");
            assert_eq!(
                fill.superview().as_deref(),
                Some(history.as_ref() as &UIView)
            );
            let scale = peel::ios_text_scale().clamp(1., 2.2);
            corners(&fill, 14. * scale, true);
            let h = fill.frame().size.height;
            println!("CORNERS_REUSED two_line_height={h} scale={scale}");
            assert!(h > 55. * scale);
            message_action(&history, "Line two", false);
            assert_eq!(READS.load(Ordering::SeqCst), 3);
            press(root, "pin");
            pin(root, "Unpin");
            press(root, "pin");
            pin(root, "Pin");
            assert_eq!(PINS.load(Ordering::SeqCst), 2);
            println!("OPTIONS_RESULT hit=true read_only=true local_pin=true");
            assert!(
                !TOO_SMALL.get(),
                "message options text did not track Dynamic Type"
            );
            assert!(!TIGHT.get(), "message bubble spacing ignored Dynamic Type");
            assert!(
                !WRONG_CORNER.get(),
                "user message lower-right corner must remain six points"
            );
            return Some("message-options");
        }
    }
    STEP.set(stage + 1);
    None
}
