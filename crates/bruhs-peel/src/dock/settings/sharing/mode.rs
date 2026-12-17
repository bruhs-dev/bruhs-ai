use super::*;
use peel::{document, TextBuffer, TextSnapshot};

pub(super) const SWITCH: Key = "sharing-switch";
pub(super) const BACK: Key = "sharing-switch-back";
const CONFIRM: Key = "sharing-switch-confirm";

pub(super) fn button_for(status: &Status) -> View<Action> {
    button(
        SWITCH,
        if status.remote {
            "Switch to Same network…"
        } else {
            "Switch to Remote…"
        },
        change(Change::ReviewSwitch),
    )
}

pub(super) struct Switch {
    binding: ButtonBinding,
    remote: bool,
    running: bool,
    warning: TextSnapshot,
}

impl Switch {
    pub(super) fn new(status: &Status) -> Self {
        let mut text = TextBuffer::default();
        if status.running {
            text.push("Switching stops phone access and disconnects all phones. ");
        }
        text.push("Access stays off until you start it. Each mode has a separate list of paired devices.\n\n");
        text.push(if status.remote {
            "Same network requires both devices to use the same Wi-Fi. Switching keeps your saved relay access for next time."
        } else {
            "Pair for the first time on the same Wi-Fi. Remote uses saved relay access on this computer to connect from other networks.\n\nSessions stay encrypted. relay.bruhs.ai sees network addresses and timing."
        });
        Self {
            binding: ButtonBinding::default(),
            remote: !status.remote,
            running: status.running,
            warning: text.snapshot().start_at_top(true),
        }
    }

    fn current(&self, status: &Status) -> bool {
        !status.busy
            && !status.offering
            && self.remote != status.remote
            && self.running == status.running
    }

    pub(super) fn command(&self, status: &Status, binding: ButtonBinding) -> Option<Command> {
        (binding == self.binding && self.current(status)).then_some(Command::Switch {
            remote: self.remote,
        })
    }

