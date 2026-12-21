use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{Rgb, TextStyle};

fn when(start: DateTime, end: DateTime, all_day: bool) -> String {
    if all_day {
        let last = end - Span::seconds(1);
        let first = start.format("%a, %b %-d");
        return if start.date() == last.date() {
            format!("{first}, all day")
        } else {
            format!("{first} to {}, all day", last.format("%a, %b %-d"))
        };
    }
    let fmt = bruhs_ui::clock_format::pattern();
    if start.date() == end.date() {
        format!(
            "{}, {} – {}",
            start.format("%a, %b %-d"),
            start.format(fmt),
            end.format(fmt)
        )
    } else {
        format!(
            "{} to {}",
            start.format("%a, %b %-d %H:%M"),
            end.format("%a, %b %-d %H:%M")
        )
    }
}

fn text(key: Key, s: &str, size: u16, shade: usize, width: u16) -> View<Action> {
    let palette = appearance::prose().palette;
    let line = size * 3 / 2;
    let lines = s.lines().fold(0u16, |sum, part| {
        sum.saturating_add(style::lines(part, width, size))
    });
    label(key, s)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(palette.text[shade])),
                font: if size == 14 {
                    appearance::medium()
                } else {
                    appearance::theme().body.font
                },
                size,
                ..appearance::theme().body
            },
            wrap_label: true,
            line_height: Some(f64::from(line)),
            ..Default::default()
        })
        .height(lines.clamp(1, 8) * line)
}

pub(in crate::dock::agenda) fn color(token: Option<&str>) -> Rgb {
    let p = appearance::prose().palette;
    match token {
        Some("persimmon") => Rgb::from_hex(p.accent[3]),
        Some("blueberry") => appearance::fruit(0x6faeed, 0x3a7fcb),
        Some("pandan") => appearance::fruit(0x7fcc6e, 0x3f9931),
        Some("lychee") => appearance::fruit(0xf77c72, 0xdf3f37),
        Some("durian") => appearance::fruit(0xe8b447, 0xcd8e0d),
        Some("mangosteen") => appearance::fruit(0xb894dc, 0x8a5fb5),
        Some("dragonfruit") => appearance::fruit(0xf581bb, 0xd04388),
        _ => Rgb::from_hex(p.text[4]),
    }
}

impl Preview {
    fn actions(&self, a: &Agenda, can_open: bool) -> View<Action> {
        let p = appearance::prose().palette;
        let cmd = |change| edit(Edit::Card(a.editor_id, change));
        let soft = |key, title: &str, name: &str, action, ink: Rgb| {
            button(key, title, cmd(action))
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(ink),
                        size: 12,
                        ..appearance::small_action()
                    },
                    accessibility_label: Some(name.to_owned()),
                    centered: true,
                    ..Default::default()
                })
                .background(appearance::overlay(appearance::theme().surface, ink, 12))
                .corner_radius(7)
                .width(style::small_width(title))
                .height(28)
        };
        let mut buttons = Vec::new();
        if self.provider {
            let details = style::small_button(
                self.primary(),
                "Details",
                cmd(Command::Details),
                style::Kind::Outline,
                true,
            );
            if can_open && self.provider_link().is_some() {
                let link = style::small_button(
                    "calendar-card-provider-link",
                    "Open in Google Calendar",
                    cmd(Command::Visit),
                    style::Kind::Ghost,
                    !self.opening,
                );
                return column([
                    row([details, spacer()]).height(28),
                    row([link, spacer()]).height(28),
                ])
                .gap(6)
                .padding_xy(12, 8)
                .height(78);
            }
            buttons.extend([details, spacer()]);
        } else {
            buttons.push(soft(
                self.primary(),
                "Edit",
                "Edit event",
                Command::Details,
                Rgb::from_hex(p.accent[2]),
            ));
            if self.task.is_some() {
                buttons.push(
                    style::small_button(
                        "calendar-card-open-task",
                        "Open task",
                        cmd(Command::Task),
                        style::Kind::Ghost,
                        true,
                    )
                    .width(style::small_width("Open task")),
                );
            }
            buttons.push(spacer());
            buttons.push(soft(
                "calendar-card-delete",
                "Delete",
                "Delete",
                Command::Delete,
                appearance::fruit(0xf77c72, 0xdf3f37),
            ));
        }
        row(buttons).gap(6).padding_xy(12, 8).height(44)
    }

    pub(in crate::dock::agenda) fn dialog(
        &self,
        a: &Agenda,
        bounds: Rect,
        can_open: bool,
    ) -> Dialog<Action> {
        let event = &self.event;
        let (start, end) = times(event).expect("validated event");
        let source = if self.provider {
            "Google Calendar, read only"
        } else if self.task.is_some() {
            "Focus block"
        } else {
            "On this device"
        };
        let width = (bounds.width - 16.).clamp(0., 288.);
        let inner = (width - 39.).max(1.).to_u16_saturating();
        let mut fields = vec![
            text("calendar-card-title", &event.title, 14, 0, inner),
            text(
                "calendar-card-when",
                &when(start, end, event.all_day),
                12,
                2,
                inner,
            ),
            text("calendar-card-source", source, 12, 4, inner),
        ];
        if let Some(notes) = event
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let preview = notes.lines().take(4).collect::<Vec<_>>().join("\n");
            let notes = text("calendar-card-notes", &preview, 12, 3, inner);
            let height = notes.natural_height().to_u16_saturating() + 4;
            fields.push(column([spacer().height(4), notes]).gap(0).height(height));
        }
        if let Some(error) = a.error {
            fields.push(text("calendar-card-error", error, 12, 2, inner));
        }
        let fields = column(fields).gap(4);
        let height = fields.natural_height() + 24.;
        let mut info = row([
            spacer()
                .width(3)
                .background(color(event.color.as_deref()))
                .corner_radius(2),
            fields,
        ])
        .gap(10)
        .padding(12);
        let actions = self.actions(a, can_open);

        let card_height = height + actions.natural_height() + 3.;
        if card_height + 16. > bounds.height {
            info = info
                .scroll_y("calendar-card-scroll", height.to_u16_saturating())
                .scroll_label("Event preview");
        }
        let mut area =
            self.anchor
                .unwrap_or_default()
                .popover_below(bounds, (width, card_height), 8., 8.);
        if let Some(rect) = self.anchor {
            let day = a.mode == Mode::Day;
            let x = if day {
                rect.x + rect.width - area.width - 8.
            } else if start.date().weekday().num_days_from_sunday() < 4 {
                rect.x + rect.width + 8.
            } else {
                rect.x - area.width - 8.
            };
            area.x = x.clamp(8., (bounds.width - area.width - 8.).max(8.));
            area.y = (rect.y + if day { 8. } else { 0. })
                .clamp(8., (bounds.height - area.height - 8.).max(8.));
        }
        if self.anchor.is_none() {
            area.x = (bounds.width - area.width) * 0.5;
            area.y = (bounds.height - area.height) * 0.5;
        }
        let separator = Rgb::from_hex(appearance::prose().palette.surface[2]);
        Dialog {
            bounds: area,
            body: column([
                column([info, spacer().height(1).background(separator), actions])
                    .gap(0)
                    .background(appearance::theme().surface)
                    .corner_radius(7),
            ])
            .padding(1)
            .background(Rgb::from_hex(appearance::prose().palette.surface[3]))
            .corner_radius(8),
            dismiss: edit(Edit::Cancel),
        }
    }
}
