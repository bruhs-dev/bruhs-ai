use super::*;

impl Sidebar {
    pub(super) fn calendar_sources(&self, panel: bool) -> Vec<View<Action>> {
        let a = &self.dock.agenda;
        let mut body = Vec::new();
        body.push(if panel {
            style::heading("calendar-sources", "Calendars")
        } else {
            style::section("calendar-sources", "Calendars", 9, 32)
        });
        let palette = appearance::prose().palette;
        body.push(
            row([
                column([
                    spacer(),
                    spacer()
                        .width(8)
                        .height(8)
                        .background(peel::Rgb::from_hex(palette.accent[3]))
                        .corner_radius(4),
                    spacer(),
                ])
                .gap(0)
                .width(8),
                column([
                    spacer().height(3),
                    label("calendar-local", "On this device").control_style(ControlStyle {
                        text: peel::TextStyle {
                            foreground: Some(peel::Rgb::from_hex(palette.text[2])),
                            ..appearance::theme().body
                        },
                        ..Default::default()
                    }),
                ])
                .gap(0),
                column([
                    spacer().height(4),
                    label("calendar-local-count", a.events.len().to_string()).control_style(
                        ControlStyle {
                            trailing: true,
                            text: peel::TextStyle {
                                size: 11,
                                ..appearance::small_label()
                            },
                            ..Default::default()
                        },
                    ),
                ])
                .gap(0)
                .width(42),
            ])
            .gap(6)
            .padding_xy(7, 0)
            .height(22),
        );
        body.push(self.dock.inbox.rail());
        if let Some(issue) = self.dock.inbox.issue() {
            body.push(crate::dock::inbox::message("calendar-sync-issue", issue).height(56));
        }
        if !self.dock.inbox.has_calendars() && !a.provider.is_empty() {
            body.push(
                label(
                    "calendar-cached",
                    format!("Google Calendar: {}", a.provider.len()),
                )
                .height(24),
            );
        }

        body
    }

    pub(super) fn calendar_panel(&self, bounds: Rect, height: f64) -> View<Action> {
        let a = &self.dock.agenda;
        if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            if let Some(review) = self.conflict_view() {
                a.rail.full(a, None, Some(review))
            } else {
                a.rail.view(a, height)
            }
        } else {
            a.rail.full(
                a,
                Some((a.mini_month(), self.calendar_sources(true))),
                self.conflict_view(),
            )
        }
    }
}
