#[path = "relay.rs"]
mod relay;
use super::{
    control,
    preferences::{activate, button, spoken},
    press,
};
use bruhs_peel::companion::paired::{Computer, Launch, Paired};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::*;
use std::sync::atomic::{AtomicUsize, Ordering};
static SELECTED: AtomicUsize = AtomicUsize::new(0);
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(crate) fn enabled() -> bool {
    std::env::args().any(|v| v == "--connections")
        || relay::enabled()
        || super::tasks::mode().is_some()
        || super::answers::mode().is_some()
        || super::terminal::mode().is_some()
        || super::models::mode().is_some()
        || super::outbox::mode().is_some()
        || super::linked::mode().is_some()
        || super::reconnect::mode().is_some()
}

fn hosts() -> Vec<Computer> {
    let laptop = |origin: &str, index: usize| {
        Computer::new("Test laptop".into(), || {
            Ok(super::preferences::catalog(
                crate::ios::read_only(),
                "settings",
            ))
        })
        .on_select(move || {
            assert_eq!(
                SELECTED.swap(index, Ordering::SeqCst),
                if index == 2 { 0 } else { 2 }
            );
            Ok(())
        })
        .with_removal(origin.into(), true, |_| panic!("unexpected removal"))
    };
    vec![
        laptop("https://test.invalid", 1),
        laptop("https://work.invalid", 2),
        Computer::task_host("Lab".into(), || panic!("unexpected task access")).with_removal(
            "https://tasks.invalid".into(),
            false,
            |_| panic!("unexpected task removal"),
        ),
    ]
}

pub(crate) fn app() -> Paired {
    if relay::enabled() {
        return relay::app();
    }
    if let Some(mode) = super::answers::mode() {
        return super::answers::app(mode);
    }
    if let Some(mode) = super::terminal::mode() {
        return super::terminal::app(mode);
    }
    if let Some(mode) = super::models::mode() {
        return super::models::app(mode);
    }
    if let Some(mode) = super::outbox::mode() {
        return super::outbox::app(mode);
    }
    if let Some(mode) = super::linked::mode() {
        return super::linked::app(mode);
    }
    if let Some(mode) = super::reconnect::mode() {
        return super::reconnect::app(mode);
    }
    if let Some(mode) = super::tasks::mode() {
        return super::tasks::app(mode);
    }
    Paired::new(|| Ok(hosts()))
        .with_pairing(|_| panic!("unexpected pairing"))
        .with_restore(|| Ok(Launch::Choose(hosts())))
}

pub(super) fn select(table: &UITableView, index: isize) {
    table
        .delegate()
        .expect("table")
        .tableView_didSelectRowAtIndexPath(
            table,
            &NSIndexPath::indexPathForRow_inSection(index, 0),
        );
}

fn table(root: &UIView, key: &str) -> Option<Retained<UITableView>> {
    control(root, key)?.downcast::<UITableView>().ok()
}

fn capture(name: &str) -> bool {
    hold("CONNECTION_READY", "--capture-connections", name)
}

pub(super) fn hold(marker: &str, flag: &str, name: &str) -> bool {
    thread_local! {
        static START:Cell<Option<Instant>>=const{Cell::new(None)};
    }
    if !std::env::args().any(|a| a == flag) {
        return false;
    }
    if let Some(start) = START.get() {
        if start.elapsed() < Duration::from_millis(1850) {
            return true;
        }
        START.set(None);
        return false;
    }
    println!("{marker} {name}");
    START.set(Some(Instant::now()));
    true
}

pub(super) fn reveal(root: &UIView, key: &str) {
    let view = button(root, key);
    assert!(view.isEnabled());
    let scroll = view
        .superview()
        .expect("scroll content")
        .downcast::<UIScrollView>()
        .expect("settings scroll");
    scroll.scrollRectToVisible_animated(view.frame(), false);
    let viewport = scroll.bounds();
    assert!(
        view.frame().origin.y + view.frame().size.height
            <= viewport.origin.y + viewport.size.height + 1.
    );
}

