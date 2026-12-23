use super::*;
use crate::live::review::{hold_at, verify_notice};
use crate::projects::keys::{command, route};
use bruhs_peel::companion::paired::{Issue, Offer, Route};
use objc2::MainThreadOnly;
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::*;

const ADDRESS: &str = "https://tasks.invalid";
const ORIGIN: &str = "https://computer.invalid";
const LINK: &str = "bruhs://pair?url=fixture";
static SUBMITS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn app(mode: &str) -> Paired {
    if mode == "pair-address" {
        return Paired::new(|| panic!("no saved hosts"))
            .with_pairing(|_| panic!("no device pairing"))
            .with_task_host(|value| {
                assert_eq!(value, ADDRESS);
                assert_eq!(SUBMITS.fetch_add(1, Ordering::SeqCst), 0);
                Ok(Box::new(|| Ok(None)))
            });
    }
    super::app("append-link").with_pairing_links(|value| {
        assert_eq!(value, LINK);
        Ok(Offer::new(
            ORIGIN.into(),
            true,
            Route::Direct,
            || match SUBMITS.fetch_add(1, Ordering::SeqCst) {
                0 => Err(Issue::LinkUnavailable),
                1 => Ok(Computer::new("New computer".into(), || {
                    panic!("unexpected host switch")
                })),
                _ => panic!("unexpected pair replay"),
            },
        ))
    })
}

fn verify_heading(root: &UIView, key: &str, expected: &str) {
    let heading = control(root, key)
        .expect("heading")
        .downcast::<UILabel>()
        .expect("label");
    let font = verify_notice(root, key, expected);
    assert!(heading.isAccessibilityElement(root.mtm()));
    // SAFETY: UIKit owns the process-lifetime header trait.
    let header = unsafe { UIAccessibilityTraitHeader };
    assert_ne!(heading.accessibilityTraits(root.mtm()) & header, 0);
    println!(
        "PAIR_HEADING {key} font={font} height={}",
        heading.bounds().size.height
    );
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {static STAGE: Cell<u8> = const { Cell::new(0) };}
    let step = STAGE.get();
    if mode == "pair-address" {
        match step {
            0 => {
                control(root, "advanced")?;
                activate(root, "advanced");
            }
            1 => {
                control(root, "task-host")?;
                activate(root, "task-host");
            }
            2 => {
                let field = control(root, "task-address")?
                    .downcast::<UITextField>()
                    .ok()?;
                assert_eq!(spoken(root, "task-address"), "Task host address");
                assert!(!button(root, "task-enter-token").isEnabled());
                assert!(field.becomeFirstResponder());
                // SAFETY: UIKit owns this process-lifetime keyboard input.
                let escape = command(&field, unsafe { UIKeyInputEscape });
                let text = NSString::from_str("かな");
                field.setMarkedText_selectedRange(Some(&text), NSRange::new(text.length(), 0));
                assert!(field.markedTextRange().is_some());
                route(&field, &escape, true);
                assert!(field.delegate()?.textFieldShouldReturn(&field));
                assert!(field.isFirstResponder() && field.markedTextRange().is_some());
                assert_eq!(SUBMITS.load(Ordering::SeqCst), 0);
                field.unmarkText();
                field.setText(Some(&NSString::from_str(ADDRESS)));
                field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
            }
            3 => {
                if hold_at("address") {
                    return None;
                }
                let field = control(root, "task-address")?
                    .downcast::<UITextField>()
                    .ok()?;
                assert!(field.isFirstResponder() && button(root, "task-enter-token").isEnabled());
                let frame = field.convertRect_toView(field.bounds(), Some(root));
                let token = button(root, "task-enter-token");
                let area = token.convertRect_toView(token.bounds(), Some(root));
                let guide = root.keyboardLayoutGuide().layoutFrame();
                assert!(frame.origin.y + frame.size.height <= area.origin.y);
                println!("PAIR_FIELD frame={frame:?} token={area:?} keyboard={guide:?}");
                if guide.origin.y > 0. && guide.size.height > 0. {
                    assert!(
                        area.origin.y + area.size.height <= guide.origin.y + 1.,
                        "token button hidden by keyboard"
                    );
                }
                assert!(!field.delegate()?.textFieldShouldReturn(&field));
            }
            _ => {
                if control(root, "reading").is_some() || hold_at("cancel") {
                    return None;
                }
                let field = control(root, "task-address")
                    .expect("lost address")
                    .downcast::<UITextField>()
                    .ok()?;
                assert_eq!(field.text()?.to_string(), ADDRESS);
                assert_eq!(SUBMITS.load(Ordering::SeqCst), 1);
                assert!(field.becomeFirstResponder());
                // SAFETY: UIKit owns this process-lifetime keyboard input.
                let escape = command(&field, unsafe { UIKeyInputEscape });
                route(&field, &escape, false);
                assert!(control(root, "task-host").is_some());
                assert_eq!(SUBMITS.load(Ordering::SeqCst), 1);
                println!("PAIR_KEYS return=1 escaped=true ime_guarded=true draft=restored");
                return Some(mode);
            }
        }
        STAGE.set(step + 1);
        return None;
    }
    match step {
        0 => {
            let list = control(root, "results")?.downcast::<UITableView>().ok()?;
            crate::control::select_first(&list);
        }
        1 | 3 | 6 | 9 => {
            control(root, "message")?;
            assert_eq!(editor(root, "message").text().to_string(), DRAFT);
            assert_eq!(READS.load(Ordering::SeqCst), 1);
            assert_eq!(WRITES.load(Ordering::SeqCst), 0);
            let pairs = usize::from(step >= 6) + usize::from(step == 9);
            assert_eq!(SUBMITS.load(Ordering::SeqCst), pairs);
            if step == 9 {
                if hold_at("restored") {
                    return None;
                }
                println!("PAIR_RESULT draft=restored host_changes=0 pairs={pairs} writes=0");
                return Some(mode);
            }
            assert!(peel::open_test_url(LINK));
        }
        2 | 4 | 7 => {
            control(root, "pair")?;
            assert!(control(root, "message").is_none());
            let review = editor(root, "pair-origin");
            let text = review.text().to_string();
            assert!(text.contains(ORIGIN) && text.contains("only this computer"));
            assert!(!text.contains("fixture") && !text.contains(DRAFT));
            assert_eq!(spoken(root, "back"), "Back");
            assert_eq!(spoken(root, "pair"), "Pair");
            assert!(!peel::open_test_url(LINK));
            if step == 2 {
                if hold_at("review") {
                    return None;
                }
                verify_heading(root, "setup-title", "Pair with this computer?");
                activate(root, "back");
            } else {
                activate(root, "pair");
                assert!(control(root, "pair").is_none());
            }
        }
        5 => {
            control(root, "problem")?;
            assert!(control(root, "pair").is_none());
            if hold_at("denied") {
                return None;
            }
            verify_heading(root, "problem", "Couldn’t pair");
            let message = editor(root, "reason").text().to_string();
            assert!(message.contains("may have expired") && message.contains("new link"));
            activate(root, "back");
        }
        8 => {
            control(root, "pair-saved")?;
            if hold_at("saved") {
                return None;
            }
            verify_heading(root, "pair-saved", "Computer paired");
            verify_notice(
                root,
                "pair-next",
                "Choose this computer from your saved computers when you want to connect.",
            );
            activate(root, "back");
        }
        _ => unreachable!(),
    }
    STAGE.set(step + 1);
    None
}
