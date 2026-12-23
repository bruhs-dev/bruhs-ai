use super::mac::{
    control, draft, enter, find_control, press, schedule_driver, send_key, shortcut, test_window,
};
use bruhs_models::{
    mobile::{MobileDevice, MobileScope},
    Uuid,
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    phone::{Command, Host, Lifetime, Status, Workspace},
};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags, NSTextField, NSTextInputClient, NSTextView,
    NSWindow,
};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::task::{Context, Poll};

#[derive(Default)]
pub(super) struct Fixture {
    running: bool,
    scratch: bool,
    remote: bool,
    lifetime: Lifetime,
    offer: Option<Command>,
}

impl Host for Fixture {
    fn control(&mut self, command: Command, _: &mut Workspace<'_>) -> Status {
        let phone = Uuid::from_u128(1);
        match command {
            Command::SetLifetime(value) => {
                assert!(self.running && self.offer.is_none());
                self.lifetime = value;
            }
            Command::Start | Command::StartRemote => {
                assert!(!self.running);
                assert_eq!(self.remote, matches!(command, Command::StartRemote));
                self.running = true;
            }
            Command::Switch { remote } => {
                assert_ne!(remote, self.remote);
                assert!(self.offer.is_none());
                self.remote = remote;
                self.running = false;
            }
            Command::Stop => {
                self.running = false;
                self.offer = None;
            }
            Command::Pair
            | Command::PairPrompts
            | Command::PairProjects
            | Command::PairApprovals
            | Command::PairReviews
            | Command::PairDiff
            | Command::PairTerminal { .. } => {
                assert!(self.running && self.offer.is_none());
                self.offer = Some(command);
            }
            Command::Scratch { device, enabled } => {
                assert_eq!(device, phone);
                assert!(self.running && self.scratch != enabled);
                self.scratch = enabled;
            }
            Command::Cancel => self.offer = None,
            Command::Refresh => {}
            _ => panic!("unexpected phone operation"),
        }
        Status {
            scratch: Some(self.scratch.then_some(phone).into_iter().collect()),
            devices: if self.running && !self.remote {
                vec![MobileDevice {
                    id: phone,
                    name: "Test phone".into(),
                    scopes: [
                        MobileScope::Read,
                        MobileScope::Prompt,
                        MobileScope::LinkedDrafts,
                    ]
                    .into(),
                    expires_at_ms: i64::MAX,
                    last_seen_ms: None,
                    revoked: false,
                }]
            } else {
                vec![]
            },
            available: true,
            lifetime: self.lifetime,
            remote: self.remote,
            running: self.running,
            offering: self.offer.is_some(),
            offering_projects: matches!(self.offer, Some(Command::PairProjects)),
            offering_diff: matches!(self.offer, Some(Command::PairDiff)),
            offering_terminal: match self.offer {
                Some(Command::PairTerminal { input }) => Some(input),
                _ => None,
            },
            offering_prompts: matches!(
                self.offer,
                Some(Command::PairPrompts | Command::PairProjects | Command::PairReviews)
            ),
            offering_approvals: matches!(
                self.offer,
                Some(Command::PairApprovals | Command::PairReviews)
            ),
            ..Status::default()
        }
    }

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<()> {
        Poll::Pending
    }

    fn link(&self) -> Option<&str> {
        self.offer?;
        Some(if self.remote {
            "https://remote.invalid/#pair=synthetic-appkit-remote-check"
        } else {
            "https://localhost:7411/#pair=synthetic-appkit-check-not-a-live-credential"
        })
    }

    fn changed(&mut self) {}
}

fn escape(window: &NSWindow) {
    send_key(window, "\u{1b}", 53, NSEventModifierFlags::empty());
}

fn focused(window: &NSWindow, key: &str) {
    assert!(
        window.firstResponder().as_deref() == Some(&*control(window, key)),
        "expected focus on {key}"
    );
}

fn reachable(window: &NSWindow, key: &str) -> String {
    let button = control(window, key)
        .downcast::<NSButton>()
        .expect("sharing button");
    let size = button.bounds().size;
    let visible = button.visibleRect().size;
    assert!(
        button.isEnabled() && !button.isHiddenOrHasHiddenAncestor(),
        "{key} unavailable"
    );
    assert!(
        visible.width >= 40.
            && visible.height >= 24.
            && visible.width + 1. >= size.width
            && visible.height + 1. >= size.height,
        "{key} clipped to {visible:?} of {size:?}"
    );
    button.title().to_string()
}

