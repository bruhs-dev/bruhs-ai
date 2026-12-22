use super::*;

const QUESTION: &str = "Outline?";
const AGE: &str = "1w ago, message options";
const LONG: &str = "1234w ago, message options";
const NOW: &str = "Now, message options";
const COPIED: &str = "Copied, message options";

thread_local! {
    static STEP: Cell<u8> = const {Cell::new(0)};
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
    Catalog::new(vec![thread], Default::default(), move |id, before| {
        assert_eq!(id, "phone-0");
        assert_eq!(before, None);
        Ok(page.clone())
    })
    .with_connection(read_only())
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
            history.setContentOffset(Default::default());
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
            checked(&history, LONG);
            checked(&history, AGE);
        }
        _ => {
            println!("OPTIONS_RESULT hit=true read_only=true");
            assert!(
                !TOO_SMALL.get(),
                "message options text did not track Dynamic Type"
            );
            return Some("message-options");
        }
    }
    STEP.set(stage + 1);
    None
}
