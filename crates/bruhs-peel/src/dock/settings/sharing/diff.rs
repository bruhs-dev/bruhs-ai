use super::*;
use peel::{document, TextBuffer, TextSnapshot};

pub(super) const LINK: Key = "sharing-diff";
pub(super) const BACK: Key = "sharing-diff-back";
pub(super) const CONFIRM: Key = "sharing-diff-confirm";
const WARNING: Key = "sharing-diff-warning";

pub(super) struct Panel {
    pub(super) binding: ButtonBinding,
    period: Lifetime,
    remote: bool,
    warning: TextSnapshot,
}

impl Panel {
    pub(super) fn new(status: &Status) -> Self {
        let mut text = TextBuffer::default();
        text.push("Anyone with this one-time code can read messages and view Git diffs across all eligible project chats.\n\n");
        text.push("This shares the entire Git working tree, even when the project is a subfolder. It can reveal sensitive changes and secrets in untracked files.\n\n");
        text.push("Access is read-only. The phone cannot edit files, send prompts, approve requests or access the terminal.\n\n");
        text.push("Each use renews access for ");
        text.push(status.lifetime.label());
        text.push(".");
        Self {
            binding: ButtonBinding::default(),
            period: status.lifetime,
            remote: status.remote,
            warning: text.snapshot().start_at_top(true),
        }
    }

    pub(super) fn current(&self, status: &Status) -> bool {
        status.running
            && !status.busy
            && !status.offering
            && self.period == status.lifetime
            && self.remote == status.remote
    }

    pub(super) fn view(&self, status: &Status, width: f64) -> View<Action> {
        let back = button(BACK, "Back", change(Change::BackDiff(self.binding.clone())))
            .button_binding(&self.binding)
            .height(34);
        let confirm = button(
            CONFIRM,
            "Allow diffs",
            change(Change::ConfirmDiff(self.binding.clone())),
        )
        .button_binding(&self.binding)
        .enabled(self.current(status))
        .height(34);
        let controls = if width < 300. {
            column([back, confirm]).gap(6).height(74)
        } else {
            row([back, confirm]).gap(8).height(34)
        };
        column([
            heading("sharing-title", "View Git diffs?").height(30),
            document(WARNING, "Phone permissions and risks", self.warning.clone()),
            controls,
        ])
        .gap(8)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{page, Host};
    use super::*;
    use peel::{Control, Input, Session};

    fn running() -> Status {
        Status {
            available: true,
            running: true,
            ..Status::default()
        }
    }

    fn callback(ui: &Session<Host>, key: Key) -> Action {
        let Control::Button {
            action,
            binding: Some(_),
            ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected a bound button for {key}")
        };
        action.clone()
    }

    #[test]
    fn diff_pairing_needs_a_fresh_review_for_the_selected_lifetime() {
        let mut ui = page(running());
        ui.dispatch(change(Change::Send(Command::PairDiff)));
        assert!(ui.model().sent.is_empty());
        let old_open = callback(&ui, LINK);
        assert!(ui.input(LINK, Input::Activate));
        assert_eq!(ui.take_focus(), Some(BACK));
        let old_confirm = callback(&ui, CONFIRM);
        let old_back = callback(&ui, BACK);
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(LINK));
        ui.dispatch(old_open);
        assert!(ui.node(CONFIRM).is_none());
        assert!(ui.input(LINK, Input::Activate));
        ui.dispatch(old_confirm.clone());
        ui.dispatch(old_back.clone());
        assert!(ui.model().sent.is_empty());
        assert!(ui.input(BACK, Input::Activate));
        assert!(ui.input(lifetime::LINK, Input::Activate));
        assert!(ui.input("sharing-lifetime-week", Input::Activate));
        assert!(ui.input(LINK, Input::Activate));
        assert_eq!(ui.take_focus(), Some(BACK));
        ui.dispatch(old_confirm);
        ui.dispatch(old_back);
        assert!(ui.node("sharing-qr").is_none());
        assert!(ui.node("sharing-pair").is_none());
        assert!(ui.node(terminal::TOGGLE).is_none());
        assert!(ui.node(approvals::TOGGLE).is_none());
        let Control::Document { text, .. } = &ui.node(WARNING).unwrap().control else {
            panic!("expected a scrollable diff warning")
        };
        for phrase in [
            "Git diffs",
            "all eligible project chats",
            "entire Git working tree",
            "sensitive",
            "untracked files",
            "read-only",
            "Each use renews access for 7 days",
        ] {
            assert!(text.text().contains(phrase), "{phrase}");
        }
        assert!(matches!(
            ui.model().sent.as_slice(),
            [Command::SetLifetime(Lifetime::Week)]
        ));
        let confirm = callback(&ui, CONFIRM);
        assert!(ui.input(CONFIRM, Input::Activate));
        assert_eq!(ui.take_focus(), Some(super::super::LINK));
        ui.dispatch(confirm.clone());
        assert!(ui.input(APPROVALS, Input::Activate));
        ui.dispatch(confirm);
        assert!(ui.input(approvals::BACK, Input::Activate));
        assert!(ui.input("sharing-pair", Input::Activate));
        assert!(matches!(
            ui.model().sent.as_slice(),
            [
                Command::SetLifetime(Lifetime::Week),
                Command::PairDiff,
                Command::Pair
            ]
        ));
    }

