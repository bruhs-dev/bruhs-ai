use super::tests::page;
use super::*;
use peel::{Control, Input};

fn running() -> Status {
    Status {
        available: true,
        running: true,
        ..Status::default()
    }
}

#[test]
fn prompt_access_needs_fresh_confirmation_for_each_offer() {
    let mut ui = page(running());
    ui.dispatch(change(Change::Send(Command::PairPrompts)));
    assert!(ui.input(PROMPTS, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BACK));
    assert!(ui.model().sent.is_empty());
    assert!(ui.node("sharing-qr").is_none());
    assert!(ui.node("sharing-pair").is_none());
    let old = ui
        .node(CONFIRM)
        .unwrap()
        .control
        .button_binding()
        .unwrap()
        .clone();
    let review = ui.node("sharing-prompts-warning").unwrap().control.name();
    assert!(review.contains("act on this computer"));
    assert!(review.contains("Approvals and questions"));
    for (width, height) in [(420., 480.), (650., 480.), (1100., 800.)] {
        ui.resize(width, height);
        let dialog = ui.dialog_bounds().unwrap();
        for key in [BACK, CONFIRM] {
            let b = ui.node(key).unwrap().bounds;
            assert!(b.height >= 30. && b.width >= 110.);
            assert!(b.y + b.height <= dialog.y + dialog.height);
        }
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(PROMPTS));
    assert!(ui.input(PROMPTS, Input::Activate));
    ui.dispatch(change(Change::ConfirmPrompts(old)));
    assert!(ui.model().sent.is_empty());
    assert!(ui.input(CONFIRM, Input::Activate));
    assert_eq!(ui.take_focus(), Some(LINK));
    assert!(ui.node(CONFIRM).is_none());
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(matches!(
        ui.model().sent.as_slice(),
        [Command::PairPrompts, Command::Pair]
    ));
}

#[test]
fn devices_show_scopes_and_link_fallback_keeps_the_grant_visible() {
    let device = |name: &str, scopes| MobileDevice {
        id: Uuid::new_v4(),
        name: name.into(),
        scopes,
        expires_at_ms: i64::MAX,
        last_seen_ms: None,
        revoked: false,
    };
    use MobileScope::{Prompt, Read};
    let mut ui = page(Status {
        offering: true,
        offering_prompts: true,
        notice: Some("Link ready"),
        devices: vec![
            device("A", [Read].into()),
            device("B", [Read, Prompt].into()),
        ],
        ..running()
    });
    ui.resize(420., 480.);
    assert_eq!(
        ui.node("sharing-title").unwrap().control.name(),
        "Read + prompts"
    );
    assert!(ui.node(PROMPTS).is_none());
    let list = ui.node(DEVICES).unwrap();
    assert!(list.bounds.height >= 40.);
    let Control::List { rows, .. } = &list.control else {
        panic!("expected device list")
    };
    assert_eq!(rows.items()[0].detail.as_deref(), Some("Read only"));
    assert_eq!(rows.items()[1].detail.as_deref(), Some("Read + prompts"));
    assert!(ui.input("sharing-copy", Input::Activate));
    assert!(ui.input("sharing-cancel", Input::Activate));
    assert!(matches!(
        ui.model().sent.as_slice(),
        [Command::Copy, Command::Cancel]
    ));
}

#[test]
fn prompt_review_is_inert_while_busy_stopped_or_already_pairing() {
    for status in [
        Status {
            busy: true,
            ..running()
        },
        Status {
            running: false,
            ..running()
        },
        Status {
            offering: true,
            ..running()
        },
    ] {
        let mut ui = page(status);
        assert!(!ui.input(PROMPTS, Input::Activate));
        assert!(!ui.input(APPROVALS, Input::Activate));
        assert!(!ui.input(TERMINAL, Input::Activate));
        ui.dispatch(change(Change::ReviewTerminal));
        assert!(ui.node(terminal::CONFIRM).is_none());
        ui.dispatch(change(Change::ReviewApprovals));
        assert!(ui.node(approvals::CONFIRM).is_none());
        ui.dispatch(change(Change::ReviewPrompts));
        ui.dispatch(change(Change::Send(Command::PairPrompts)));
        assert!(ui.node(CONFIRM).is_none());
        assert!(ui.model().sent.is_empty());
    }
}

