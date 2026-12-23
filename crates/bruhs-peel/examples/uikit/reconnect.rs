use super::{
    connections::hold,
    control,
    preferences::{activate, button, spoken},
};
use bruhs_peel::companion::paired::{Computer, Failure, Launch, Paired};
use objc2::MainThreadOnly;
use objc2_ui_kit::{NSObjectUIAccessibility, UIAccessibilityTraitHeader, UILabel, UIView};
use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

static TRIES: AtomicUsize = AtomicUsize::new(0);
static RELEASE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn mode() -> Option<&'static str> {
    ["saved-offline", "saved-cancel", "saved-denied"]
        .into_iter()
        .find(|name| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*name)))
}

pub(super) fn app(mode: &'static str) -> Paired {
    Paired::new(|| panic!("reconnect cannot list or replace the host")).with_restore(move || {
        let host = Computer::new("Test laptop".into(), move || {
            let attempt = TRIES.fetch_add(1, Ordering::SeqCst) + 1;
            assert!(attempt <= 2);
            let start = Instant::now();
            while RELEASE.load(Ordering::SeqCst) < attempt {
                assert!(start.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(10));
            }
            if attempt == 1 {
                Err(Failure::Unavailable)
            } else if mode == "saved-denied" {
                Err(Failure::Access)
            } else {
                Ok(super::preferences::catalog(
                    crate::ios::read_only(),
                    "read-settings",
                ))
            }
        })
        .with_origin("https://test.invalid")
        .with_remote_route(mode == "saved-denied")
        .on_select(|| panic!("resume cannot rewrite the selection"));
        Ok(Launch::Resume(host))
    })
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {static STAGE:Cell<u8>=const{Cell::new(0)};}
    let capture = |name| hold("RECONNECT_READY", "--capture-reconnect", name);
    match STAGE.get() {
        0 => {
            control(root, "loading")?;
            if TRIES.load(Ordering::SeqCst) != 1 || capture("saved-connecting") {
                return None;
            }
            assert_eq!(spoken(root, "loading"), "Connecting…");
            assert_eq!(spoken(root, "computers"), "Test laptop, Saved computers");
            assert!(button(root, "disconnect").isEnabled());
            RELEASE.store(1, Ordering::SeqCst);
        }
        1 => {
            control(root, "error")?;
            if capture("saved-offline") {
                return None;
            }
            let label = control(root, "connection-hint")?
                .downcast::<UILabel>()
                .expect("connection hint");
            let size = label.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            let needed = label.sizeThatFits(proposal).height;
            println!("RECONNECT_HINT needed={needed} available={}", size.height);
            assert!(needed <= size.height + 1., "connection hint clipped");
            let title = control(root, "error")?;
            let mtm = root.mtm();
            // SAFETY: UIKit owns the process-lifetime header trait.
            let header = unsafe { UIAccessibilityTraitHeader };
            assert!(
                title.isAccessibilityElement(mtm) && title.accessibilityTraits(mtm) & header != 0
            );
            assert_eq!(spoken(root, "error"), "Computer offline");
            assert!(!control(root, "offline-art")?.isAccessibilityElement(mtm));
            assert!(
                spoken(root, "connection-hint").contains(if mode == "saved-denied" {
                    "awake, online"
                } else {
                    "Wi‑Fi"
                })
            );
            assert_eq!(spoken(root, "reconnect"), "Reconnect");
            let retry = button(root, "reconnect");
            assert!(retry.isEnabled() && retry.bounds().size.height >= 48.);
            activate(root, "reconnect");
        }
        2 => {
            if TRIES.load(Ordering::SeqCst) != 2 {
                return None;
            }
            assert_eq!(spoken(root, "reconnect"), "Reconnecting…");
            assert!(!button(root, "reconnect").isEnabled());
            if capture("saved-retrying") {
                return None;
            }
            if mode == "saved-cancel" {
                activate(root, "disconnect");
            }
            RELEASE.store(2, Ordering::SeqCst);
        }
        3 => {
            match mode {
                "saved-cancel" => {
                    control(root, "mode")?;
                }
                "saved-denied" => {
                    control(root, "error")?;
                    if control(root, "reconnect").is_some() {
                        return None;
                    }
                    assert!(spoken(root, "error").contains("Access changed"));
                }
                _ => {
                    control(root, "results")?;
                }
            }
            assert_eq!(TRIES.load(Ordering::SeqCst), 2);
            assert_eq!(control(root, "results").is_some(), mode == "saved-offline");
            assert!(control(root, "reconnect").is_none());
            println!("RECONNECT_RESULT {mode} attempts=2");
            return Some(mode);
        }
        _ => unreachable!(),
    }
    STAGE.set(STAGE.get() + 1);
    None
}
