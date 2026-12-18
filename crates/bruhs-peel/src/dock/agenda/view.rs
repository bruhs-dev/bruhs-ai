use super::*;
use peel::{document, editor, input, TextBuffer};

const DOCK_MIN: f64 = 960.;
const WEEKS: [Key; 6] = ["week-0", "week-1", "week-2", "week-3", "week-4", "week-5"];

pub(super) fn week_number(key: Key, date: Date) -> View<Action> {
    let n = cal::calendar_week_number(date);
    label(key, format!("W{n}"))
        .control_style(ControlStyle {
            text: peel::TextStyle {
                size: 11,
                foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[5])),
                ..appearance::small_label()
            },
            trailing: true,
            ..Default::default()
        })
        .width(26)
}

macro_rules! days {
    ($($n:literal),*) => {
        const DAYS:[Key;42]=[$(concat!("calendar-cell-",$n)),*];
        const MINI:[Key;42]=[$(concat!("mini-cell-",$n)),*];
    }
}
days!(
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
    26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41
);

fn centered(key: Key, text: impl Into<peel::Caption>) -> View<Action> {
    label(key, text).control_style(ControlStyle {
        text: appearance::small_action(),
        centered: true,
        ..Default::default()
    })
}

fn page_title(key: Key, text: &str, color: u32, name: Option<String>) -> View<Action> {
    let chars = u16::try_from(text.chars().count()).unwrap_or(u16::MAX / 10);
    column([
        spacer().height(7),
        label(key, text).control_style(ControlStyle {
            text: peel::TextStyle {
                font: appearance::prose().heading,
                size: 15,
                foreground: Some(peel::Rgb::from_hex(color)),
                ..appearance::theme().body
            },
            accessibility_label: name,
            ..Default::default()
        }),
    ])
    .gap(0)
    .width((chars * 75).div_ceil(8))
}

fn tabs(meetings: bool) -> View<Action> {
    appearance::controls().segmented(
        "agenda-pages",
        appearance::theme().surface,
        [
            (
                "agenda-calendar",
                "Calendar",
                edit(Edit::Calendar),
                !meetings,
            ),
            (
                "agenda-meetings",
                "Meetings",
                edit(Edit::Meetings),
                meetings,
            ),
        ],
    )
}

fn tab(key: Key, title: &str, event: Edit, active: bool) -> View<Action> {
    let theme = appearance::theme();
    let control = button(key, title, edit(event)).control_style(ControlStyle {
        text: peel::TextStyle {
            foreground: if active {
                theme.body.foreground
            } else {
                theme.secondary.foreground
            },
            ..appearance::small_action()
        },
        ..Default::default()
    });
    if active {
        control
            .background(peel::Rgb::from_hex(appearance::prose().palette.surface[4]))
            .corner_radius(6)
    } else {
        control
    }
}

impl Agenda {
    fn range_title(&self) -> String {
        let (first, _) = self.range();
        match self.mode {
            Mode::Month => self.anchor.format("%B %Y").to_string(),
            Mode::Week => format!(
                "{} – {}",
                first.format("%b %d"),
                (first + Span::days(6)).format("%b %d, %Y")
            ),
            Mode::Day => self.anchor.format("%b %d, %Y").to_string(),
        }
    }

