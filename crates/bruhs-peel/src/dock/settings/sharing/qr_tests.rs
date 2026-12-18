use super::*;
use crate::phone::{Host, Workspace};
use peel::{Control, Input, Scene, Session};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    task::{Context as Waker, Poll},
};

const SAMPLE: &str = "bruhs://test.invalid/sample-qr-only";

#[derive(Default)]
struct Probe {
    reads: Cell<usize>,
    pending: Cell<bool>,
    prompts: Cell<bool>,
    projects: Cell<bool>,
    approvals: Cell<bool>,
    diff: Cell<bool>,
    terminal: Cell<Option<bool>>,
}

struct Local(Rc<Probe>);

impl Host for Local {
    fn control(&mut self, command: Command, _: &mut Workspace<'_>) -> Status {
        match command {
            Command::Pair
            | Command::PairPrompts
            | Command::PairProjects
            | Command::PairApprovals
            | Command::PairReviews
            | Command::PairDiff
            | Command::PairTerminal { .. } => {
                self.0.pending.set(true);
                self.0
                    .projects
                    .set(matches!(command, Command::PairProjects));
                self.0.diff.set(matches!(command, Command::PairDiff));
                self.0.terminal.set(match command {
                    Command::PairTerminal { input } => Some(input),
                    _ => None,
                });
                self.0.prompts.set(matches!(
                    command,
                    Command::PairPrompts | Command::PairProjects | Command::PairReviews
                ));
                self.0.approvals.set(matches!(
                    command,
                    Command::PairApprovals | Command::PairReviews
                ));
            }
            Command::Stop | Command::Cancel => self.0.pending.set(false),
            _ => {}
        }
        Status {
            available: true,
            running: !matches!(command, Command::Stop),
            offering: self.0.pending.get(),
            offering_diff: self.0.pending.get() && self.0.diff.get(),
            offering_terminal: self.0.terminal.get().filter(|_| self.0.pending.get()),
            offering_projects: self.0.pending.get() && self.0.projects.get(),
            offering_prompts: self.0.pending.get() && self.0.prompts.get(),
            offering_approvals: self.0.pending.get() && self.0.approvals.get(),
            ..Status::default()
        }
    }

    fn poll_ready(&mut self, _: &mut Waker<'_>) -> Poll<()> {
        Poll::Pending
    }

    fn link(&self) -> Option<&str> {
        self.0.reads.set(self.0.reads.get() + 1);
        self.0.pending.get().then_some(SAMPLE)
    }

    fn changed(&mut self) {}
}

#[test]
fn diff_disclosure_follows_the_confirmed_offer_only() {
    let probe = Rc::new(Probe::default());
    let mut app = Sidebar::fixture();
    app.dock.host = Some(Rc::new(RefCell::new(Box::new(Local(probe.clone())))));
    app.dock.phone.available = true;
    let mut ui = Session::new(app, 1100., 800.);
    for key in ["settings", LINK, "sharing-start", diff::LINK] {
        assert!(ui.input(key, Input::Activate));
    }
    assert_eq!(probe.reads.get(), 0);
    assert!(ui.input(diff::CONFIRM, Input::Activate));
    assert!(probe.diff.get());
    assert!(!probe.prompts.get() && !probe.approvals.get() && probe.terminal.get().is_none());
    let code = scene(&ui).clone();
    ui.set_clipboard_writer(|value| value == SAMPLE);
    assert!(ui.input("sharing-copy", Input::Activate));
    ui.resize(315., 480.);
    assert!(code.same_snapshot(scene(&ui)));
    assert_eq!(
        ui.node("sharing-title").unwrap().control.name(),
        "Read + diffs"
    );
    assert!(ui.node(diff::LINK).is_none());
    assert!(ui.input("sharing-cancel", Input::Activate));
    assert!(ui.node("sharing-qr").is_none());
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(!probe.diff.get());
    assert_eq!(ui.node("sharing-title").unwrap().control.name(), READ_ONLY);

    let ui = tests::page(Status {
        available: true,
        running: true,
        offering: true,
        offering_diff: true,
        ..Status::default()
    });
    assert!(ui.node("sharing-qr").is_none());
    assert_eq!(
        ui.node("sharing-title").unwrap().control.name(),
        "Read + diffs"
    );
    assert!(ui.node("sharing-copy").is_some());
}