#[test]
fn approval_review_rejects_stale_choices_and_returns_to_the_safe_default() {
    let mut ui = page(running());
    for command in [Command::PairApprovals, Command::PairReviews] {
        ui.dispatch(change(Change::Send(command)));
    }
    assert!(ui.input(APPROVALS, Input::Activate));
    assert_eq!(ui.take_focus(), Some(approvals::BACK));
    assert!(ui.node("sharing-qr").is_none());
    let before = ui
        .node(approvals::CONFIRM)
        .unwrap()
        .control
        .button_binding()
        .unwrap()
        .clone();
    let Control::Document { text, .. } = &ui.node("sharing-approvals-warning").unwrap().control
    else {
        panic!("expected a scrollable approval warning")
    };
    assert!(text.text().contains("act on this computer"));
    assert!(text.text().contains("private tool inputs"));
    assert!(text.text().contains("stay on the desktop"));
    assert!(ui.input(approvals::TOGGLE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(approvals::TOGGLE));
    let after = ui
        .node(approvals::CONFIRM)
        .unwrap()
        .control
        .button_binding()
        .unwrap()
        .clone();
    assert!(before != after);
    ui.dispatch(change(Change::ConfirmReview(before.clone())));
    ui.dispatch(change(Change::ToggleExtra(before)));
    assert!(ui.model().sent.is_empty());
    let Control::Document { text, .. } = &ui.node("sharing-approvals-warning").unwrap().control
    else {
        panic!("expected a scrollable approval warning")
    };
    assert!(text.text().contains("skip questions"));
    assert!(text.text().contains("change models"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(APPROVALS));
    assert!(ui.input(APPROVALS, Input::Activate));
    ui.dispatch(change(Change::ConfirmReview(after)));
    assert!(ui.model().sent.is_empty());
    assert!(ui.input(approvals::CONFIRM, Input::Activate));
    assert_eq!(ui.take_focus(), Some(LINK));
    assert!(ui.input(APPROVALS, Input::Activate));
    assert!(ui.input(approvals::TOGGLE, Input::Activate));
    assert!(ui.input(approvals::CONFIRM, Input::Activate));
    assert!(matches!(
        ui.model().sent.as_slice(),
        [Command::PairApprovals, Command::PairReviews]
    ));
}

#[test]
fn approval_grants_fit_the_compact_page_and_identify_each_paired_device() {
    use MobileScope::{Approve, Prompt, Read};
    let device = |scopes| MobileDevice {
        id: Uuid::new_v4(),
        name: "Phone".into(),
        scopes,
        expires_at_ms: i64::MAX,
        last_seen_ms: None,
        revoked: false,
    };
    let mut ui = page(Status {
        notice: Some("Access started"),
        devices: vec![
            device([Read, Approve].into()),
            device([Read, Prompt, Approve].into()),
        ],
        ..running()
    });
    for (width, height) in [(420., 480.), (650., 480.), (1100., 800.)] {
        ui.resize(width, height);
        let list = ui.node(DEVICES).unwrap();
        assert!(list.bounds.height >= 36.);
        let Control::List { rows, .. } = &list.control else {
            panic!("expected device list")
        };
        assert_eq!(rows.items()[0].detail.as_deref(), Some("Read + approvals"));
        assert_eq!(
            rows.items()[1].detail.as_deref(),
            Some("Read + prompts + approvals")
        );
        assert!(ui.input(APPROVALS, Input::Activate));
        let dialog = ui.dialog_bounds().unwrap();
        for key in [
            approvals::BACK,
            approvals::CONFIRM,
            approvals::TOGGLE,
            "sharing-approvals-warning",
        ] {
            let b = ui.node(key).unwrap().bounds;
            assert!(b.height >= 30. && b.width >= 110.);
            assert!(b.y + b.height <= dialog.y + dialog.height);
        }
        assert!(ui.input(approvals::BACK, Input::Activate));
    }
    assert!(ui.model().sent.is_empty());
}

#[test]
fn terminal_input_requires_fresh_confirmation_even_when_changing_grants() {
    let mut ui = page(running());
    for input in [false, true] {
        ui.dispatch(change(Change::Send(Command::PairTerminal { input })));
    }
    assert!(ui.input(TERMINAL, Input::Activate));
    assert_eq!(ui.take_focus(), Some(terminal::BACK));
    assert!(ui.node("sharing-qr").is_none());
    let Control::Document { text, .. } = &ui.node("sharing-terminal-warning").unwrap().control
    else {
        panic!("expected a terminal warning")
    };
    let text = text.text();
    for phrase in [
        "project chats",
        "sensitive",
        "switch tabs",
        "drawer is hidden",
        "cannot send input",
    ] {
        assert!(text.contains(phrase));
    }
    let monitor = ui
        .node(terminal::CONFIRM)
        .unwrap()
        .control
        .button_binding()
        .unwrap()
        .clone();
    assert!(ui.input(terminal::TOGGLE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(terminal::TOGGLE));
    ui.dispatch(change(Change::ConfirmReview(monitor.clone())));
    ui.dispatch(change(Change::ToggleExtra(monitor)));
    assert!(ui.model().sent.is_empty());
    let Control::Document { text, .. } = &ui.node("sharing-terminal-warning").unwrap().control
    else {
        panic!("expected a terminal input warning")
    };
    assert!(text.text().contains("commands that run on this computer"));
    let input = ui
        .node(terminal::CONFIRM)
        .unwrap()
        .control
        .button_binding()
        .unwrap()
        .clone();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(TERMINAL));
    assert!(ui.input(APPROVALS, Input::Activate));
    ui.dispatch(change(Change::ConfirmReview(input.clone())));
    assert!(ui.input(approvals::BACK, Input::Activate));
    assert!(ui.input(TERMINAL, Input::Activate));
    ui.dispatch(change(Change::ConfirmReview(input)));
    assert!(ui.model().sent.is_empty());
    assert!(ui.input(terminal::CONFIRM, Input::Activate));
    assert!(ui.input(TERMINAL, Input::Activate));
    assert!(ui.input(terminal::TOGGLE, Input::Activate));
    assert!(ui.input(terminal::CONFIRM, Input::Activate));
    assert!(matches!(
        ui.model().sent.as_slice(),
        [
            Command::PairTerminal { input: false },
            Command::PairTerminal { input: true }
        ]
    ));
}

#[test]
fn compact_devices_show_terminal_access_and_retain_entry_points() {
    use MobileScope::{Read, Terminal, TerminalInput};
    let device = |scopes| MobileDevice {
        id: Uuid::new_v4(),
        name: "Phone".into(),
        scopes,
        expires_at_ms: i64::MAX,
        last_seen_ms: None,
        revoked: false,
    };
    let mut ui = page(Status {
        notice: Some("Access started"),
        devices: vec![
            device([Read, Terminal].into()),
            device([Read, Terminal, TerminalInput].into()),
        ],
        ..running()
    });
    for (width, height) in [(420., 480.), (650., 480.), (1100., 800.)] {
        ui.resize(width, height);
        let list = ui.node(DEVICES).unwrap();
        assert!(list.bounds.height >= 36.);
        let Control::List { rows, .. } = &list.control else {
            panic!("expected device list")
        };
        assert_eq!(
            rows.items()[0].detail.as_deref(),
            Some("Read + terminal view")
        );
        assert_eq!(
            rows.items()[1].detail.as_deref(),
            Some("Read + terminal input")
        );
        for key in ["sharing-pair", PROMPTS, APPROVALS, TERMINAL, "sharing-stop"] {
            assert!(ui.node(key).unwrap().bounds.height >= 30.);
        }
        assert!(ui.input(TERMINAL, Input::Activate));
        for key in [
            terminal::BACK,
            terminal::CONFIRM,
            terminal::TOGGLE,
            "sharing-terminal-warning",
        ] {
            assert!(ui.node(key).unwrap().bounds.height >= 30.);
        }
        assert!(ui.input(terminal::BACK, Input::Activate));
    }
}