fn mode(window: &NSWindow, remote: bool, running: bool) {
    assert_eq!(
        reachable(window, "sharing-switch"),
        if remote {
            "Switch to Same network…"
        } else {
            "Switch to Remote…"
        }
    );
    assert!(find_control(window, "sharing-qr").is_none());
    assert!(find_control(window, "sharing-copy").is_none());
    assert_eq!(find_control(window, "sharing-stop").is_some(), running);
    assert_eq!(find_control(window, "sharing-pair").is_some(), running);
    assert_eq!(find_control(window, "sharing-diff").is_some(), running);
    if running {
        assert!(find_control(window, "sharing-start").is_none());
        reachable(window, "sharing-pair");
    } else {
        assert_eq!(
            reachable(window, "sharing-start"),
            if remote {
                "Start remote access"
            } else {
                "Start phone access"
            }
        );
    }
}

fn switch_review(window: &NSWindow, label: &str) {
    press(window, "sharing-switch");
    focused(window, "sharing-switch-back");
    let warning = control(window, "sharing-switch-warning");
    assert!(!warning.isHiddenOrHasHiddenAncestor());
    let area = warning.visibleRect().size;
    assert!(
        area.width > 100. && area.height >= 30.,
        "hidden warning {area:?}"
    );
    reachable(window, "sharing-switch-back");
    assert_eq!(reachable(window, "sharing-switch-confirm"), label);
    assert!(find_control(window, "sharing-qr").is_none());
    assert!(find_control(window, "sharing-start").is_none());
    assert!(find_control(window, "sharing-pair").is_none());
}

fn label(window: &NSWindow, key: &str) -> String {
    control(window, key)
        .downcast::<NSTextField>()
        .expect("sharing label")
        .stringValue()
        .to_string()
}

fn title(window: &NSWindow) -> String {
    label(window, "sharing-title")
}

fn inactivity(window: &NSWindow, expected: &str) {
    assert_eq!(
        reachable(window, "sharing-lifetime"),
        format!("Inactivity: {expected}")
    );
    assert!(find_control(window, "sharing-qr").is_none());
    assert!(find_control(window, "sharing-copy").is_none());
    reachable(window, "sharing-pair");
}

fn offer_inactivity(window: &NSWindow, expected: &str) {
    assert!(find_control(window, "sharing-lifetime").is_none());
    let message = label(window, "sharing-offer");
    assert!(
        message.contains(expected),
        "missing {expected} in {message:?}"
    );
}

fn lifetime_picker(window: &NSWindow) {
    let open = || {
        press(window, "sharing-lifetime");
        focused(window, "sharing-lifetime-back");
        reachable(window, "sharing-lifetime-back");
        assert!(find_control(window, "sharing-pair").is_none());
        assert!(find_control(window, "sharing-qr").is_none());
    };
    open();
    escape(window);
    focused(window, "sharing-lifetime");
    inactivity(window, "30 days");
    for (key, duration) in [
        ("sharing-lifetime-hour", "1 hour"),
        ("sharing-lifetime-day", "1 day"),
        ("sharing-lifetime-month", "30 days"),
        ("sharing-lifetime-week", "7 days"),
    ] {
        open();
        assert_eq!(reachable(window, key), duration);
        press(window, key);
        focused(window, "sharing-lifetime");
        inactivity(window, duration);
    }
    open();
    press(window, "sharing-lifetime-back");
    focused(window, "sharing-lifetime");
    inactivity(window, "7 days");
}

fn diff_pairing(window: &NSWindow, period: &str) {
    assert_eq!(reachable(window, "sharing-diff"), "Pair with diffs…");
    press(window, "sharing-diff");
    focused(window, "sharing-diff-back");
    assert_eq!(title(window), "View Git diffs?");
    assert_eq!(reachable(window, "sharing-diff-back"), "Back");
    assert_eq!(reachable(window, "sharing-diff-confirm"), "Allow diffs");
    let warning = control(window, "sharing-diff-warning")
        .downcast::<NSTextView>()
        .expect("diff disclosure");
    let area = warning.visibleRect().size;
    assert!(!warning.isHiddenOrHasHiddenAncestor() && area.width > 100. && area.height >= 30.);
    let text = warning.string().to_string();
    for phrase in [
        "eligible project chats",
        "untracked files",
        "read-only",
        period,
    ] {
        assert!(text.contains(phrase), "missing {phrase} in {text:?}");
    }
    let stale = control(window, "sharing-diff-confirm")
        .downcast::<NSButton>()
        .expect("diff confirmation");
    assert!(find_control(window, "sharing-qr").is_none());
    assert!(find_control(window, "sharing-copy").is_none());
    send_key(window, "\t", 48, NSEventModifierFlags::empty());
    focused(window, "sharing-diff-confirm");
    escape(window);
    focused(window, "sharing-diff");
    inactivity(window, period);

    enter(window);
    focused(window, "sharing-diff-back");
    assert!(stale.window().is_none() && !stale.isEnabled());
    stale.accessibilityPerformPress();
    focused(window, "sharing-diff-back");
    assert!(find_control(window, "sharing-qr").is_none());
    enter(window);
    focused(window, "sharing-diff");
    inactivity(window, period);

    enter(window);
    focused(window, "sharing-diff-back");
    send_key(window, "\t", 48, NSEventModifierFlags::empty());
    focused(window, "sharing-diff-confirm");
    assert!(find_control(window, "sharing-qr").is_none());
    enter(window);
    focused(window, "settings-sharing");
    assert_eq!(title(window), "Read + diffs");
    offer_inactivity(window, period);
    assert!(find_control(window, "sharing-diff").is_none());
    let qr = control(window, "sharing-qr");
    reachable(window, "sharing-copy");
    reachable(window, "sharing-cancel");
    press(window, "sharing-cancel");
    assert!(qr.window().is_none());
    inactivity(window, period);
}