    pub(super) fn view(&self, status: &Status, width: f64) -> View<Action> {
        let target = if !self.current(status) {
            "Connection changed"
        } else if self.remote {
            "Remote"
        } else {
            "Same network"
        };
        let back = button(BACK, "Back", change(Change::Keep)).height(34);
        let confirm = button(
            CONFIRM,
            if self.running {
                "Stop and switch"
            } else if self.remote {
                "Switch to Remote"
            } else {
                "Switch to Same network"
            },
            change(Change::ConfirmSwitch(self.binding.clone())),
        )
        .button_binding(&self.binding)
        .enabled(self.current(status))
        .height(34);
        let controls = if width < 400. {
            column([back, confirm]).gap(6).height(74)
        } else {
            row([back, confirm]).gap(8).height(34)
        };
        column([
            heading("sharing-title", target).height(30),
            document(
                "sharing-switch-warning",
                "Connection and pairing changes",
                self.warning.clone(),
            ),
            controls,
        ])
        .gap(8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::settings::sharing::tests::{page, Host};
    use peel::{Control, Input, Session};

    fn status(remote: bool, running: bool) -> Status {
        Status {
            available: true,
            remote,
            running,
            ..Default::default()
        }
    }

    fn binding(ui: &Session<Host>, key: Key) -> ButtonBinding {
        ui.node(key)
            .unwrap()
            .control
            .button_binding()
            .unwrap()
            .clone()
    }

    #[test]
    fn sharing_switch_requires_a_fresh_review_and_never_starts_access() {
        for remote in [false, true] {
            for running in [false, true] {
                let mut ui = page(status(remote, running));
                ui.dispatch(change(Change::Send(Command::Switch { remote: !remote })));
                assert!(ui.input(SWITCH, Input::Activate));
                assert_eq!(ui.take_focus(), Some(BACK));
                let previous = binding(&ui, CONFIRM);
                assert!(ui.node("sharing-start").is_none());
                assert!(ui.node("sharing-pair").is_none());
                let Control::Document { text, .. } =
                    &ui.node("sharing-switch-warning").unwrap().control
                else {
                    panic!()
                };
                let warning = text.text();
                for phrase in [
                    "separate list",
                    "same Wi-Fi",
                    "saved relay access",
                    "stays off",
                ] {
                    assert!(warning.contains(phrase), "{warning}");
                }
                if !remote {
                    for phrase in ["relay.bruhs.ai", "addresses and timing", "encrypted"] {
                        assert!(warning.contains(phrase));
                    }
                }
                if running {
                    assert!(warning.contains("disconnects"));
                    assert_eq!(ui.node(CONFIRM).unwrap().control.name(), "Stop and switch");
                }
                assert!(ui.dismiss_dialog());
                assert_eq!(ui.take_focus(), Some(SWITCH));
                assert!(ui.input(SWITCH, Input::Activate));
                assert!(ui.input(BACK, Input::Activate));
                assert_eq!(ui.take_focus(), Some(SWITCH));
                assert!(ui.input(SWITCH, Input::Activate));
                ui.dispatch(change(Change::ConfirmSwitch(previous)));
                ui.dispatch(change(Change::Send(Command::Pair)));
                ui.dispatch(change(Change::Send(Command::Stop)));
                assert!(ui.model().sent.is_empty());
                let current = binding(&ui, CONFIRM);
                assert!(ui.input(CONFIRM, Input::Activate));
                assert_eq!(ui.take_focus(), Some(LINK));
                ui.dispatch(change(Change::ConfirmSwitch(current)));
                assert!(
                    matches!(ui.model().sent.as_slice(),[Command::Switch {remote: target}] if *target != remote)
                );
            }
        }
    }

    #[test]
    fn sharing_start_is_bound_to_the_selected_mode_and_each_explicit_click() {
        for remote in [false, true] {
            let mut ui = page(status(remote, false));
            let key = "sharing-start";
            let original = binding(&ui, key);
            ui.dispatch(change(Change::Start(original.clone(), !remote)));
            ui.dispatch(change(Change::Send(Command::StartRemote)));
            ui.dispatch(change(Change::Send(Command::Start)));
            assert!(ui.input(SWITCH, Input::Activate));
            ui.dispatch(change(Change::Start(original.clone(), remote)));
            assert!(ui.model().sent.is_empty());
            assert!(ui.input(CONFIRM, Input::Activate));
            ui.dispatch(change(Change::Start(original, remote)));
            assert_eq!(ui.model().sent.len(), 1);
            let next = binding(&ui, key);
            assert!(ui.input(key, Input::Activate));
            ui.dispatch(change(Change::Start(next, remote)));
            assert_eq!(ui.model().sent.len(), 2);
            if remote {
                assert!(matches!(ui.model().sent[1], Command::StartRemote));
            } else {
                assert!(matches!(ui.model().sent[1], Command::Start));
            }
        }
    }

    #[test]
    fn sharing_switch_cannot_confirm_changed_state_or_displace_an_offer_or_revoke() {
        let panel = Switch::new(&status(false, true));
        for unavailable in [
            Status {
                busy: true,
                ..status(false, true)
            },
            Status {
                offering: true,
                ..status(false, true)
            },
            status(true, true),
            status(false, false),
        ] {
            assert!(panel.command(&unavailable, panel.binding.clone()).is_none());
            if unavailable.busy || unavailable.offering {
                let mut ui = page(unavailable);
                assert!(ui.node(SWITCH).is_none());
                ui.dispatch(change(Change::ReviewSwitch));
                assert!(ui.node(CONFIRM).is_none());
                assert!(ui.model().sent.is_empty());
            }
        }
        let mut ui = page(Status {
            devices: vec![MobileDevice {
                id: Uuid::from_u128(1),
                name: "Phone".into(),
                scopes: Default::default(),
                expires_at_ms: i64::MAX,
                last_seen_ms: None,
                revoked: false,
            }],
            notice: Some("Access started"),
            ..status(true, true)
        });
        for (width, height) in [(420., 480.), (650., 480.), (1100., 800.)] {
            ui.resize(width, height);
            assert!(ui.node(DEVICES).unwrap().bounds.height >= 36.);
            assert!(ui.node(SWITCH).unwrap().bounds.height >= 30.);
            assert!(ui.input(SWITCH, Input::Activate));
            let bounds = ui.dialog_bounds().unwrap();
            for key in [BACK, CONFIRM, "sharing-switch-warning"] {
                let b = ui.node(key).unwrap().bounds;
                assert!(b.height >= 30. && b.width >= 120.);
                assert!(b.y + b.height <= bounds.y + bounds.height);
            }
            assert!(ui.input(BACK, Input::Activate));
        }
        assert!(ui.input(DEVICES, Input::Open(1)));
        assert!(ui.node(SWITCH).is_none());
        ui.dispatch(change(Change::ReviewSwitch));
        assert!(ui.node(KEEP).is_some());
        assert!(ui.node(CONFIRM).is_none());
        assert!(ui.model().sent.is_empty());
    }
}
