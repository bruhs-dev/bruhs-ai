use super::*;
use crate::live::review::{hold_at, verify_notice};
use crate::projects::keys::{command, route};
use bruhs_peel::companion::paired::relay::{Error, Profile, Save};
use objc2_foundation::{NSRange, NSString};
use std::sync::Arc;

const OLD: &str = "https://old.invalid:8443";
const NEW: &str = "https://new.invalid";
const FIELD: &str = "relay-address";
const ENTER: &str = "relay-enter-token";
thread_local! {
    static ADDRESS_Y: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}
static LOADS: AtomicUsize = AtomicUsize::new(0);
static ENTRIES: AtomicUsize = AtomicUsize::new(0);
static SAVES: AtomicUsize = AtomicUsize::new(0);
static REMOVALS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--private-relay")
}

pub(super) fn app() -> Paired {
    Paired::new(|| panic!("no computer catalog"))
        .with_pairing(|_| panic!("no device sheet"))
        .with_relay(Arc::new(|| {
            let n = LOADS.fetch_add(1, Ordering::SeqCst);
            let origin = match n {
                0 | 1 => Some(OLD.into()),
                2 => Some(NEW.into()),
                3 => None,
                _ => panic!("unexpected reload"),
            };
            Ok(Profile {
                origin,
                present: Arc::new(|address| {
                    assert_eq!(address, NEW);
                    let entry = ENTRIES.fetch_add(1, Ordering::SeqCst);
                    Ok(Box::new(move || {
                        let save: Save = Box::new(move || {
                            assert!(entry >= 2, "cancelled relay save");
                            let attempt = SAVES.fetch_add(1, Ordering::SeqCst);
                            assert_eq!(attempt + 2, entry);
                            match attempt {
                                0 => Err(Error::Changed),
                                1 => Ok(()),
                                _ => panic!("unexpected replay"),
                            }
                        });
                        Ok(Some(save))
                    }))
                }),
                clear: Arc::new(move || {
                    assert_eq!(n, 2);
                    assert_eq!(REMOVALS.fetch_add(1, Ordering::SeqCst), 0);
                    Ok(())
                }),
            })
        }))
}

fn edit(field: &UITextField, value: &str) {
    field.setText(Some(&NSString::from_str(value)));
    field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
}

fn measure(root: &UIView, key: &str) {
    let view = control(root, key).expect("relay control");
    let area = view.convertRect_toView(view.bounds(), Some(root));
    println!("RELAY_CONTROL {key} frame={area:?}");
    if let Some(label) = view.downcast_ref::<UILabel>() {
        assert!(label.isAccessibilityElement(root.mtm()));
        verify_notice(root, key, &spoken(root, key));
        let mut limit = label.bounds().size;
        limit.height = f64::MAX;
        assert!(
            label.sizeThatFits(limit).width <= limit.width + 1.,
            "truncated relay label {key}"
        );
        // SAFETY: The label retains its font on the main thread.
        let font = unsafe { label.font().expect("label font").pointSize() };
        println!(
            "RELAY_LABEL {key} font={font} expected={:?}",
            label.sizeThatFits(limit)
        );
    }
}

