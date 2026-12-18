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

    fn grid(&self, mini: bool, expand: bool, width: f64) -> View<Action> {
        let shown = if mini {
            self.browsing.unwrap_or(self.anchor)
        } else {
            self.anchor
        };
        let (first, len) = if mini {
            (cal::month_grid_start(shown), 42)
        } else {
            self.range()
        };
        let keys = if mini { &MINI } else { &DAYS };
        let names = if mini {
            ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
        } else {
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        };
        let mut body = vec![row(names.map(|name| centered(name, name)))
            .gap(0)
            .height(if mini { 20 } else { 30 })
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
                let key = keys[index];
                if mini && day.month() != shown.month() {
                    return spacer();
                }
                let count = self.counts[index];
                let title = if mini || count == 0 {
                    day.day().to_string()
                } else {
                    format!("{} ({count})", day.day())
                };
                let highlight = if mini {
                    day == self.anchor
                } else {
                    day == today
                };
                let mut cell = button(
                    key,
                    title,
                    edit(if mini {
                        Edit::Pick(day)
                    } else {
                        Edit::Date(day)
                    }),
                )
                .control_style(ControlStyle {
                    text: if highlight {
                        peel::TextStyle {
                            foreground: Some(theme.window),
                            ..theme.body
                        }
                    } else if !mini && self.mode == Mode::Month && day.month() != shown.month() {
                        appearance::small_action()
                    } else {
                        theme.body
                    },
                    accessibility_label: Some(if mini {
                        day.to_string()
                    } else {
                        format!("{day}, {count} items")
                    }),
                    ..Default::default()
                });
                if highlight {
                    cell = cell
                        .background(peel::Rgb::from_hex(appearance::prose().palette.accent[4]))
                        .corner_radius(if mini { 6 } else { 10 });
                }
                let show_number = i == 0 && !mini && self.mode == Mode::Month;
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
            body.push(if expand {
                days
            } else {
                days.height(if mini { 26 } else { 32 })
            });
        }
        let grid = column(body).gap(if expand { 1 } else { 2 });
        if expand {
            grid.background(appearance::theme().surface)
        } else if mini {
            grid.height(188)
        } else {
            grid.height(236)
        }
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
        appearance::controls().segmented(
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
            let shown = a.browsing.unwrap_or(a.anchor);
            body.push(
                row([
                    appearance::controls()
                        .button(
                            "mini-prev",
                            "‹",
                            edit(Edit::Browse(-1)),
                            bruhs_ui::controls::ButtonStyle::Ghost,
                            appearance::theme().window,
                        )
                        .width(26),
                    centered("mini-month", shown.format("%B %Y").to_string()),
                    appearance::controls()
                        .button(
                            "mini-next",
                            "›",
                            edit(Edit::Browse(1)),
                            bruhs_ui::controls::ButtonStyle::Ghost,
                            appearance::theme().window,
                        )
                        .width(26),
                ])
                .center_items()
                .height(26),
            );
            body.push(a.grid(true, false, 0.));
            body.push(
                label("calendar-sources", "Calendars")
                    .height(24)
                    .control_style(ControlStyle {
                        text: appearance::small_action(),
                        ..Default::default()
                    }),
            );
            body.push(
                row([
                    label("calendar-local-dot", "●")
                        .width(9)
                        .control_style(ControlStyle {
                            text: peel::TextStyle {
                                foreground: Some(peel::Rgb::from_hex(
                                    appearance::prose().palette.accent[4],
                                )),
                                size: 12,
                                ..appearance::small_label()
                            },
                            ..Default::default()
                        }),
                    label("calendar-local", "On this device").control_style(ControlStyle {
                        text: peel::TextStyle {
                            foreground: appearance::theme().body.foreground,
                            ..appearance::small_label()
                        },
                        ..Default::default()
                    }),
                    label("calendar-local-count", a.events.len().to_string())
                        .width(42)
                        .control_style(ControlStyle {
                            trailing: true,
                            text: peel::TextStyle {
                                size: 11,
                                ..appearance::small_label()
                            },
                            ..Default::default()
                        }),
                ])
                .gap(8)
                .padding_xy(8, 0)
                .height(24),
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
        let mut header = vec![
            self.dock_back(compact),
            label("agenda-heading-page", title)
                .control_style(ControlStyle {
                    text: appearance::theme().body,
                    ..Default::default()
                })
                .width(if wide { 144 } else { 142 }),
        ];
        if wide && !meetings {
            header.push(a.controls().width(128));
        }
        header.push(spacer());
        if !meetings {
            header.push(
                button(
                    "calendar-rail",
                    if wide { "Unscheduled tasks" } else { "Panel" },
                    edit(if docked {
                        Edit::Rail
                    } else {
                        Edit::Drawer(true)
                    }),
                )
                .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes)
                .width(if cfg!(target_os = "macos") {
                    34
                } else if wide {
                    146
                } else {
                    64
                }),
            );
        }
        if wide && !meetings {
            let plan = if width >= 980. {
                plan()
            } else if cfg!(target_os = "macos") {
                plan()
                    .icon(appearance::icon(icons::SUN, "").bytes)
                    .width(34)
            } else {
                plan()
            };
            header.push(plan);
            header.push(a.modes().width(204));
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
        let bar = row(header).gap(6).center_items();
        let mut body = vec![if wide {
            row([bar, spacer().width(6)]).gap(0)
        } else {
            bar
        }
        .height(32)];
        if !sidebar {
            body.push(
                row([
                    tabs(meetings),
                    button("agenda-chat", "Chat", action(Event::Chat)).width(66),
                ])
                .height(32),
            );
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
        let strip = if meetings {
            0
        } else {
            self.plan_strip(&mut content, main_width)
        };
        let available_height = bounds.height - f64::from(strip);
        let day_list = !meetings && a.mode == Mode::Day && a.narrow;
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
        let timed = !meetings && a.mode != Mode::Month && !day_list;
        if timed {
            content.push(a.time_grid());
        }
        let empty = a.rows.items().is_empty();
        let expand = !meetings
            && a.mode == Mode::Month
            && available_height >= 540.
            && (empty || docked && !a.rail_hidden);
        if !meetings && a.mode == Mode::Month {
            content.push(a.grid(false, expand, main_width));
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
        let main = column(content).gap(if strip == 0 { 0 } else { 6 });
        body.push(if docked && !a.rail_hidden {
            let rail = if let Some(list) = rail_list {
                column([
                    label("calendar-items", "Events and tasks").height(22),
                    list,
                    a.rail.view(a, (bounds.height - 110.) / 2.),
                ])
                .padding_xy(0, 10)
                .width(264)
            } else {
                a.rail.view(a, bounds.height - 100.)
            };
            row([main, rail]).gap(1)
        } else {
            main
        });
        if let Some(copy) = &self.workspace_copy {
            body.push(copy.notice().height(32));
        } else if self.live.as_ref().is_some_and(|l| l.failed_save()) {
            body.push(button("retry-save", "Save failed, retry", Action::RetrySave).height(32));
        }
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([column(body).gap(6).padding_xy(12, 6)]))
        .gap(0)
    }
}