fn switch_modes(window: &NSWindow) {
    window.setContentSize(NSSize::new(410., 650.));
    mode(window, false, false);
    switch_review(window, "Switch to Remote");
    escape(window);
    focused(window, "sharing-switch");
    mode(window, false, false);
    switch_review(window, "Switch to Remote");
    press(window, "sharing-switch-confirm");
    focused(window, "settings-sharing");
    mode(window, true, false);
    switch_review(window, "Switch to Same network");
    press(window, "sharing-switch-back");
    focused(window, "sharing-switch");
    mode(window, true, false);

    press(window, "sharing-start");
    mode(window, true, true);
    lifetime_picker(window);
    diff_pairing(window, "7 days");
    press(window, "sharing-pair-prompts");
    focused(window, "sharing-prompts-back");
    assert_eq!(
        reachable(window, "sharing-projects-toggle"),
        "Allow new threads"
    );
    press(window, "sharing-projects-toggle");
    focused(window, "sharing-projects-toggle");
    assert_eq!(reachable(window, "sharing-prompts-confirm"), "Allow both");
    escape(window);
    focused(window, "sharing-pair-prompts");
    press(window, "sharing-pair-prompts");
    assert_eq!(
        reachable(window, "sharing-prompts-confirm"),
        "Allow prompts"
    );
    press(window, "sharing-projects-toggle");
    press(window, "sharing-prompts-confirm");
    assert_eq!(title(window), "Read + prompts + new threads");
    offer_inactivity(window, "7 days");
    press(window, "sharing-cancel");
    reachable(window, "sharing-pair-prompts");
    press(window, "sharing-pair-prompts");
    reachable(window, "sharing-prompts-confirm");
    press(window, "sharing-prompts-confirm");
    assert_eq!(title(window), "Read + prompts");
    offer_inactivity(window, "7 days");
    let remote_qr = control(window, "sharing-qr");
    assert!(find_control(window, "sharing-switch").is_none());
    reachable(window, "sharing-cancel");
    press(window, "sharing-cancel");
    assert!(remote_qr.window().is_none());
    inactivity(window, "7 days");
    mode(window, true, true);

    switch_review(window, "Stop and switch");
    press(window, "sharing-switch-back");
    focused(window, "sharing-switch");
    mode(window, true, true);
    switch_review(window, "Stop and switch");
    press(window, "sharing-switch-confirm");
    focused(window, "settings-sharing");
    mode(window, false, false);

    press(window, "sharing-start");
    mode(window, false, true);
    switch_review(window, "Stop and switch");
    escape(window);
    focused(window, "sharing-switch");
    mode(window, false, true);
    press(window, "sharing-pair");
    assert_eq!(title(window), "Read only");
    let local_qr = control(window, "sharing-qr");
    assert!(!std::ptr::eq(&*local_qr, &*remote_qr));
    assert!(find_control(window, "sharing-switch").is_none());
    reachable(window, "sharing-stop");
    press(window, "sharing-stop");
    assert!(local_qr.window().is_none());
    mode(window, false, false);
}