fn scene(ui: &Session<Sidebar>) -> &Scene {
    let node = ui
        .node("sharing-qr")
        .expect("Missing pairing QR for active offer");
    let Control::Canvas { scene, .. } = &node.control else {
        panic!("Pairing offer requires a canvas")
    };
    scene
}

#[test]
fn pairing_qr_exists_only_during_the_current_offer() {
    let probe = Rc::new(Probe::default());
    let mut app = Sidebar::fixture();
    app.dock.host = Some(Rc::new(RefCell::new(Box::new(Local(probe.clone())))));
    app.dock.phone.available = true;
    let mut ui = Session::new(app, 1100., 800.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input(LINK, Input::Activate));
    assert_eq!(
        ui.node("sharing-start").unwrap().control.name(),
        "Start phone access"
    );
    assert!(ui.input("sharing-start", Input::Activate));
    assert_eq!(
        ui.node("sharing-pair").unwrap().control.name(),
        "Show pairing QR"
    );
    assert!(ui.node("sharing-qr").is_none());
    assert!(ui.input("sharing-pair", Input::Activate));
    let first = scene(&ui).clone();
    assert_eq!(probe.reads.get(), 1);
    for (width, height) in [(1100., 800.), (650., 480.), (420., 760.), (420., 480.)] {
        ui.resize(width, height);
        let code = ui.node("sharing-qr").unwrap().bounds;
        assert_eq!(code.width, code.height);
        assert!(code.width >= 108.);
        assert!(first.same_snapshot(scene(&ui)));
        assert!(ui.node(lifetime::LINK).is_none());
        assert!(ui
            .node("sharing-offer")
            .unwrap()
            .control
            .name()
            .contains("30 days"));
        for key in ["sharing-copy", "sharing-cancel", "sharing-stop"] {
            let button = ui.node(key).unwrap().bounds;
            assert!(button.height >= 30.);
            assert!(button.x >= code.x + code.width || button.y >= code.y + code.height);
            assert!(button.x + button.width <= width && button.y + button.height <= height);
        }
        assert!(ui
            .nodes()
            .iter()
            .all(|node| !node.control.name().contains(SAMPLE)));
    }
    ui.dispatch(Action::Phone(Command::Refresh));
    assert!(ui.input(LINK, Input::Activate));
    assert!(first.same_snapshot(scene(&ui)));
    assert_eq!(probe.reads.get(), 1);
    ui.set_clipboard_writer(|value| value == SAMPLE);
    assert!(ui.input("sharing-copy", Input::Activate));
    assert_eq!(probe.reads.get(), 2);
    assert!(ui
        .node("sharing-notice")
        .unwrap()
        .control
        .name()
        .contains("copied"));
    assert!(first.same_snapshot(scene(&ui)));
    assert!(ui.input("sharing-cancel", Input::Activate));
    assert!(ui.node("sharing-qr").is_none());
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(!first.same_snapshot(scene(&ui)));
    probe.pending.set(false);
    ui.dispatch(Action::Phone(Command::Refresh));
    assert!(ui.node("sharing-qr").is_none());
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(ui.input("settings-inbox", Input::Activate));
    assert!(!probe.pending.get());
    assert!(ui.node("sharing-qr").is_none());
}

#[test]
fn retained_pairing_code_matches_every_module_and_the_quiet_zone() {
    use bruhs_models::qr::{QrCode, QrEcc};
    let matrix = QrCode::encode_text(SAMPLE, QrEcc::Medium).unwrap();
    let code = qr::PairingQr::encode(SAMPLE).unwrap();
    let side = u16::try_from(matrix.size()).unwrap() + 8;
    let center = |index: u16| (f32::from(index) + 0.5) / f32::from(side);
    for y in 0..side {
        for x in 0..side {
            let dark = x >= 4 && y >= 4 && matrix.module(usize::from(x - 4), usize::from(y - 4));
            let value = if dark { 0. } else { 1. };
            assert_eq!(
                code.scene.sample(center(x), center(y)),
                Some([value, value, value, 1.])
            );
        }
    }
}