    fn month(&self) -> View<Action> {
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
                                            foreground: Some(peel::Rgb::from_hex(palette.text[5])),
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

    fn grid(&self, expand: bool, width: f64) -> View<Action> {
        if expand {
            return self.month();
        }
        let shown = self.anchor;
        let (first, len) = self.range();
        let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let mut body = vec![row(names.map(|name| centered(name, name)))
            .gap(0)
            .height(30)
            .center_items()];
        let theme = appearance::theme();
        let today = cal::now().date();
        for (week, &week_key) in WEEKS
            .iter()
            .take(usize::try_from(len / 7).expect("week count"))
            .enumerate()
        {
            let days = row((0..7).map(|i| {
                let index = week * 7 + i;
                let day = first + Span::days(i64::try_from(index).expect("calendar index"));
                let key = DAYS[index];
                let count = self.counts[index];
                let title = if count == 0 {
                    day.day().to_string()
                } else {
                    format!("{} ({count})", day.day())
                };
                let highlight = day == today;
                let mut cell =
                    button(key, title, edit(Edit::Date(day))).control_style(ControlStyle {
                        text: if highlight {
                            peel::TextStyle {
                                foreground: Some(theme.window),
                                ..theme.body
                            }
                        } else if self.mode == Mode::Month && day.month() != shown.month() {
                            appearance::small_action()
                        } else {
                            theme.body
                        },
                        accessibility_label: Some(format!("{day}, {count} items")),
                        ..Default::default()
                    });
                if highlight {
                    cell = cell
                        .background(peel::Rgb::from_hex(appearance::prose().palette.accent[4]))
                        .corner_radius(10);
                }
                let show_number = i == 0 && self.mode == Mode::Month;
                if expand {
                    let day_width = if count == 0 { 24 } else { 44 };
                    let mut header = vec![cell.width(day_width), spacer()];
                    let mut stack = Vec::new();
                    if show_number {
                        let number = week_number(week_key, day);
                        if width >= 7. * f64::from(day_width + 38) {
                            header.push(number);
                        } else {
                            stack.push(row([spacer(), number]).gap(0).height(16));
                        }
                    }
                    stack.insert(0, row(header).gap(0).height(22).center_items());
                    stack.push(spacer());
                    column(stack).padding(5).gap(0).background(theme.window)
                } else if show_number && width >= 540. {
                    row([cell, week_number(week_key, day)])
                        .gap(0)
                        .center_items()
                } else {
                    cell
                }
            }))
            .gap(if expand { 1 } else { 2 });
            body.push(if expand { days } else { days.height(32) });
        }
        let grid = column(body).gap(if expand { 1 } else { 2 });
        if expand {
            grid.background(appearance::theme().surface)
        } else {
            grid.height(236)
        }
    }

    fn mini_month(&self) -> View<Action> {
        let shown = self.browsing.unwrap_or(self.anchor);
        let palette = appearance::prose().palette;
        let step = |key, name: &str, icon, delta| {
            let glyph = if delta < 0 { "‹" } else { "›" };
            button(
                key,
                if cfg!(target_os = "macos") {
                    name
                } else {
                    glyph
                },
                edit(Edit::Browse(delta)),
            )
            .icon(appearance::icon(icon, "").bytes)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(palette.text[2])),
                    ..appearance::small_action()
                },
                svg_size: Some(14),
                accessibility_label: Some(name.into()),
                ..Default::default()
            })
            .width(28)
            .height(28)
        };
        let mut body = vec![
            spacer().height(2),
            row([
                step("mini-prev", "Previous month", icons::CHEVRON_LEFT, -1),
                column([
                    spacer().height(6),
                    label("mini-month", shown.format("%B %Y").to_string()).control_style(
                        ControlStyle {
                            text: peel::TextStyle {
                                font: appearance::medium(),
                                size: 14,
                                foreground: Some(peel::Rgb::from_hex(palette.text[0])),
                                ..appearance::theme().body
                            },
                            centered: true,
                            ..Default::default()
                        },
                    ),
                ])
                .gap(0),
                step("mini-next", "Next month", icons::CHEVRON_RIGHT, 1),
            ])
            .gap(0)
            .center_items()
            .height(28),
            spacer().height(10),
            row(["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].map(|name| {
                label(name, name).control_style(ControlStyle {
                    text: appearance::small_action(),
                    centered: true,
                    ..Default::default()
                })
            }))
            .gap(2)
            .height(18),
            spacer().height(2),
        ];
        let first = cal::month_grid_start(shown);
        let mut rows = Vec::new();
        for week in 0..6 {
            let start = first + Span::days(i64::try_from(week * 7).expect("week start"));
            if week > 0 && start.month() != shown.month() {
                break;
            }
            rows.push(
                row((0..7).map(|i| {
                    let index = week * 7 + i;
                    let day = first + Span::days(i64::try_from(index).expect("calendar index"));
                    if day.month() != shown.month() {
                        return spacer();
                    }
                    let chosen = day == self.anchor;
                    let cell = button(MINI[index], day.day().to_string(), edit(Edit::Pick(day)))
                        .control_style(ControlStyle {
                            text: peel::TextStyle {
                                font: appearance::medium(),
                                size: 14,
                                foreground: Some(peel::Rgb::from_hex(if chosen {
                                    palette.surface[0]
                                } else {
                                    palette.text[1]
                                })),
                                ..appearance::theme().body
                            },
                            accessibility_label: Some(day.to_string()),
                            ..Default::default()
                        })
                        .width(28)
                        .height(28);
                    let cell = if chosen {
                        cell.background(peel::Rgb::from_hex(palette.accent[4]))
                            .corner_radius(4)
                    } else {
                        cell
                    };
                    row([spacer(), cell, spacer()]).gap(0)
                }))
                .gap(2)
                .height(28),
            );
        }
        let weeks = u16::try_from(rows.len()).expect("at most six weeks");
        body.push(column(rows).gap(2));
        body.push(spacer().height(6));
        column(body)
            .gap(0)
            .padding_xy(2, 0)
            .height(60 + weeks * 30 - 2 + 6)
    }

    fn wide_header(
        &self,
        toggle: View<Action>,
        docked: bool,
        can_plan: bool,
        width: f64,
    ) -> View<Action> {
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let title = self.range_title();
        let (head, year) = match title.rsplit_once(' ') {
            Some((head, year)) if year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()) => {
                (head.trim_end_matches(','), Some(year))
            }
            _ => (title.as_str(), None),
        };
        let heading = |key, text: &str, color: u32| {
            page_title(
                key,
                text,
                color,
                (key == "agenda-heading-page" && year.is_none()).then(|| title.clone()),
            )
        };
        let step = |key, glyph, name: &str, delta| {
            button(key, glyph, edit(Edit::Shift(delta)))
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::prose().code,
                        size: 13,
                        foreground: Some(peel::Rgb::from_hex(palette.text[4])),
                        ..theme.body
                    },
                    accessibility_label: Some(name.into()),
                    radius: 8,
                    ..Default::default()
                })
                .width(32)
                .height(32)
        };
        let mut bar = vec![
            toggle,
            spacer().width(4),
            heading("agenda-heading-page", head, palette.text[0]),
        ];
        if let Some(year) = year {
            bar.push(spacer().width(6));
            bar.push(heading("agenda-heading-year", year, palette.text[4]));
        }
        bar.extend([
            spacer().width(14),
            step("calendar-prev", "‹", "Previous", -1),
            spacer().width(4),
            button("calendar-today", "Today", edit(Edit::Today))
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::medium(),
                        size: 13,
                        foreground: Some(peel::Rgb::from_hex(palette.text[3])),
                        ..theme.body
                    },
                    radius: 8,
                    ..Default::default()
                })
                .width(55)
                .height(32),
            spacer().width(4),
            step("calendar-next", "›", "Next", 1),
            spacer(),
        ]);
        let rail = button(
            "calendar-rail",
            "Unscheduled tasks",
            edit(if docked {
                Edit::Rail
            } else {
                Edit::Drawer(true)
            }),
        )
        .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes)
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: Some(peel::Rgb::from_hex(if docked && !self.rail_hidden {
                    palette.text[0]
                } else {
                    palette.text[3]
                })),
                ..theme.body
            },
            svg_size: Some(16),
            radius: 8,
            ..Default::default()
        })
        .width(if cfg!(target_os = "macos") { 34 } else { 146 })
        .height(34);
        bar.push(if docked && !self.rail_hidden {
            rail.background(theme.selection).corner_radius(8)
        } else {
            rail
        });
        let action_style = |foreground: u32, svg: &'static [u8]| ControlStyle {
            text: peel::TextStyle {
                font: appearance::medium(),
                size: 13,
                foreground: Some(peel::Rgb::from_hex(foreground)),
                ..theme.body
            },
            svg: Some(svg),
            svg_size: Some(16),
            svg_spacing: 0,
            text_padding: Some((13, 0)),
            radius: 8,
            ..Default::default()
        };
        let sun = appearance::icon(icons::SUN, "").bytes;
        let plan = button("calendar-plan", "Plan my day", action(Event::PlanDay))
            .control_style(action_style(palette.text[0], sun))
            .enabled(can_plan);
        bar.push(spacer().width(8));
        let full = width >= 980. || !cfg!(target_os = "macos");
        bar.push(if full {
            plan.width(131)
        } else {
            plan.icon(sun).width(34)
        });
        bar.push(spacer().width(if full { 14 } else { 8 }));
        bar.push(self.modes());
        bar.push(spacer().width(8));
        let tint = appearance::overlay(
            theme.window,
            peel::Rgb::from_hex(palette.accent[4]),
            if theme.dark { 16 } else { 14 },
        );
        bar.push(
            button("agenda-new", "New event", edit(Edit::New))
                .control_style(ControlStyle {
                    border: Some(appearance::overlay(
                        tint,
                        peel::Rgb::from_hex(palette.accent[3]),
                        20,
                    )),
                    accessibility_label: Some("New event".into()),
                    ..action_style(palette.accent[1], appearance::icon(icons::PLUS, "").bytes)
                })
                .background(tint)
                .corner_radius(8)
                .width(121)
                .height(32),
        );
        row(bar).gap(0).center_items()
    }

    fn controls(&self) -> View<Action> {
        row([
            appearance::controls()
                .button(
                    "calendar-prev",
                    "‹",
                    edit(Edit::Shift(-1)),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    appearance::theme().window,
                )
                .width(30),
            appearance::controls()
                .button(
                    "calendar-today",
                    "Today",
                    edit(Edit::Today),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    appearance::theme().window,
                )
                .width(64),
            appearance::controls()
                .button(
                    "calendar-next",
                    "›",
                    edit(Edit::Shift(1)),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    appearance::theme().window,
                )
                .width(30),
        ])
        .gap(2)
    }
    fn modes(&self) -> View<Action> {
        appearance::controls().segmented_fit(
            "calendar-modes",
            appearance::theme().window,
            [
                ("calendar-day", Mode::Day),
                ("calendar-week", Mode::Week),
                ("calendar-month", Mode::Month),
            ]
            .map(|(key, mode)| (key, mode.label(), edit(Edit::Mode(mode)), mode == self.mode)),
        )
    }
    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if let Some(dialog) = self.history.dialog(bounds) {
            return Some(dialog);
        }
        if self.folder_open() {
            return self.folder_dialog(bounds);
        }
        if self.drawer {
            let width = 264_f64.min(bounds.width);
            let close = edit(Edit::Drawer(false));
            return Some(Dialog {
                bounds: Rect {
                    x: bounds.width - width,
                    y: 0.,
                    width,
                    height: bounds.height,
                },
                body: column([
                    row([
                        spacer(),
                        button("calendar-drawer-close", "Close", close.clone()).width(76),
                    ])
                    .height(32),
                    self.rail.view(self, bounds.height - 32.),
                ])
                .background(appearance::theme().surface),
                dismiss: close,
            });
        }
        let form = self.form.as_ref()?;
        if let Form::Event(f) = form {
            if let Some(anchor) = f.quick {
                return Some(f.quick_dialog(bounds, anchor, self.error));
            }
        }
        let (name, title, body, existing, read_only) = match form {
            Form::Note(n) => (
                "Meeting note",
                n.title.as_str(),
                n.body.as_str(),
                n.expected.is_some(),
                false,
            ),
            Form::Event(f) => (
                "Event",
                f.event.title.as_str(),
                f.event.notes.as_deref().unwrap_or_default(),
                f.existing,
                f.read_only,
            ),
        };
        let mut fields = vec![heading("agenda-heading", name).height(28)];
        let cancel = button(
            "agenda-cancel",
            if read_only { "Close" } else { "Cancel" },
            edit(Edit::Cancel),
        );
        let mut actions = vec![];
        if read_only {
            let mut text = TextBuffer::default();
            text.push_styled(title, appearance::theme().heading);
            if let Form::Event(f) = form {
                text.push(&format!("\n{} – {}\nRead only\n\n", f.start, f.end));
            }
            text.push(body);
            fields.push(document("agenda-details", "Invitation", text.snapshot()));
            actions.push(cancel);
        } else if self.confirm {
            fields.push(label("agenda-question", format!("Delete “{title}”?")));
            actions.extend([
                cancel,
                button("agenda-confirm", "Delete", edit(Edit::Confirm)),
            ]);
        } else {
            fields.push(input("agenda-title", "Title", title, |s| edit(Edit::Title(s))).height(34));
            if let Form::Event(f) = form {
                fields.push(
                    row([
                        label("event-color-label", "Color").width(72),
                        spacer(),
                        tab(
                            "event-all-day",
                            if f.event.all_day {
                                "✓ All day"
                            } else {
                                "All day"
                            },
                            Edit::AllDay,
                            f.event.all_day,
                        )
                        .width(102),
                    ])
                    .center_items()
                    .height(30),
                );
                for group in cal::EVENT_COLOR_OPTIONS.chunks(4) {
                    fields.push(
                        row(group.iter().map(|&(token, name)| {
                            tab(
                                token,
                                name,
                                Edit::Color(token),
                                f.event.color.as_deref() == Some(token),
                            )
                        }))
                        .gap(3)
                        .height(28),
                    );
                }
                fields.push(
                    row([
                        label("event-from", "Start").width(54),
                        input("event-start", "YYYY-MM-DDTHH:MM", &f.start, |s| {
                            edit(Edit::Start(s))
                        }),
                    ])
                    .center_items()
                    .height(34),
                );
                if !f.event.all_day {
                    fields.push(
                        row([
                            label("event-to", "End").width(54),
                            input("event-end", "YYYY-MM-DDTHH:MM", &f.end, |s| {
                                edit(Edit::End(s))
                            }),
                        ])
                        .center_items()
                        .height(34),
                    );
                }
            }
            fields.push(editor("agenda-body", "Notes", self.editor_id, body, |s| {
                edit(Edit::Body(s))
            }));
            if matches!(form, Form::Note(_)) {
                if let Some(folders) = self.filing_list() {
                    fields.push(
                        label("note-folders-label", "Folders")
                            .height(18)
                            .control_style(ControlStyle {
                                text: appearance::small_label(),
                                ..Default::default()
                            }),
                    );
                    fields.push(folders);
                }
            }
            if existing {
                actions.push(button("agenda-delete", "Delete", edit(Edit::Delete)));
            }
            actions.extend([cancel, button("agenda-save", "Save", edit(Edit::Save))]);
        }
        if let Some(err) = self.error {
            fields.push(label("agenda-error", err).height(46));
        }
        fields.push(row(actions).height(34));
        let width = (bounds.width - 24.).clamp(0., 576.);
        let height = (bounds.height - 24.).clamp(0., if self.confirm { 220. } else { 510. });
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(fields)
                .padding(16)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        })
    }
}