fn disclosure(root: &UIView, stage: &str, bottom: &str) -> bool {
    thread_local! {static SCROLLED:Cell<bool>=const{Cell::new(false)};}
    let text = crate::projects::editor(root, "relay-review");
    if !SCROLLED.get() {
        if hold_at(stage) {
            return true;
        }
        measure(root, "relay");
        assert!(text
            .text()
            .to_string()
            .ends_with("keep their own settings."));
        text.layoutIfNeeded();
        let mut offset = text.contentOffset();
        offset.y = (text.contentSize().height - text.bounds().size.height).max(0.);
        text.setContentOffset(offset);
        SCROLLED.set(true);
        return true;
    }
    text.layoutIfNeeded();
    let last = text.caretRectForPosition(&text.endOfDocument());
    let line = text.convertRect_toView(last, Some(root));
    let visible = text.convertRect_toView(text.bounds(), Some(root));
    let cancel = button(root, "relay-cancel");
    let controls = cancel.convertRect_toView(cancel.bounds(), Some(root));
    let edge = line.origin.y + line.size.height;
    assert!(line.size.height > 0. && line.origin.y + 1. >= visible.origin.y);
    assert!(
        edge <= visible.origin.y + visible.size.height + 1. && edge <= controls.origin.y,
        "last line covered in {stage}"
    );
    if text.contentSize().height > visible.size.height + 1. {
        assert!(text.isScrollEnabled() && text.contentOffset().y > 0.);
    }
    if hold_at(bottom) {
        return true;
    }
    println!(
        "RELAY_LAST {stage} offset={} last_bottom={edge} visible_bottom={} controls_top={}",
        text.contentOffset().y,
        visible.origin.y + visible.size.height,
        controls.origin.y
    );
    SCROLLED.set(false);
    false
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {static STEP:Cell<u8>=const{Cell::new(0)};}
    let step = STEP.get();
    let field = || control(root, FIELD)?.downcast::<UITextField>().ok();
    let note = || control(root, "relay-review")?.downcast::<UITextView>().ok();
    match step {
        0 => {
            control(root, "advanced")?;
            activate(root, "advanced");
        }
        1 | 13 | 18 => {
            control(root, "private-relay")?;
            activate(root, "private-relay");
        }
        2 => {
            let address = field()?;
            assert_eq!(address.text()?.to_string(), OLD);
            assert!(address.isFirstResponder() || address.becomeFirstResponder());
            assert_eq!(spoken(root, FIELD), "HTTPS relay address");
            assert_eq!(spoken(root, ENTER), "Enter relay token");
        }
        3 => {
            if hold_at("edit") {
                return None;
            }
            measure(root, "relay");
            measure(root, FIELD);
            measure(root, "relay-help");
            measure(root, ENTER);
            println!(
                "RELAY_KEYBOARD {:?}",
                root.keyboardLayoutGuide().layoutFrame()
            );
            let address = field()?;
            let keyboard = root.keyboardLayoutGuide().layoutFrame();
            ADDRESS_Y.set(Some(
                address
                    .convertRect_toView(address.bounds(), Some(root))
                    .origin
                    .y,
            ));
            let enter = button(root, ENTER);
            let frame = enter.convertRect_toView(enter.bounds(), Some(root));
            measure(root, "relay-remove");
            if root.bounds().size.width >= 760. && peel::ios_text_scale() <= 1. {
                let help = crate::projects::editor(root, "relay-help");
                help.layoutIfNeeded();
                let h = help.bounds().size.height;
                println!(
                    "RELAY_HELP viewport={h} content={}",
                    help.contentSize().height
                );
                assert!(h <= 220. && h >= help.contentSize().height - 1.);
            }
            if keyboard.size.height > 0. && keyboard.origin.y > 0. {
                assert!(
                    frame.origin.y + frame.size.height <= keyboard.origin.y + 1.,
                    "relay entry obscured by keyboard"
                );
            }
            // SAFETY: UIKit owns this process-lifetime keyboard input.
            let escape = command(&address, unsafe { UIKeyInputEscape });
            let text = NSString::from_str("かな");
            address.setMarkedText_selectedRange(Some(&text), NSRange::new(text.length(), 0));
            assert!(address.markedTextRange().is_some());
            route(&address, &escape, true);
            assert!(address.delegate()?.textFieldShouldReturn(&address));
            assert!(address.markedTextRange().is_some() && address.isFirstResponder());
            address.unmarkText();
            edit(&address, "https://bad.invalid/path");
            activate(root, ENTER);
        }
        4 => {
            control(root, "relay-error")?;
            if hold_at("invalid") {
                return None;
            }
            measure(root, "relay-error");
            measure(root, "relay-help");
            let help = crate::projects::editor(root, "relay-help");
            help.layoutIfNeeded();
            let h = help.bounds().size.height;
            println!(
                "RELAY_VALIDATION_HELP viewport={h} content={}",
                help.contentSize().height
            );
            if root.bounds().size.width >= 810.
                && root.keyboardLayoutGuide().layoutFrame().origin.y >= 850.
            {
                assert!(
                    h + 1. >= help.contentSize().height,
                    "The validation help clips the relay disclosure"
                );
            }
            measure(root, ENTER);
            assert_eq!(ENTRIES.load(Ordering::SeqCst), 0);
            let address = field()?;
            measure(root, FIELD);
            let keyboard = root.keyboardLayoutGuide().layoutFrame();
            if keyboard.origin.y >= 520. {
                let y = address
                    .convertRect_toView(address.bounds(), Some(root))
                    .origin
                    .y;
                let previous = ADDRESS_Y.get().expect("initial address");
                assert!(
                    (previous - y).abs() <= 1.,
                    "Relay validation shifted the address from {previous} to {y}"
                );
            }
            edit(&address, "https://NEW.invalid:443/");
            assert!(address.isFirstResponder());
            assert!(!address.delegate()?.textFieldShouldReturn(&address));
        }
        5 | 7 | 9 | 12 => {
            let message = note()?.text().to_string();
            assert!(
                message.starts_with(NEW)
                    && message.contains("timing")
                    && message.contains("Keychain")
            );
            assert_eq!(SAVES.load(Ordering::SeqCst), usize::from(step == 12));
            assert_eq!(spoken(root, "relay-save"), "Save relay");
            if step == 5 {
                if disclosure(root, "review", "review-bottom") {
                    return None;
                }
                activate(root, "relay-cancel");
            } else if step == 7 {
                let scene = root.window()?.windowScene()?;
                let delegate = scene.delegate()?;
                delegate.sceneWillResignActive(&scene);
                assert!(control(root, "relay-save").is_none());
                delegate.sceneDidBecomeActive(&scene);
            } else {
                activate(root, "relay-save");
                assert!(control(root, "relay-save").is_none());
            }
        }
        6 | 8 => {
            assert_eq!(field()?.text()?.to_string(), NEW);
            activate(root, ENTER);
        }
        10 => {
            control(root, "relay-retry")?;
            assert!(control(root, FIELD).is_none());
            assert!(control(root, "relay-save").is_none());
            if hold_at("changed") {
                return None;
            }
            measure(root, "relay-error");
            activate(root, "relay-retry");
        }
        11 => {
            assert_eq!(field()?.text()?.to_string(), OLD);
            edit(field()?.as_ref(), NEW);
            activate(root, ENTER);
        }
        14 | 16 => {
            let address = field()?;
            assert_eq!(SAVES.load(Ordering::SeqCst), 2);
            assert_eq!(REMOVALS.load(Ordering::SeqCst), 0);
            edit(&address, OLD);
            activate(root, "relay-remove");
        }
        15 | 17 => {
            let message = note()?.text().to_string();
            assert!(message.starts_with(NEW) && !message.contains(OLD));
            if step == 15 {
                if disclosure(root, "remove", "remove-bottom") {
                    return None;
                }
                activate(root, "relay-cancel");
            } else {
                activate(root, "relay-confirm-remove");
            }
        }
        19 => {
            assert!(field()?.text()?.to_string().is_empty());
            assert!(control(root, "relay-remove").is_none());
            assert!(!button(root, ENTER).isEnabled());
            assert_eq!(REMOVALS.load(Ordering::SeqCst), 1);
            assert_eq!(ENTRIES.load(Ordering::SeqCst), 4);
            assert_eq!(LOADS.load(Ordering::SeqCst), 4);
            let address = field()?;
            assert!(address.isFirstResponder() || address.becomeFirstResponder());
            // SAFETY: UIKit owns this process-lifetime keyboard input.
            let escape = command(&address, unsafe { UIKeyInputEscape });
            route(&address, &escape, false);
            assert!(control(root, "private-relay").is_some());
            println!(
                "RELAY_RESULT reads=4 entries=4 changed=1 saved=1 removed=1 ime=true escaped=true"
            );
            return Some("private-relay");
        }
        _ => unreachable!(),
    }
    STEP.set(step + 1);
    None
}