pub(crate) fn check(root: &UIView) -> Option<&'static str> {
    if relay::enabled() {
        return relay::check(root);
    }
    if let Some(mode) = super::answers::mode() {
        return super::answers::check(root, mode);
    }
    if let Some(mode) = super::terminal::mode() {
        return super::terminal::check(root, mode);
    }
    if let Some(mode) = super::models::mode() {
        return super::models::check(root, mode);
    }
    if let Some(mode) = super::outbox::mode() {
        return super::outbox::check(root, mode);
    }
    if let Some(mode) = super::linked::mode() {
        return super::linked::check(root, mode);
    }
    if let Some(mode) = super::reconnect::mode() {
        return super::reconnect::check(root, mode);
    }
    if let Some(mode) = super::tasks::mode() {
        return super::tasks::check(root, mode);
    }
    thread_local! {static STAGE:Cell<u8>=const{Cell::new(0)};}
    match STAGE.get() {
        0 => {
            let list = table(root, "hosts")?;
            assert_eq!(list.numberOfRowsInSection(0), 3);
            assert!(list.indexPathForSelectedRow().is_none());
            if capture("connection-list") {
                return None;
            }
            let label = |index| {
                super::row(&list, index)
                    .accessibilityLabel(root.mtm())
                    .expect("missing computer name and origin")
                    .to_string()
            };
            assert_eq!(label(0), "Test laptop, https://test.invalid");
            assert_eq!(label(1), "Test laptop, https://work.invalid");
            let task = NSIndexPath::indexPathForRow_inSection(2, 0);
            list.scrollToRowAtIndexPath_atScrollPosition_animated(
                &task,
                UITableViewScrollPosition::Bottom,
                false,
            );
            assert_eq!(label(2), "Task host  Lab, https://tasks.invalid");
            let cell = super::row(&list, 2);
            super::visible_label(&cell, "Lab");
            super::visible_label(&cell, "Task host  https://tasks.invalid");
            assert_eq!(
                cell.contentView()
                    .subviews()
                    .to_vec()
                    .iter()
                    .filter(|v| v.downcast_ref::<UIImageView>().is_some())
                    .count(),
                2
            );
            assert_eq!(SELECTED.load(Ordering::SeqCst), 0);
            press(root, "manage-connections");
            select(table(root, "managed-hosts")?.as_ref(), 0);
        }
        1 => {
            control(root, "revoke-pairing")?;
            press(root, "revoke-pairing");
        }
        2 => {
            control(root, "confirm-remove")?;
            press(root, "cancel-remove");
            press(root, "forget-connection");
        }
        3 => {
            control(root, "confirm-remove")?;
            press(root, "cancel-remove");
            press(root, "manage-back");
            select(table(root, "managed-hosts")?.as_ref(), 2);
            assert!(control(root, "revoke-pairing").is_none());
            assert!(control(root, "forget-connection").is_some());
            press(root, "manage-back");
            press(root, "manage-back");
        }
        4 => {
            let list = table(root, "hosts")?;
            assert_eq!(SELECTED.load(Ordering::SeqCst), 0);
            select(&list, 1);
        }
        5 => {
            control(root, "settings")?;
            assert_eq!(SELECTED.load(Ordering::SeqCst), 2);
            press(root, "settings");
            press(root, "sharing");
            let origin = control(root, "host-origin").expect("selected pairing origin");
            assert_eq!(
                origin
                    .accessibilityLabel(root.mtm())
                    .expect("origin")
                    .to_string(),
                "https://work.invalid"
            );
            activate(root, "settings-host");
        }
        6 => {
            select(table(root, "hosts")?.as_ref(), 0);
        }
        7 => {
            control(root, "settings")?;
            assert_eq!(SELECTED.load(Ordering::SeqCst), 1);
            press(root, "settings");
            activate(root, "sharing");
            assert_eq!(spoken(root, "host-origin"), "https://test.invalid");
        }
        8 => {
            reveal(root, "forget-connection");
            if capture("manage-links") {
                return None;
            }
            assert_eq!(spoken(root, "revoke-pairing"), "Revoke this pairing");
            assert_eq!(spoken(root, "forget-connection"), "Forget on this phone");
            activate(root, "revoke-pairing");
        }
        9 | 10 => {
            let revoke = STAGE.get() == 9;
            reveal(root, "cancel-remove");
            if capture(if revoke {
                "revoke-review"
            } else {
                "forget-review"
            }) {
                return None;
            }
            let hint = spoken(root, "remove-hint");
            let label = control(root, "remove-hint")?
                .downcast::<UILabel>()
                .expect("removal explanation");
            let size = label.bounds().size;
            let mut proposal = size;
            proposal.height = f64::MAX;
            assert!(
                label.sizeThatFits(proposal).height <= size.height + 1.,
                "clipped removal hint"
            );
            assert!(hint.contains("drafts and queued work"));
            assert!(hint.contains(if revoke {
                "pair again"
            } else {
                "won’t change"
            }));
            let title = button(root, "confirm-remove")
                .currentTitle()
                .expect("confirmation");
            assert_eq!(
                title.to_string(),
                if revoke {
                    "Revoke access"
                } else {
                    "Forget connection"
                }
            );
            assert!(control(root, "disconnect").is_none());
            activate(root, "cancel-remove");
            assert!(control(root, "confirm-remove").is_none());
            if revoke {
                activate(root, "forget-connection");
            } else {
                activate(root, "settings-host");
            }
        }
        _ => {
            table(root, "hosts")?;
            press(root, "disconnect");
            assert!(control(root, "scan").is_some());
            assert_eq!(SELECTED.load(Ordering::SeqCst), 1);
            println!("CONNECTION_CHECK selected=2,1 removals=0");
            return Some("connections");
        }
    }
    STAGE.set(STAGE.get() + 1);
    None
}
