use super::*;
use peel::{document, editor, input, Rgb, TextBuffer, TextStyle};

fn section(key: Key, name: &str, body: View<Action>, height: u16) -> View<Action> {
    column([style::heading(key, name), body.height(height)])
        .gap(5)
        .height(height + 23)
}

fn field_fill() -> Rgb {
    appearance::overlay(
        appearance::controls().modal_surface(),
        Rgb::from_hex(appearance::prose().palette.text[0]),
        5,
    )
}

fn field() -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            font: appearance::prose().code,
            size: 14,
            ..appearance::theme().body
        },
        text_padding: Some((9, 6)),
        fill: Some(field_fill()),
        radius: 7,
        ..Default::default()
    }
}

fn colors(current: &str) -> View<Action> {
    let choices = cal::EVENT_COLOR_OPTIONS;
    let mut selected = 0;
    let items = choices.iter().zip(0..).map(|(&(id, name), index)| {
        let mut item = Item::new(index, name);
        item.status = Some(card::color(Some(id)));
        if id == current {
            selected = index;
        }
        item
    });
    let rows = Rows::new(items)
        .expect("unique color keys")
        .with_cells(30, |item, theme| {
            row([
                spacer()
                    .width(9)
                    .height(9)
                    .corner_radius(5)
                    .background(item.status.unwrap_or(theme.selection)),
                label("event-color-name", item.label.as_ref())
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        ..Default::default()
                    })
                    .height(18),
            ])
            .center_items()
            .padding_xy(8, 0)
            .gap(8)
        });
    list_box("event-color-options", "Event color", rows, |id| {
        let token = cal::EVENT_COLOR_OPTIONS[usize::try_from(id).expect("color index")].0;
        edit(Edit::Color(token))
    })
    .initial_selection(selected)
    .height(224)
}

