use super::*;
use bruhs_models::{finance_copy, health_copy};
use bruhs_ui::controls::ButtonStyle;
use peel::TextStyle;

pub(super) fn card(content: View<Action>) -> View<Action> {
    let theme = appearance::theme();
    column([content.background(theme.surface).corner_radius(5)])
        .padding(1)
        .background(appearance::card_ring(theme.surface))
        .corner_radius(6)
}

fn metric(key: Key, value_key: Key, name: &str, value: &str) -> View<Action> {
    let theme = appearance::theme();
    card(
        column([
            label(key, name).height(18).control_style(ControlStyle {
                text: TextStyle {
                    size: 12,
                    ..theme.secondary
                },
                ..Default::default()
            }),
            label(value_key, value).control_style(ControlStyle {
                accessibility_label: Some(format!("{name}, {value}")),
                text: TextStyle {
                    size: 18,
                    ..theme.body
                },
                truncate_tail: true,
                ..Default::default()
            }),
        ])
        .gap(4)
        .padding(12),
    )
}

impl Life {
    fn privacy_toggle(&self, key: Key, title: &str, change: Change, on: bool) -> View<Action> {
        let controls = appearance::controls();
        controls
            .small_button(
                key,
                title,
                None,
                edit(Command::Save(self.binding.clone(), change)),
                if on {
                    ButtonStyle::Soft
                } else {
                    ButtonStyle::Outline
                },
                appearance::theme().surface,
            )
            .toggled(on)
            .button_binding(&self.binding)
            .height(32)
    }

    pub(super) fn overview(&self, data: &LifeContext, writable: bool) -> View<Action> {
        let finance = self.kind.finance();
        let titles = if finance {
            [
                "Manual net worth",
                "Spend, trailing 30 days",
                "Expected monthly income",
            ]
        } else {
            ["Workouts logged", "Latest recovery", "Active habits"]
        };
        let values = self.metrics.as_ref().expect("loaded Life summary");
        let keys = [
            ("life-metric-1", "life-value-1"),
            ("life-metric-2", "life-value-2"),
            ("life-metric-3", "life-value-3"),
        ];
        let metrics = row(keys
            .into_iter()
            .zip(titles)
            .zip(values)
            .map(|(((key, value_key), name), value)| metric(key, value_key, name, value)))
        .gap(12)
        .height(74);
        let (name, note, access) = if finance {
            (
                "Finance privacy",
                finance_copy::PRIVACY_NOTE,
                data.finance.privacy.allow_agent_context,
            )
        } else {
            (
                "Health privacy",
                health_copy::PRIVACY_NOTE,
                data.health.privacy.allow_agent_context,
            )
        };
        let mut privacy = vec![column([
            label("life-privacy-title", name)
                .height(18)
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    ..Default::default()
                }),
            label("life-privacy-note", note).control_style(ControlStyle {
                text: appearance::small_label(),
                wrap_label: true,
                ..Default::default()
            }),
        ])
        .height(56)
        .gap(2)];
        if writable {
            privacy.push(self.privacy_toggle(
                "life-access",
                if access {
                    "Agent access on"
                } else {
                    "Agent access off"
                },
                Change::Access,
                access,
            ));
            if finance {
                let exact = access && data.finance.privacy.reveal_exact_amounts_to_agent;
                privacy.push(
                    self.privacy_toggle(
                        "life-amounts",
                        if exact {
                            "Exact amounts shared"
                        } else {
                            "Amounts redacted"
                        },
                        Change::Amounts,
                        exact,
                    )
                    .enabled(access),
                );
            }
        }
        let mut parts = Vec::new();
        if finance {
            parts.push(
                label("life-usd-note", finance_copy::USD_NOTE)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(36),
            );
        }
        parts.push(metrics);
        parts.push(card(row(privacy).center_items().padding_xy(12, 6).gap(8)).height(70));
        column(parts)
            .gap(12)
            .height(if finance { 204 } else { 156 })
    }
}