fn scratch_consent(window: &NSWindow) {
    let review = || {
        let list = control(window, "sharing-devices")
            .downcast::<objc2_app_kit::NSTableView>()
            .expect("paired devices");
        assert_eq!(list.numberOfRows(), 1);
        assert!(window.makeFirstResponder(Some(&list)));
        list.selectRowIndexes_byExtendingSelection(
            &objc2_foundation::NSIndexSet::indexSetWithIndex(0),
            false,
        );
        enter(window);
        focused(window, "sharing-keep");
        let warning = control(window, "sharing-warning")
            .downcast::<NSTextView>()
            .expect("scratch warning");
        assert!(warning.visibleRect().size.height >= 30.);
        assert!(warning.string().to_string().contains("Test phone"));
        reachable(window, "sharing-revoke");
        reachable(window, "sharing-scratch")
    };
    assert_eq!(review(), "Allow scratch chats");
    escape(window);
    focused(window, "sharing-devices");
    for action in ["Allow scratch chats", "Disable scratch chats"] {
        assert_eq!(review(), action);
        press(window, "sharing-scratch");
        focused(window, "sharing-devices");
    }
    println!("AppKit scratch consent passed");
}

fn check() {
    let window = test_window();
    let editor = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    // SAFETY: This main-thread fixture owns the empty draft and inserts at its start.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("keep 🍊"), NSRange::new(0, 0))
    };
    let selection = NSRange::new(5, 2);
    editor.setSelectedRange(selection);
    assert!(shortcut(&window, ",", 43, false));
    press(&window, "settings-sharing");
    press(&window, "sharing-start");
    scratch_consent(&window);
    inactivity(&window, "30 days");
    diff_pairing(&window, "30 days");
    press(&window, "sharing-pair-prompts");
    assert!(find_control(&window, "sharing-qr").is_none());
    focused(&window, "sharing-prompts-back");
    escape(&window);
    focused(&window, "sharing-pair-prompts");
    assert!(find_control(&window, "sharing-qr").is_none());
    press(&window, "sharing-pair-prompts");
    press(&window, "sharing-prompts-confirm");
    assert_eq!(title(&window), "Read + prompts");
    offer_inactivity(&window, "30 days");
    let code = control(&window, "sharing-qr");
    let side = code.frame().size;
    assert_eq!(side.width, side.height);
    assert!(side.width > 100. && code.wantsLayer());
    press(&window, "sharing-cancel");
    assert!(find_control(&window, "sharing-qr").is_none());
    press(&window, "sharing-pair-approvals");
    focused(&window, "sharing-approvals-back");
    escape(&window);
    focused(&window, "sharing-pair-approvals");
    for (prompts, expected) in [
        (true, "Read + prompts + approvals"),
        (false, "Read + approvals"),
    ] {
        press(&window, "sharing-pair-approvals");
        if prompts {
            press(&window, "sharing-approvals-prompts");
            focused(&window, "sharing-approvals-prompts");
        }
        assert!(find_control(&window, "sharing-qr").is_none());
        press(&window, "sharing-approvals-confirm");
        assert_eq!(title(&window), expected);
        assert!(find_control(&window, "sharing-qr").is_some());
        press(&window, "sharing-cancel");
        assert!(find_control(&window, "sharing-qr").is_none());
    }
    press(&window, "sharing-pair-terminal");
    focused(&window, "sharing-terminal-back");
    escape(&window);
    focused(&window, "sharing-pair-terminal");
    for (input, expected) in [
        (true, "Read + terminal input"),
        (false, "Read + terminal view"),
    ] {
        press(&window, "sharing-pair-terminal");
        if input {
            press(&window, "sharing-terminal-input");
            focused(&window, "sharing-terminal-input");
        }
        assert!(find_control(&window, "sharing-qr").is_none());
        press(&window, "sharing-terminal-confirm");
        assert_eq!(title(&window), expected);
        assert!(find_control(&window, "sharing-qr").is_some());
        press(&window, "sharing-cancel");
        assert!(find_control(&window, "sharing-qr").is_none());
    }
    press(&window, "sharing-pair");
    assert_eq!(title(&window), "Read only");
    assert!(find_control(&window, "sharing-qr").is_some());
    press(&window, "sharing-stop");
    assert!(find_control(&window, "sharing-qr").is_none());
    assert!(find_control(&window, "sharing-start").is_some());
    switch_modes(&window);
    escape(&window);
    let restored = draft(&window);
    assert!(window.firstResponder().as_deref() == Some(&*restored));
    assert_eq!(restored.string().to_string(), "keep 🍊");
    assert_eq!(NSTextInputClient::selectedRange(&*restored), selection);
    println!("AppKit phone access passed at {} pt", side.width);
}

pub fn run(require_key_window: bool) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let services = DesktopServices::from(files).with_phone_host(|_| Box::<Fixture>::default());
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(require_key_window, move || {
        let ok = std::panic::catch_unwind(check).is_ok();
        drop(root);
        std::process::exit(i32::from(!ok));
    });
    peel::run("Peel checks", 1180, 820, model)
}