impl Sidebar {
    pub(crate) fn agenda_sidebar(&self) -> View<Action> {
        let a = &self.dock.agenda;
        let meetings = self.dock.page == Page::Meetings;
        let mut body = vec![tabs(meetings)];
        if meetings {
            a.coming_up(&mut body);
            a.folder_section(&mut body, self.dock.library.available());
            if a.history.section.is_none() {
                body.push(
                    input("agenda-search", "Search meeting notes", &a.query, |v| {
                        edit(Edit::Search(v))
                    })
                    .navigates("agenda-list")
                    .height(34),
                );
            }
        } else {
            body.push(a.mini_month());
            body.push(style::section("calendar-sources", "Calendars", 9, 32));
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
        }
        if !meetings || a.meeting_folders.len() <= 3 {
            body.push(spacer());
        }
        if !cfg!(target_os = "macos") {
            body.push(button("agenda-chat", "Chat", action(Event::Chat)).height(30));
        }
        column(body).gap(6)
    }
    pub(crate) fn prepare_calendar(&mut self, bounds: Rect) {
        let narrow = bounds.width < bruhs_models::logic::layout::MD_BREAKPOINT;
        let a = &mut self.dock.agenda;
        if self.dock.page == Page::Meetings {
            a.prepare_upcoming();
            a.prepare_folders(
                !self.visible || bounds.width < bruhs_models::logic::layout::SM_BREAKPOINT,
            );
        }
        if a.narrow != narrow {
            a.narrow = narrow;
            if self.dock.page == Page::Calendar && a.mode == Mode::Day {
                a.refresh(false, &self.dock.board.items);
            }
        }
        if self.dock.agenda.drawer
            && (self.dock.page != Page::Calendar || self.calendar_width(bounds) >= DOCK_MIN)
        {
            self.dock.agenda.drawer = false;
        }
    }