    #[test]
    fn diff_review_rejects_changed_access_and_expiration() {
        let panel = Panel::new(&running());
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
            assert!(!panel.current(&status));
            let mut ui = page(status);
            assert!(!ui.input(LINK, Input::Activate));
            ui.dispatch(change(Change::Send(Command::PairDiff)));
            assert!(ui.node(CONFIRM).is_none());
            assert!(ui.model().sent.is_empty());
        }
        assert!(!panel.current(&Status {
            remote: true,
            ..running()
        }));
        let mut ui = page(running());
        assert!(ui.input(LINK, Input::Activate));
        let confirm = callback(&ui, CONFIRM);
        ui.dispatch(Action::Phone(Command::SetLifetime(Lifetime::Day)));
        assert!(!ui.input(CONFIRM, Input::Activate));
        ui.dispatch(confirm);
        assert!(matches!(
            ui.model().sent.as_slice(),
            [Command::SetLifetime(Lifetime::Day)]
        ));
        assert!(ui.input(BACK, Input::Activate));
        assert_eq!(ui.take_focus(), Some(LINK));
    }

    #[test]
    fn diff_review_and_device_permissions_fit_compact_settings() {
        use MobileScope::{Diff, Read};
        let device = MobileDevice {
            id: Uuid::new_v4(),
            name: "Phone".into(),
            scopes: [Read, Diff].into(),
            expires_at_ms: i64::MAX,
            last_seen_ms: None,
            revoked: false,
        };
        let mut ui = page(Status {
            notice: Some("Access started"),
            devices: vec![device],
            ..running()
        });
        for (width, height) in [
            (315., 480.),
            (420., 480.),
            (570., 480.),
            (650., 480.),
            (1100., 800.),
        ] {
            ui.resize(width, height);
            let dialog = ui.dialog_bounds().unwrap();
            let list = ui.node(DEVICES).unwrap();
            assert!(list.bounds.height >= 36., "{width}: {:?}", list.bounds);
            let Control::List { rows, .. } = &list.control else {
                panic!("expected device list")
            };
            assert_eq!(rows.items()[0].detail.as_deref(), Some("Read + diffs"));
            assert_eq!(ui.node(LINK).unwrap().control.name(), "Pair with diffs…");
            for key in [
                lifetime::LINK,
                mode::SWITCH,
                "sharing-pair",
                PROMPTS,
                APPROVALS,
                TERMINAL,
                LINK,
                "sharing-stop",
            ] {
                let b = ui.node(key).unwrap().bounds;
                assert!(b.height >= 30., "{key} {b:?}");
                assert!(b.y + b.height <= dialog.y + dialog.height);
            }
            assert!(ui.input(LINK, Input::Activate));
            assert_eq!(ui.take_focus(), Some(BACK));
            for key in [WARNING, BACK, CONFIRM] {
                let b = ui.node(key).unwrap().bounds;
                assert!(b.height >= 30. && b.width >= 110., "{key} {b:?}");
                assert!(b.y + b.height <= dialog.y + dialog.height);
                assert!(b.x + b.width <= dialog.x + dialog.width);
            }
            assert!(ui.input(BACK, Input::Activate));
            assert_eq!(ui.take_focus(), Some(LINK));
        }
        assert!(ui.model().sent.is_empty());
    }
}