impl EventForm {
    fn inputs(&self, wide: bool, owner: u64) -> Vec<View<Action>> {
        let title = input(
            "agenda-title",
            "What's happening?",
            &self.event.title,
            |s| edit(Edit::Title(s)),
        )
        .enabled(!self.read_only)
        .control_style(ControlStyle {
            accessibility_label: Some("Event title".into()),
            ..field()
        });
        let mut fields = vec![section("event-title-label", "Title", title, 38)];
        let time = |key, name: &'static str, value: &str| {
            let endpoint = if key == "event-start" {
                picker::Endpoint::Start
            } else {
                picker::Endpoint::End
            };
            let field = input(
                key,
                "YYYY-MM-DDTHH:MM",
                value,
                if key == "event-start" {
                    |s| edit(Edit::Start(s))
                } else {
                    |s| edit(Edit::End(s))
                },
            )
            .enabled(!self.read_only)
            .control_style(ControlStyle {
                accessibility_label: Some(name.into()),
                ..field()
            });
            endpoint.field(
                field,
                owner,
                self.picker_open(endpoint),
                value,
                !self.read_only,
            )
        };
        let start = section(
            "event-from",
            "Start",
            time("event-start", "Start", &self.start),
            36,
        );
        let end = section("event-to", "End", time("event-end", "End", &self.end), 36);
        if self.event.all_day {
            fields.push(start);
        } else if wide {
            fields.push(row([start, end]).gap(12).height(59));
        } else {
            fields.extend([start, end]);
        }
        if let Some(picker) = self.picker.as_ref() {
            fields.push(picker.panel(owner, self));
        }
        let token = self.event.color.as_deref().unwrap_or("persimmon");
        let color = cal::EVENT_COLOR_OPTIONS
            .iter()
            .find(|&&(id, _)| id == token)
            .map_or("Calendar color", |&(_, name)| name);
        let select = button(
            "event-color-select",
            format!("   {color}   ⌄"),
            edit(Edit::Colors),
        )
        .enabled(!self.read_only)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            leading: true,
            text_padding: Some((8, 0)),
            accessibility_label: Some(format!("Event color, {color}")),
            ..Default::default()
        })
        .background(field_fill())
        .corner_radius(7);
        let dot = row([
            spacer().width(10),
            spacer()
                .width(9)
                .height(9)
                .background(card::color(Some(token)))
                .corner_radius(5),
            spacer(),
        ])
        .gap(0)
        .center_items();
        let select = section("event-color-label", "Color", peel::overlay(select, dot), 36);
        let day = button(
            "event-all-day",
            if self.event.all_day {
                "☑ All day"
            } else {
                "☐ All day"
            },
            edit(Edit::AllDay),
        )
        .checked(self.event.all_day)
        .enabled(!self.read_only)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            leading: true,
            accessibility_label: Some("All day".into()),
            ..Default::default()
        });
        fields.push(row([day.width(95), spacer()]).height(26));
        fields.push(select);
        if self.colors {
            fields.push(colors(token));
        }
        let notes = if self.read_only {
            let mut text = TextBuffer::default();
            text.push(self.event.notes.as_deref().unwrap_or_default());
            document("agenda-details", "Invitation notes", text.snapshot())
        } else {
            editor(
                "agenda-body",
                "Add details (optional)",
                owner,
                self.event.notes.as_deref().unwrap_or_default(),
                |s| edit(Edit::Body(s)),
            )
            .control_style(ControlStyle {
                accessibility_label: Some("Event notes".into()),
                ..field()
            })
        };
        fields.push(section("event-notes-label", "Notes", notes, 76));
        fields
    }

    pub(super) fn event_dialog(
        &self,
        a: &Agenda,
        sidebar: &Sidebar,
        bounds: Rect,
    ) -> Dialog<Action> {
        let has_task = self
            .card
            .as_ref()
            .is_some_and(|source| source.task.is_some());
        let width = (bounds.width - 24.).clamp(0., if has_task { 510. } else { 448. });
        let height = (bounds.height - 24.).clamp(
            0.,
            if self.picker.is_some() {
                828.
            } else if self.colors {
                716.
            } else {
                492.
            },
        );
        let title = if self.read_only {
            "Google event (read only)"
        } else if self.existing {
            "Edit event"
        } else {
            "New event"
        };
        let close = edit(Edit::Cancel);
        let mut body = vec![row([
            label("agenda-heading", title).control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    size: 13,
                    foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                    ..appearance::theme().body
                },
                ..Default::default()
            }),
            button("event-close", "×", close.clone())
                .control_style(ControlStyle {
                    accessibility_label: Some("Close event dialog".into()),
                    ..Default::default()
                })
                .width(30),
        ])
        .height(32)];
        body.push(
            column(self.inputs(width >= 420., a.editor_id))
                .gap(12)
                .scroll_y_fit("event-scroll")
                .scroll_label("Event details"),
        );
        if let Some(err) = a.error {
            body.push(
                label("agenda-error", err)
                    .alert("event-alert", err)
                    .height(36),
            );
        }
        let mut links = Vec::new();
        let mut actions = Vec::new();
        let change = |cmd| edit(Edit::Card(a.editor_id, cmd));
        if let Some(source) = self.card.as_deref() {
            let changed = !source.current(a) || !self.unchanged();
            if self.read_only && source.provider_link().is_some() && sidebar.panel.service.is_some()
            {
                links.push(
                    style::small_button(
                        "event-provider-link",
                        "Open in Google Calendar",
                        change(card::Command::Visit),
                        style::Kind::Ghost,
                        !source.opening && !changed,
                    )
                    .width(213),
                );
            }
            if !self.read_only && source.task.is_some() {
                links.push(
                    style::small_button(
                        "event-open-task",
                        "Open task",
                        change(card::Command::Task),
                        style::Kind::Ghost,
                        !changed && !self.colors && self.picker.is_none(),
                    )
                    .width(91),
                );
            }
            if !self.read_only {
                if let Some(record) = sidebar.event_recorder(a.editor_id) {
                    links.push(record);
                }
            }
        }
        if self.existing && !self.read_only {
            actions.push(
                button("agenda-delete", "Delete", edit(Edit::Delete))
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(appearance::fruit(0xf77c72, 0xdf3f37)),
                            ..appearance::small_action()
                        },
                        ..Default::default()
                    })
                    .width(65),
            );
        }
        actions.extend([
            spacer(),
            style::small_button(
                "agenda-cancel",
                if self.read_only { "Close" } else { "Cancel" },
                close.clone(),
                style::Kind::Ghost,
                true,
            )
            .width(70),
        ]);
        if !self.read_only {
            actions.push(
                button(
                    "agenda-save",
                    if self.existing { "Save" } else { "Create" },
                    edit(Edit::Save),
                )
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 13,
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.surface[0])),
                        ..appearance::small_action()
                    },
                    ..Default::default()
                })
                .background(Rgb::from_hex(appearance::prose().palette.accent[4]))
                .corner_radius(7)
                .width(78),
            );
        }
        if !links.is_empty() && width < if links.len() > 1 { 500. } else { 404. } {
            links.push(spacer());
            body.push(row(links).gap(4).height(31));
        } else {
            links.append(&mut actions);
            actions = links;
        }
        body.push(row(actions).gap(5).height(34));
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: appearance::controls().modal_panel(column(body).gap(12).padding(15), None),
            dismiss: close,
        }
    }
}
