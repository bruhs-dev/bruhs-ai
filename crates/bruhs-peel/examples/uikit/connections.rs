use super::{control, press};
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
            assert_eq!(SELECTED.swap(index, Ordering::SeqCst), 0);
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
    Paired::new(|| Ok(hosts()))
        .with_pairing(|_| panic!("unexpected pairing"))
        .with_restore(|| Ok(Launch::Choose(hosts())))
}

fn select(table: &UITableView, index: isize) {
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
    thread_local! {
        static START:Cell<Option<Instant>>=const{Cell::new(None)};
    }
    if !std::env::args().any(|a| a == "--capture-connections") {
        return false;
    }
    if let Some(start) = START.get() {
        if start.elapsed() < Duration::from_millis(1850) {
            return true;
        }
        START.set(None);
        return false;
    }
    println!("CONNECTION_READY {name}");
    START.set(Some(Instant::now()));
    true
}

pub(crate) fn check(root: &UIView) -> Option<&'static str> {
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
            if capture("manage-links") {
                return None;
            }
            press(root, "revoke-pairing");
        }
        2 => {
            control(root, "confirm-remove")?;
            if capture("revoke-review") {
                return None;
            }
            press(root, "cancel-remove");
            press(root, "forget-connection");
        }
        3 => {
            control(root, "confirm-remove")?;
            if capture("forget-review") {
                return None;
            }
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
            press(root, "settings-host");
        }
        _ => {
            table(root, "hosts")?;
            press(root, "disconnect");
            assert!(control(root, "scan").is_some());
            assert_eq!(SELECTED.load(Ordering::SeqCst), 2);
            println!("CONNECTION_CHECK selected=2 removals=0");
            return Some("connections");
        }
    }
    STAGE.set(STAGE.get() + 1);
    None
}
