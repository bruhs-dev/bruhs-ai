use super::*;

pub(super) const LINK: Key = "sharing-lifetime";
pub(super) const BACK: Key = "sharing-lifetime-back";
const CHOICES: [(Key, Lifetime); 4] = [
    ("sharing-lifetime-hour", Lifetime::Hour),
    ("sharing-lifetime-day", Lifetime::Day),
    ("sharing-lifetime-week", Lifetime::Week),
    ("sharing-lifetime-month", Lifetime::Month),
];

pub(super) fn button_for(period: Lifetime, width: f64) -> View<Action> {
    let title = if width < 210. {
        period.label().to_string()
    } else {
        format!("Inactivity · {}", period.label())
    };
    button(LINK, title, change(Change::ReviewLifetime))
}

pub(super) struct Picker {
    pub(super) binding: ButtonBinding,
    pub(super) current: Lifetime,
    warning: peel::TextSnapshot,
}

impl Picker {
    pub(super) fn new(current: Lifetime) -> Self {
        let mut text = peel::TextBuffer::default();
        text.push("New pairings expire after ");
        text.push(current.label());
        text.push(" of inactivity. Each use renews access. Changing this setting leaves existing devices unchanged.");
        Self {
            binding: ButtonBinding::default(),
            current,
            warning: text.snapshot().start_at_top(true),
        }
    }

    pub(super) fn view(&self, status: &Status, width: f64) -> View<Action> {
        let mut content = vec![
            heading("sharing-title", "Inactivity").height(28),
            peel::document(
                "sharing-lifetime-warning",
                "Inactivity for new pairings",
                self.warning.clone(),
            ),
            button(BACK, "Back", change(Change::Keep)).height(32),
        ];
        let [hour, day, week, month] = CHOICES.map(|(key, length)| {
            button(
                key,
                length.label(),
                change(Change::SetLifetime(self.binding.clone(), length)),
            )
            .button_binding(&self.binding)
            .enabled(!status.busy && self.current == status.lifetime)
            .height(32)
        });
        if width < 200. {
            content.extend([hour, day, week, month]);
        } else {
            content.extend([
                row([hour, day]).gap(6).height(32),
                row([week, month]).gap(6).height(32),
            ]);
        }
        column(content).gap(6)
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

    fn binding(ui: &Session<Host>, key: Key) -> ButtonBinding {
        ui.node(key)
            .unwrap()
            .control
            .button_binding()
            .unwrap()
            .clone()
    }

    #[test]
    fn sharing_lifetime_picker_is_explicit_and_invalidates_old_grants() {
        let mut ui = page(running());
        assert!(ui.node(LINK).unwrap().control.name().contains("30 days"));
        assert!(ui.input(PROMPTS, Input::Activate));
        let stale_prompt = binding(&ui, CONFIRM);
        assert!(ui.dismiss_dialog());
        let read = binding(&ui, "sharing-pair");
        assert!(ui.input(LINK, Input::Activate));
        assert_eq!(ui.take_focus(), Some(BACK));
        assert!(ui.node("sharing-pair").is_none());
        let stale = binding(&ui, CHOICES[0].0);
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(LINK));
        assert!(ui.input(LINK, Input::Activate));
        assert!(ui.input(BACK, Input::Activate));
        assert_eq!(ui.take_focus(), Some(LINK));
        assert!(ui.model().sent.is_empty());
        for (key, period) in CHOICES {
            assert!(ui.input(LINK, Input::Activate));
            ui.dispatch(change(Change::SetLifetime(stale.clone(), Lifetime::Month)));
            ui.dispatch(change(Change::Send(Command::SetLifetime(period))));
            ui.dispatch(change(Change::ConfirmPrompts(stale_prompt.clone())));
            let initial = binding(&ui, key);
            assert!(ui.input(key, Input::Activate));
            assert_eq!(ui.take_focus(), Some(LINK));
            ui.dispatch(change(Change::SetLifetime(initial, Lifetime::Month)));
            ui.dispatch(change(Change::Read(read.clone(), Lifetime::Month)));
            assert!(ui
                .node(LINK)
                .unwrap()
                .control
                .name()
                .contains(period.label()));
            let hint = ui.node("sharing-description").unwrap().control.name();
            assert!(hint.contains(period.label()) && hint.contains("Each use renews access"));
        }
        assert!(ui.input("sharing-pair", Input::Activate));
        assert!(matches!(
            ui.model().sent.as_slice(),
            [
                Command::SetLifetime(Lifetime::Hour),
                Command::SetLifetime(Lifetime::Day),
                Command::SetLifetime(Lifetime::Week),
                Command::SetLifetime(Lifetime::Month),
                Command::Pair
            ]
        ));
    }

    #[test]
    fn sharing_lifetime_survives_narrow_layout_and_each_grant_review() {
        let mut ui = page(Status {
            remote: true,
            ..running()
        });
        for (width, height) in [(315., 480.), (420., 480.), (650., 480.), (1100., 800.)] {
            ui.resize(width, height);
            assert!(ui.node(LINK).unwrap().bounds.height >= 30.);
            assert!(ui.input(LINK, Input::Activate));
            let dialog = ui.dialog_bounds().unwrap();
            for key in [BACK, "sharing-lifetime-warning"]
                .into_iter()
                .chain(CHOICES.map(|(key, _)| key))
            {
                let b = ui.node(key).unwrap().bounds;
                assert!(b.height >= 30. && b.width >= 80., "{key} {b:?}");
                assert!(b.y + b.height <= dialog.y + dialog.height);
            }
            assert!(ui.input(BACK, Input::Activate));
        }
        assert!(ui.input(LINK, Input::Activate));
        assert!(ui.input("sharing-lifetime-week", Input::Activate));
        assert!(ui.input(PROMPTS, Input::Activate));
        assert!(ui
            .node("sharing-prompts-warning")
            .unwrap()
            .control
            .name()
            .contains("Each use renews access for 7 days"));
        assert!(ui.dismiss_dialog());
        for (key, toggle, warning) in [
            (TERMINAL, terminal::TOGGLE, "sharing-terminal-warning"),
            (APPROVALS, approvals::TOGGLE, "sharing-approvals-warning"),
        ] {
            assert!(ui.input(key, Input::Activate));
            for _ in 0..2 {
                let Control::Document { text, .. } = &ui.node(warning).unwrap().control else {
                    panic!()
                };
                assert!(text.text().contains("Each use renews access for 7 days"));
                assert!(ui.input(toggle, Input::Activate));
            }
            assert!(ui.dismiss_dialog());
        }
        assert!(matches!(
            ui.model().sent.as_slice(),
            [Command::SetLifetime(Lifetime::Week)]
        ));
    }

    #[test]
    fn sharing_lifetime_cannot_change_an_offer_or_an_inactive_host() {
        for unavailable in [
            Status {
                running: false,
                ..running()
            },
            Status {
                busy: true,
                ..running()
            },
            Status {
                offering: true,
                ..running()
            },
        ] {
            let mut ui = page(unavailable);
            assert!(ui.node(LINK).is_none());
            ui.dispatch(change(Change::ReviewLifetime));
            ui.dispatch(change(Change::Send(Command::SetLifetime(Lifetime::Week))));
            assert!(ui.node(BACK).is_none());
            assert!(ui.model().sent.is_empty());
        }
    }
}
