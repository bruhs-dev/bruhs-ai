use super::*;
impl Agenda {
    pub(super) fn month(&self, native: Option<(f64, f64)>) -> View<Action> {
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let line = appearance::overlay(theme.window, peel::Rgb::from_hex(palette.surface[2]), 30);
        let (first, _) = self.range();
        let today = cal::now().date();
        let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].map(|name| {
            column([
                spacer().height(9),
                label(name, name).control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::medium(),
                        size: 13,
                        foreground: Some(peel::Rgb::from_hex(palette.text[3])),
                        ..theme.body
                    },
                    centered: true,
                    ..Default::default()
                }),
            ])
            .gap(0)
        });
        let weeks = if let Some((height, width)) = native {
            self.month_weeks(height, width, WEEKS)
        } else {
            let mut weeks = Vec::new();
            for (week, &week_key) in WEEKS.iter().enumerate() {
                weeks.push(
                    row((0..7).map(|i| {
                        let index = week * 7 + i;
                        let day = first + Span::days(i64::try_from(index).expect("calendar index"));
                        let count = self.counts[index];
                        let title = if count == 0 {
                            day.day().to_string()
                        } else {
                            format!("{} ({count})", day.day())
                        };
                        let highlight = day == today;
                        let color = if highlight {
                            palette.surface[0]
                        } else if day.month() == self.anchor.month() {
                            palette.text[2]
                        } else {
                            palette.text[4]
                        };
                        let chars = u16::try_from(title.chars().count()).unwrap_or(8);
                        let cell = button(DAYS[index], title, edit(Edit::Date(day))).control_style(
                            ControlStyle {
                                text: peel::TextStyle {
                                    font: appearance::medium(),
                                    size: 13,
                                    foreground: Some(peel::Rgb::from_hex(color)),
                                    ..theme.body
                                },
                                accessibility_label: Some(format!("{day}, {count} items")),
                                leading: !highlight,
                                ..Default::default()
                            },
                        );
                        let cell = if highlight {
                            cell.background(peel::Rgb::from_hex(palette.accent[4]))
                                .corner_radius(10)
                                .width(if count == 0 { 20 } else { chars * 8 + 8 })
                        } else {
                            cell.width(chars * 8 + 8)
                        };
                        let mut header = vec![cell.height(20), spacer()];
                        if i == 0 {
                            header.push(
                                column([
                                    spacer().height(4),
                                    label(week_key, format!("W{}", cal::calendar_week_number(day)))
                                        .control_style(ControlStyle {
                                            text: peel::TextStyle {
                                                size: 11,
                                                foreground: Some(peel::Rgb::from_hex(
                                                    palette.text[5],
                                                )),
                                                ..appearance::small_label()
                                            },
                                            trailing: true,
                                            ..Default::default()
                                        }),
                                ])
                                .gap(0)
                                .width(30),
                            );
                        }
                        column([row(header).gap(0).height(20), spacer()])
                            .gap(0)
                            .padding_xy(6, 6)
                            .background(theme.window)
                    }))
                    .gap(1),
                );
            }
            weeks
        };
        column([column([
            row(names).gap(1).height(31).background(theme.window),
            spacer().height(1),
            column(weeks).gap(1),
        ])
        .gap(0)
        .background(line)])
        .gap(0)
        .padding_xy(2, 0)
    }
}