#[test]
fn prompt_grant_survives_copy_and_resize_and_resets_after_cancellation() {
    let probe = Rc::new(Probe::default());
    let mut app = Sidebar::fixture();
    app.dock.host = Some(Rc::new(RefCell::new(Box::new(Local(probe.clone())))));
    app.dock.phone.available = true;
    let mut ui = Session::new(app, 1100., 800.);
    for key in ["settings", LINK, "sharing-start"] {
        assert!(ui.input(key, Input::Activate));
    }
    ui.set_clipboard_writer(|value| value == SAMPLE);
    for (projects, grant) in [
        (true, "Read + prompts + new threads"),
        (false, "Read + prompts"),
    ] {
        assert!(ui.input(PROMPTS, Input::Activate));
        if projects {
            assert!(ui.input(PROJECTS, Input::Activate));
            assert_eq!(probe.reads.get(), 0);
        }
        assert!(ui.input(CONFIRM, Input::Activate));
        assert!(probe.prompts.get());
        assert_eq!(probe.projects.get(), projects);
        let code = scene(&ui).clone();
        assert!(ui.input("sharing-copy", Input::Activate));
        for (width, height) in [(315., 480.), (420., 480.), (650., 480.), (1100., 800.)] {
            ui.resize(width, height);
            assert!(code.same_snapshot(scene(&ui)));
            assert_eq!(ui.node("sharing-title").unwrap().control.name(), grant);
            assert!(ui.node("sharing-notice").is_some());
            assert!(ui.node("sharing-cancel").unwrap().bounds.height >= 30.);
        }
        assert!(ui.input("sharing-cancel", Input::Activate));
        assert!(ui.node("sharing-qr").is_none());
    }
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(!probe.prompts.get());
    assert_eq!(
        ui.node("sharing-title").unwrap().control.name(),
        "Read only"
    );
}

#[test]
fn approval_qr_grants_apply_only_to_the_confirmed_offer() {
    let probe = Rc::new(Probe::default());
    let mut app = Sidebar::fixture();
    app.dock.host = Some(Rc::new(RefCell::new(Box::new(Local(probe.clone())))));
    app.dock.phone.available = true;
    let mut ui = Session::new(app, 1100., 800.);
    for key in ["settings", LINK, "sharing-start"] {
        assert!(ui.input(key, Input::Activate));
    }
    for prompts in [true, false] {
        assert!(ui.input(APPROVALS, Input::Activate));
        if prompts {
            assert!(ui.input(approvals::TOGGLE, Input::Activate));
        }
        assert!(ui.node("sharing-qr").is_none());
        assert!(ui.input(approvals::CONFIRM, Input::Activate));
        assert_eq!(probe.prompts.get(), prompts);
        assert!(probe.approvals.get());
        let code = scene(&ui).clone();
        for (width, height) in [(420., 480.), (1100., 800.)] {
            ui.resize(width, height);
            assert!(code.same_snapshot(scene(&ui)));
            assert_eq!(
                ui.node("sharing-title").unwrap().control.name(),
                grant(prompts, true)
            );
            assert!(ui.node(APPROVALS).is_none());
        }
        assert!(ui.input("sharing-cancel", Input::Activate));
        assert!(ui.node("sharing-qr").is_none());
    }
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(!probe.approvals.get() && !probe.prompts.get());
    assert_eq!(ui.node("sharing-title").unwrap().control.name(), READ_ONLY);
}

#[test]
fn terminal_pairing_qr_tracks_only_the_fresh_terminal_choice() {
    let probe = Rc::new(Probe::default());
    let mut app = Sidebar::fixture();
    app.dock.host = Some(Rc::new(RefCell::new(Box::new(Local(probe.clone())))));
    app.dock.phone.available = true;
    let mut ui = Session::new(app, 1100., 800.);
    for key in ["settings", LINK, "sharing-start"] {
        assert!(ui.input(key, Input::Activate));
    }
    for input in [true, false] {
        assert!(ui.input(TERMINAL, Input::Activate));
        if input {
            assert!(ui.input(terminal::TOGGLE, Input::Activate));
        }
        assert!(ui.node("sharing-qr").is_none());
        assert!(ui.input(terminal::CONFIRM, Input::Activate));
        assert_eq!(probe.terminal.get(), Some(input));
        assert!(!probe.prompts.get() && !probe.approvals.get());
        let code = scene(&ui).clone();
        for (width, height) in [(420., 480.), (1100., 800.)] {
            ui.resize(width, height);
            assert!(code.same_snapshot(scene(&ui)));
            assert_eq!(
                ui.node("sharing-title").unwrap().control.name(),
                terminal_grant(input)
            );
            assert!(ui.node(TERMINAL).is_none());
        }
        assert!(ui.input("sharing-cancel", Input::Activate));
        assert!(ui.node("sharing-qr").is_none());
    }
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(probe.terminal.get().is_none());
    assert_eq!(ui.node("sharing-title").unwrap().control.name(), READ_ONLY);
}