    fn calendar_width(&self, bounds: Rect) -> f64 {
        if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            bounds.width - f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            bounds.width
        }
    }

    pub(crate) fn agenda_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let a = &self.dock.agenda;
        let meetings = self.dock.page == Page::Meetings;
        let sidebar = self.visible && !compact;
        if let Some(page) = self.booking_page(bounds) {
            return page;
        }
        let width = self.calendar_width(bounds);
        let wide = width >= 820.;
        let plan = || {
            button("calendar-plan", "Plan my day", action(Event::PlanDay))
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    svg: Some(appearance::icon(icons::SUN, "").bytes),
                    svg_spacing: 6,
                    ..Default::default()
                })
                .enabled(self.can_plan_today())
                .width(122)
        };
        let docked = !meetings && width >= DOCK_MIN;
        let title = if meetings {
            a.history
                .title()
                .or_else(|| a.current_folder().map(|f| f.name.as_str()))
                .unwrap_or("Meetings")
                .to_owned()
        } else {
            a.range_title()
        };
        let bar = if wide && meetings {
            let palette = appearance::prose().palette;
            row([
                self.dock_back(compact),
                spacer().width(4),
                page_title("agenda-heading-page", &title, palette.text[0], None),
                spacer(),
                column([
                    spacer().height(2),
                    style::small_button(
                        "agenda-new",
                        "New note",
                        edit(Edit::New),
                        style::Kind::Soft,
                        true,
                    )
                    .height(28),
                    spacer().height(2),
                ])
                .gap(0)
                .width(style::small_width("New note")),
            ])
            .gap(0)
        } else if wide {
            a.wide_header(
                self.dock_back(compact),
                docked,
                self.can_plan_today(),
                width,
            )
        } else {
            let mut header = vec![
                self.dock_back(compact),
                label("agenda-heading-page", title)
                    .control_style(ControlStyle {
                        text: appearance::theme().body,
                        ..Default::default()
                    })
                    .width(if wide { 144 } else { 142 }),
            ];
            header.push(spacer());
            if !meetings {
                header.push(
                    button(
                        "calendar-rail",
                        "Panel",
                        edit(if docked {
                            Edit::Rail
                        } else {
                            Edit::Drawer(true)
                        }),
                    )
                    .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes)
                    .width(if cfg!(target_os = "macos") { 34 } else { 64 }),
                );
            }
            header.push(
                appearance::controls()
                    .button(
                        "agenda-new",
                        if meetings { "New note" } else { "+ New event" },
                        edit(Edit::New),
                        bruhs_ui::controls::ButtonStyle::Soft,
                        appearance::theme().window,
                    )
                    .width(119)
                    .height(28),
            );
            row(header).gap(6).center_items()
        };
        let day_list = !meetings && a.mode == Mode::Day && a.narrow;
        let timed = !meetings && a.mode != Mode::Month && !day_list;
        let bleed = wide && timed;
        let edge = |view: View<Action>, height: u16| {
            if bleed {
                row([spacer().width(12), view, spacer().width(12)])
                    .gap(0)
                    .height(height)
            } else {
                view.height(height)
            }
        };
        let mut body = vec![if wide {
            row([spacer().width(10), bar, spacer().width(18)])
                .gap(0)
                .height(32)
        } else {
            bar.height(32)
        }];
        if !sidebar {
            body.push(edge(
                row([
                    tabs(meetings),
                    button("agenda-chat", "Chat", action(Event::Chat)).width(66),
                ]),
                32,
            ));
            if meetings {
                if self.dock.library.available() {
                    body.push(a.history.compact());
                }
                if a.history.section.is_some() {
                    body.push(a.notes_button());
                } else {
                    body.push(a.folder_button());
                    body.push(
                        input("agenda-search", "Search meeting notes", &a.query, |v| {
                            edit(Edit::Search(v))
                        })
                        .navigates("agenda-list")
                        .height(34),
                    );
                }
            }
        }
        if !meetings && !wide {
            body.push(row([a.controls().width(128), a.modes()]).height(32));
            body.push(plan().height(32));
        }
        let rail_width = if docked && !a.rail_hidden { 265. } else { 0. };
        let main_width = width - 24. - rail_width;
        let mut content = vec![];
        let mut plan = vec![];
        let strip = if meetings {
            0
        } else if bleed {
            self.plan_strip(&mut plan, main_width, (20, 20))
        } else {
            self.plan_strip(&mut plan, main_width, (8, 7))
        };
        let available_height = bounds.height - f64::from(strip);
        if day_list {
            content.push(
                label(
                    "calendar-day-date",
                    a.anchor.format("%A, %B %-d").to_string(),
                )
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .height(28),
            );
        }
        if timed {
            content.push(a.time_grid());
        }
        let empty = a.rows.items().is_empty();
        let expand = !meetings
            && a.mode == Mode::Month
            && available_height >= 540.
            && (empty || docked && !a.rail_hidden);
        if !meetings && a.mode == Mode::Month {
            content.push(a.grid(expand, main_width));
        }
        let mut rail_list = None;
        if let Some(history) = a.history.view() {
            content.push(history);
        } else if let Some(first) = a.rows.items().first() {
            let list = list_box(
                "agenda-list",
                if meetings {
                    "Meeting notes"
                } else {
                    "Events and tasks"
                },
                a.rows.clone(),
                |id| edit(Edit::Open(id)),
            )
            .initial_selection(first.id);
            if expand {
                rail_list = Some(list);
            } else if bleed {
                let height = if available_height < 480. { 44 } else { 82 };
                content.push(
                    row([spacer().width(12), list, spacer().width(13)])
                        .gap(0)
                        .height(height),
                );
            } else if timed {
                content.push(list.height(if available_height < 480. { 44 } else { 82 }));
            } else {
                content.push(list);
            }
        } else if !expand && !timed {
            content.push(spacer());
            content.push(
                centered(
                    "agenda-empty",
                    if meetings {
                        if !a.query.trim().is_empty() {
                            "No matching notes"
                        } else if a.current_folder().is_some() {
                            "No notes in this folder"
                        } else {
                            "No meeting notes"
                        }
                    } else if day_list {
                        "No events or tasks for this day."
                    } else {
                        "No events or tasks"
                    },
                )
                .height(28),
            );
            content.push(spacer());
        }
        let main = column(plan.into_iter().chain([column(content).gap(0)])).gap(0);
        body.push(if docked && !a.rail_hidden {
            let rail = if let Some(list) = rail_list {
                column([
                    label("calendar-items", "Events and tasks").height(22),
                    list,
                    a.rail.view(a, (bounds.height - 110.) / 2.),
                ])
                .padding_xy(0, 10)
                .width(style::RAIL_WIDTH)
            } else {
                a.rail.view(a, bounds.height - 100.)
            };
            if bleed {
                row([main, rail, spacer().width(12)]).gap(0)
            } else {
                row([main, spacer().width(13), rail]).gap(0)
            }
        } else {
            main
        });
        if let Some(copy) = &self.workspace_copy {
            body.push(edge(copy.notice(), 32));
        } else if self.live.as_ref().is_some_and(|l| l.failed_save()) {
            body.push(edge(
                button("retry-save", "Save failed, retry", Action::RetrySave),
                32,
            ));
        }
        let page = if wide {
            let mut views = body.into_iter();
            let bar = views.next().expect("agenda bar");
            let line = appearance::overlay(
                appearance::theme().window,
                peel::Rgb::from_hex(appearance::prose().palette.surface[2]),
                50,
            );
            let rest = column(views).gap(6);
            column([
                spacer().height(6),
                bar,
                spacer().height(5),
                spacer().height(1).background(line),
                if bleed { rest } else { rest.padding_xy(12, 0) },
                spacer().height(6),
            ])
            .gap(0)
        } else {
            column(body).gap(6).padding_xy(12, 6)
        };
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([page]))
        .gap(0)
    }
}
