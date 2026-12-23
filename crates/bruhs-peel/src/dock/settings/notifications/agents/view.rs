use super::*;
use crate::dock::settings::voice::{heading, TITLE_GAP, TITLE_LINE};

const GAP: u16 = 6;

fn note(key: Key, text: &str) -> View<Action> {
    label(key, text.to_owned())
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            ..Default::default()
        })
        .height(40)
}
fn entry(key: Key, title: &str, value: &str, wide: bool, enabled: bool) -> View<Action> {
    let on_edit: fn(String) -> Action = match key {
        START => |s| dispatch(Event::Text(START, s)),
        END => |s| dispatch(Event::Text(END, s)),
        _ => |s| dispatch(Event::Text(ZONE, s)),
    };
    let field = input(key, title, value, on_edit)
        .height(32)
        .enabled(enabled);
    let caption = label(
        match key {
            START => "agent-start-label",
            END => "agent-end-label",
            _ => "agent-zone-label",
        },
        title.to_owned(),
    )
    .height(20);
    if wide {
        row([caption, field.width(240)]).center_items().height(44)
    } else {
        column([caption, field]).height(62).gap(4)
    }
}
impl State {
    pub(in crate::dock::settings::notifications) fn view(
        &self,
        width: f64,
        available: bool,
    ) -> View<Action> {
        let theme = appearance::theme();
        let fill = Rgb::from_hex(appearance::prose().palette.surface[1]);
        let ink = if theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let control = overlay(fill, ink, 5);
        let mut body = vec![row([
            spacer().width(ROW_INSET - 1),
            column([
                heading(
                    "agent-notifications-title",
                    "Agent notifications",
                    TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                        ..theme.body
                    },
                ),
                spacer(),
            ])
            .gap(0),
        ])
        .exact_height(TITLE_LINE + f64::from(TITLE_GAP - GAP))
        .gap(0)];
        let card = |rows: Vec<View<Action>>| {
            column([column(rows)
                .gap(0)
                .padding_xy(ROW_INSET, 5)
                .background(fill)
                .corner_radius(CARD_RADIUS - 1)])
            .gap(0)
            .padding(1)
            .background(control)
            .corner_radius(CARD_RADIUS)
        };
        if let Some(form) = self.form.as_ref().filter(|_| available) {
            let mut rows = Vec::new();
            for (key, caption, name, on) in [
                (UPDATES, "agent-updates-label", "Updates", form.updates),
                (
                    QUESTIONS,
                    "agent-questions-label",
                    "Questions",
                    form.questions,
                ),
                (QUIET, "agent-hours-label", "Quiet hours", form.quiet),
            ] {
                if !rows.is_empty() {
                    rows.push(spacer().background(overlay(fill, ink, 10)).height(1));
                }
                rows.push(
                    row([
                        label(caption, name).height(20),
                        appearance::controls()
                            .switch(
                                key,
                                name,
                                (on, !self.busy),
                                dispatch(Event::Toggle(key)),
                                fill,
                                control,
                            )
                            .width(SWITCH_WIDTH)
                            .height(SWITCH_WIDTH),
                    ])
                    .center_items()
                    .height(46),
                );
            }
            if form.quiet {
                for (key, title, text) in [
                    (START, "Start", &form.hours.start),
                    (END, "End", &form.hours.end),
                    (ZONE, "Time zone", &form.hours.time_zone),
                ] {
                    rows.push(entry(key, title, text, width >= 390., !self.busy));
                }
            }
            let fields = if width >= 390. { 3 * 44 } else { 3 * 62 };
            let height = 12 + 3 * 46 + 2 + if form.quiet { fields } else { 0 };
            body.push(card(rows).height(height));
            body.push(
                note("agent-notifications-hint", NOTIFICATIONS_NOTE).height(if width >= 496. {
                    24
                } else {
                    44
                }),
            );
            if self.busy {
                body.push(note(
                    STATUS,
                    if self.saving {
                        "Saving agent notifications…"
                    } else {
                        "Loading notification preferences…"
                    },
                ));
            } else if let Some(message) = self.message {
                body.push(note(STATUS, message));
            }
            let dirty = form.dirty();
            let reset = button(RESET, "Discard edits", dispatch(Event::Discard))
                .enabled(dirty && !self.busy);
            let save = button(SAVE, "Save", dispatch(Event::Save))
                .enabled(dirty && !self.busy)
                .control_style(ControlStyle {
                    accessibility_label: Some("Save notification settings".into()),
                    radius: 8,
                    text: TextStyle {
                        font: appearance::medium(),
                        ..theme.body
                    },
                    ..Default::default()
                })
                .background(if dirty && !self.busy {
                    theme.selection
                } else {
                    fill
                })
                .corner_radius(8);
            body.push(if width < 280. {
                column([reset.height(34), save.height(34)]).gap(6)
            } else {
                row([spacer(), reset.width(130), save.width(90)])
                    .gap(8)
                    .height(34)
            });
        } else {
            let loading = available && self.busy;
            let status = if loading {
                label(STATUS, "Loading notification preferences…")
                    .control_style(ControlStyle {
                        text: TextStyle {
                            font: appearance::medium(),
                            foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                            ..theme.body
                        },
                        ..Default::default()
                    })
                    .height(LINE)
            } else {
                note(STATUS, OFFLINE)
            };
            let mut rows = if loading {
                vec![row([spacer().width(0), status]).center_items().height(34)]
            } else {
                vec![status]
            };
            if available && !loading {
                rows.push(button(RETRY, "Retry", dispatch(Event::Retry)).height(32));
            }
            body.push(card(rows).height(match (available, loading) {
                (_, true) => 46,
                (true, false) => 86,
                (false, false) => 52,
            }));
        }
        column(body).gap(GAP)
    }
}
