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
    [
        "saved-offline",
        "saved-cancel",
        "saved-denied",
        "cached-offline",
        "cached-denied",
        "cached-long",
        "cached-switch",
    ]
    .into_iter()
    .find(|name| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*name)))
}

pub(super) fn app(mode: &'static str) -> Paired {
    if mode.starts_with("cached-") {
        if mode == "cached-switch" {
            return Paired::new(|| Ok(access_hosts()))
                .with_restore(|| Ok(Launch::Choose(access_hosts())));
        }
        return cached(mode);
    }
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
    if mode.starts_with("cached-") {
        if mode == "cached-switch" {
            return check_switch(root);
        }
        return check_cached(root, mode);
    }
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

fn cached(mode: &'static str) -> Paired {
    use bruhs_peel::companion::pages::{Data, Request};
    use bruhs_peel::companion::paired::Catalog;
    use std::sync::Arc;
    let name = cached_name(mode);
    Paired::new(|| panic!("reconnect cannot enumerate hosts")).with_restore(move || {
        let host = Computer::new(name.into(), move || {
            let mut first = crate::catalog::threads().remove(3);
            first.needs_answer = false;
            first.updated_at_ms = bruhs_models::EpochMs::now()
                .as_millis()
                .saturating_sub(180_000);
            let mut next = first.clone();
            next.id = "next".into();
            next.title = "Check the map".into();
            next.updated_at_ms = first.updated_at_ms.saturating_sub(60_000);
            let mut connection = crate::ios::read_only();
            connection.host = name.into();
            connection.read = Arc::new(move |request| {
                assert!(matches!(request, Request::CheckConnection));
                let attempt = TRIES.fetch_add(1, Ordering::SeqCst) + 1;
                assert!(attempt <= 2);
                let start = Instant::now();
                while RELEASE.load(Ordering::SeqCst) < attempt {
                    assert!(start.elapsed() < Duration::from_secs(20));
                    std::thread::sleep(Duration::from_millis(10));
                }
                match (attempt, mode) {
                    (1, _) => Err(Failure::Unavailable),
                    (_, "cached-denied") => Err(Failure::Access),
                    _ => Ok(Data::Connected),
                }
            });
            let reads = AtomicUsize::new(0);
            Ok(Catalog::new(
                vec![first.clone(), next],
                Default::default(),
                move |id, before| {
                    assert_eq!(id, first.id);
                    assert!(before.is_none());
                    match reads.fetch_add(1, Ordering::SeqCst) {
                        0 => Ok(crate::catalog::history(first.clone())),
                        1 => Err(Failure::Unavailable),
                        _ => panic!("reconnect fetched a thread"),
                    }
                },
            )
            .with_connection(connection))
        })
        .with_origin("https://test.invalid")
        .on_select(|| panic!("reconnect changed the host"));
        Ok(Launch::Resume(host))
    })
}

fn check_cached(root: &UIView, mode: &'static str) -> Option<&'static str> {
    use crate::live::review::hold_at;
    use objc2_ui_kit::UITableView;
    thread_local! {static STEP:Cell<u8>=const {Cell::new(0)};}
    let stage = STEP.get();
    let verify = |title: &str, enabled: bool| {
        let retry = button(root, "reconnect");
        assert_eq!(spoken(root, "reconnect"), title);
        assert_eq!(retry.isEnabled(), enabled);
        let size = retry.bounds().size;
        check_access(root, cached_name(mode), "Offline");
        assert_eq!(spoken(root, "offline"), "Offline");
        let list = control(root, "results")
            .expect("cached directory")
            .downcast::<UITableView>()
            .expect("table");
        assert_eq!(list.numberOfRowsInSection(0), 2);
        let list_height = list.bounds().size.height;
        assert!(list_height >= 44.);
        assert!(control(root, "message").is_none());
        println!(
            "CACHED_STATUS enabled={enabled} width={} height={} list_height={list_height}",
            size.width, size.height
        );
        if enabled {
            let start = Instant::now();
            activate(root, "reconnect");
            println!("CACHED_TAP us={}", start.elapsed().as_micros());
        }
    };
    match stage {
        0 => {
            let list = control(root, "results")?
                .downcast::<UITableView>()
                .expect("directory");
            crate::ios::select_first(&list);
        }
        1 => {
            control(root, "history")?;
            assert_eq!(spoken(root, "status"), "Garden");
            if std::env::args().any(|arg| arg == "--capture-thread") && hold_at("thread-online") {
                return None;
            }
            activate(root, "refresh");
        }
        2 => {
            control(root, "history")?;
            if spoken(root, "reply-access") != "Reply unavailable. View connection details" {
                return None;
            }
            assert!(control(root, "unavailable").is_none());
            assert!(control(root, "message").is_none());
            assert_eq!(spoken(root, "status"), "Offline");
            if std::env::args().any(|arg| arg == "--capture-thread") && hold_at("thread-offline") {
                return None;
            }
            activate(root, "back");
        }
        3 => {
            if hold_at("offline") {
                return None;
            }
            verify("Reconnect", true);
        }
        4 => {
            if TRIES.load(Ordering::SeqCst) != 1 || hold_at("retrying") {
                return None;
            }
            verify("Reconnecting…", false);
            RELEASE.store(1, Ordering::SeqCst);
        }
        5 => {
            if !button(root, "reconnect").isEnabled() {
                return None;
            }
            verify("Reconnect", true);
        }
        6 => {
            if TRIES.load(Ordering::SeqCst) != 2 {
                return None;
            }
            verify("Reconnecting…", false);
            RELEASE.store(2, Ordering::SeqCst);
        }
        _ => {
            if mode == "cached-denied" {
                let reason = control(root, "error")?
                    .downcast::<UILabel>()
                    .expect("access error");
                if hold_at("denied") {
                    return None;
                }
                let frame = reason.bounds().size;
                let mut offered = frame;
                offered.height = f64::MAX;
                let need = reason.sizeThatFits(offered);
                let font = crate::live::review::verify_notice(
                    root,
                    "error",
                    "Access changed. Check the pairing on your computer.",
                );
                println!(
                    "CACHED_DENIED width={} height={} needed_width={} needed_height={} font={font}",
                    frame.width, frame.height, need.width, need.height
                );
                assert!(need.width <= frame.width + 1.);
                for (key, title) in [("computers", "Try again"), ("disconnect", "Back")] {
                    let action = button(root, key);
                    assert_eq!(spoken(root, key), title);
                    assert!(action.isEnabled());
                    assert!(action.bounds().size.height >= 44.);
                }
                assert!(control(root, "results").is_none());
            } else {
                if control(root, "reconnect").is_some() || hold_at("online") {
                    return None;
                }
                check_access(root, cached_name(mode), "Read only");
                assert!(control(root, "results").is_some());
                assert!(control(root, "offline").is_none());
            }
            assert_eq!(TRIES.load(Ordering::SeqCst), 2);
            return Some(mode);
        }
    }
    STEP.set(stage + 1);
    None
}

fn cached_name(mode: &str) -> &'static str {
    if mode == "cached-long" {
        LONG_HOST
    } else {
        "Test laptop"
    }
}

const LONG_HOST: &str = "Research and documentation laptop in the Austin project office";

fn access_hosts() -> Vec<Computer> {
    use bruhs_models::mobile::MobileScope;
    use bruhs_peel::companion::paired::Catalog;
    [LONG_HOST, "Office"]
        .into_iter()
        .map(|name| {
            Computer::new(name.into(), move || {
                let mut connection = crate::ios::read_only();
                connection.host = name.into();
                if name == "Office" {
                    connection.device.scopes.insert(MobileScope::Usage);
                }
                Ok(
                    Catalog::new(crate::catalog::threads(), Default::default(), |_, _| {
                        panic!("unexpected history")
                    })
                    .with_connection(connection),
                )
            })
        })
        .collect()
}

fn check_access(root: &UIView, host: &str, status: &str) {
    let selector = button(root, "disconnect");
    assert_eq!(spoken(root, "disconnect"), format!("{host}, {status}"));
    let visible = if status == "Read only" { status } else { host };
    let title = selector.currentTitle().expect("selector title").to_string();
    assert!(title.contains(visible), "{title}");
    if status == "Read only" {
        assert!(!title.contains(host));
        let caption = selector.titleLabel().expect("selector caption");
        assert_eq!(
            caption.text().expect("displayed access mode").to_string(),
            title,
            "the computer selector still shows a previous title"
        );
        let mut proposed = caption.bounds().size;
        proposed.width = f64::MAX;
        let needed = caption.sizeThatFits(proposed);
        let available = caption.bounds().size;
        println!(
            "ACCESS_MODE width={} needs={} height={} required={}",
            available.width, needed.width, available.height, needed.height
        );
        assert!(available.width + 1. >= needed.width && available.height + 1. >= needed.height);
    }
}

fn check_switch(root: &UIView) -> Option<&'static str> {
    thread_local! {static STEP:Cell<u8>=const {Cell::new(0)};}
    let stage = STEP.get();
    match stage {
        0 | 3 | 6 => {
            let hosts = control(root, "hosts")?
                .downcast::<objc2_ui_kit::UITableView>()
                .expect("host list");
            assert_eq!(hosts.numberOfRowsInSection(0), 2);
            super::connections::select(&hosts, if stage == 3 { 1 } else { 0 });
        }
        1 | 4 | 7 => {
            control(root, "results")?;
            if stage == 4 {
                check_access(root, "Office", "Connected");
            } else {
                check_access(root, LONG_HOST, "Read only");
            }
            if stage == 7 {
                return Some("cached-switch");
            }
            activate(root, "disconnect");
        }
        _ => {
            control(root, "mode")?;
            activate(root, "computers");
        }
    }
    STEP.set(stage + 1);
    None
}
