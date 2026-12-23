use super::*;
use peel::ButtonBinding;

const ROW_KEYS: [(Key, Key, Key); 8] = [
    ("calendar-task-0", "calendar-minutes-0", "calendar-find-0"),
    ("calendar-task-1", "calendar-minutes-1", "calendar-find-1"),
    ("calendar-task-2", "calendar-minutes-2", "calendar-find-2"),
    ("calendar-task-3", "calendar-minutes-3", "calendar-find-3"),
    ("calendar-task-4", "calendar-minutes-4", "calendar-find-4"),
    ("calendar-task-5", "calendar-minutes-5", "calendar-find-5"),
    ("calendar-task-6", "calendar-minutes-6", "calendar-find-6"),
    ("calendar-task-7", "calendar-minutes-7", "calendar-find-7"),
];

#[derive(Default)]
pub(super) struct Rail {
    rows: Vec<(usize, Arc<Task>)>,
    extra: usize,
    binding: ButtonBinding,
    error: Option<&'static str>,
    chosen: Option<(usize, Arc<Task>)>,
    planning: bool,
}

pub(super) const TASK_GROUP: Key = "calendar-focus";

fn minutes(task: &Task) -> u16 {
    task.planning.estimate_minutes.unwrap_or(60).max(15)
}

impl Rail {
    pub(super) fn new(items: &[Arc<Task>]) -> Self {
        let mut open = items
            .iter()
            .enumerate()
            .filter(|(_, task)| task.unscheduled());
        let rows = open
            .by_ref()
            .take(ROW_KEYS.len())
            .map(|(i, t)| (i, t.clone()))
            .collect();
        Self {
            rows,
            extra: open.count(),
            ..Default::default()
        }
    }

    pub(super) fn estimates(&self) -> Vec<(usize, u16)> {
        self.rows
            .iter()
            .map(|(index, t)| (*index, minutes(t)))
            .collect()
    }

    pub(super) fn contains(&self, id: u64) -> bool {
        self.rows.iter().any(|(index, _)| *index as u64 == id)
    }

    pub(super) fn view(&self, agenda: &Agenda, height: f64) -> View<Action> {
        let mut body = Vec::new();
        let rows = u16::try_from(self.rows.len()).unwrap_or(8).max(1);
        let base = 354. + 32. * f64::from(rows) + if self.error.is_some() { 48. } else { 0. };
        let full_height = 481.
            + 30. * f64::from(rows)
            + booking::Links::SAVED_HEIGHT
            + if self.error.is_some() { 51. } else { 0. };
        let compact = height < full_height.max(base + 36.);
        let tight = height < base + booking::Links::HEIGHT;
        if tight && agenda.links.expanded {
            return agenda.links.panel(&agenda.preferences);
        }
        if !compact {
            return self.full(agenda, None, None);
        }
        let planning_only = compact && self.planning;
        if !planning_only {
            body.push(label("calendar-unscheduled", "Unscheduled tasks").height(22));
        }
        let message = |key, text: &str| {
            label(key, text)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    wrap_label: true,
                    ..Default::default()
                })
                .height(44)
        };
        if let Some(error) = self.error {
            body.push(message("calendar-slot-error", error));
        }
        if !planning_only {
            if self.rows.is_empty() {
                body.push(message(
                    "calendar-rail-empty",
                    "Every open task has time on the calendar.",
                ));
            }
            for ((index, task), (title, duration, find)) in self.rows.iter().zip(ROW_KEYS) {
                let open = button(title, &task.title, edit(Edit::Unscheduled(*index as u64)))
                    .button_binding(&self.binding)
                    .drag_to_viewport(TASK_GROUP, *index as u64)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        leading: true,
                        ..Default::default()
                    });
                let estimate = label(duration, format!("{}m", minutes(task)))
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        trailing: true,
                        ..Default::default()
                    })
                    .width(44);
                let schedule = button(find, "Find time", edit(Edit::FindTime(*index)))
                    .button_binding(&self.binding)
                    .control_style(ControlStyle {
                        text: appearance::small_action(),
                        accessibility_label: Some(format!("Find time for {}", task.title)),
                        ..Default::default()
                    })
                    .width(82);
                body.push(row([open, estimate, schedule]).gap(2).height(28));
            }
            if self.extra > 0 {
                body.push(
                    button(
                        "calendar-more-tasks",
                        format!("+{} more in Tasks", self.extra),
                        edit(Edit::MoreTasks),
                    )
                    .height(28),
                );
            }
        }
        if tight {
            body.push(agenda.links.toggle(true));
        } else {
            agenda.links.controls(&agenda.preferences, &mut body);
        }
        if compact {
            body.push(
                button(
                    "calendar-planning",
                    if planning_only {
                        "Unscheduled tasks"
                    } else {
                        "Planning"
                    },
                    edit(Edit::Planning(!planning_only)),
                )
                .height(28),
            );
        }
        if !compact || planning_only {
            self.planning_controls(&agenda.preferences, &mut body);
        }
        body.push(spacer());
        column(body).padding(12).gap(4).width(264)
    }

    pub(super) fn full(
        &self,
        agenda: &Agenda,
        sources: Option<(View<Action>, Vec<View<Action>>)>,
        conflict: Option<View<Action>>,
    ) -> View<Action> {
        use style::{
            heading, note, small_button, small_width, wrap, Kind, LABEL_INSET, RAIL_CONTENT,
        };
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let mut body = vec![spacer().height(12)];
        let calendars = sources.map(|(month, calendars)| {
            body.push(month);
            body.push(spacer().height(10));
            calendars
        });
        body.extend([
            heading("calendar-unscheduled", "Unscheduled tasks"),
            spacer().height(6),
        ]);
        body.push(note(
            if self.rows.is_empty() {
                "calendar-rail-empty"
            } else {
                "calendar-rail-hint"
            },
            if self.rows.is_empty() {
                "Every open task has time on the calendar."
            } else {
                "Drag one onto the week or day to block time."
            },
            palette.text[4],
            RAIL_CONTENT,
        ));
        let link = peel::Rgb::from_hex(if theme.dark { 0xa1cbff } else { 0x214d7c });
        for ((index, task), (title, duration, find)) in self.rows.iter().zip(ROW_KEYS) {
            let estimate = format!("{}m", minutes(task));
            let estimate_width = u16::try_from(estimate.chars().count()).unwrap_or(4) * 71 / 10 + 2;
            let dot = column([spacer()
                .width(4)
                .height(4)
                .background(theme.window)
                .corner_radius(2)])
            .gap(0)
            .padding(1)
            .background(peel::Rgb::from_hex(0x5b9adf))
            .corner_radius(3)
            .width(6)
            .height(6);
            let open = button(title, &task.title, edit(Edit::Unscheduled(*index as u64)))
                .button_binding(&self.binding)
                .drag_to_viewport(TASK_GROUP, *index as u64)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(palette.text[2])),
                        ..appearance::small_label()
                    },
                    leading: true,
                    ..Default::default()
                });
            let estimate = column([
                spacer().height(6),
                label(duration, estimate).control_style(ControlStyle {
                    text: peel::TextStyle {
                        size: 11,
                        ..appearance::small_label()
                    },
                    trailing: true,
                    ..Default::default()
                }),
            ])
            .gap(0)
            .width(estimate_width);
            let schedule = button(find, "Find time", edit(Edit::FindTime(*index)))
                .button_binding(&self.binding)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(link),
                        size: 11,
                        ..appearance::small_label()
                    },
                    accessibility_label: Some(format!("Find time for {}", task.title)),
                    ..Default::default()
                })
                .width(73);
            body.push(spacer().height(6));
            body.push(
                row([
                    spacer().width(LABEL_INSET + 6),
                    row([
                        column([spacer(), dot, spacer()]).gap(0).width(6),
                        open,
                        estimate,
                        schedule,
                    ])
                    .gap(8),
                    spacer().width(6),
                ])
                .gap(0)
                .height(24),
            );
        }
        if self.extra > 0 {
            body.push(spacer().height(6));
            body.push(
                button(
                    "calendar-more-tasks",
                    format!("+{} more in Tasks", self.extra),
                    edit(Edit::MoreTasks),
                )
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        size: 11,
                        ..appearance::small_label()
                    },
                    leading: true,
                    ..Default::default()
                })
                .height(17),
            );
        }
        body.push(spacer().height(18));
        let scroll = calendars.is_some() || conflict.is_some();
        if let Some(views) = calendars {
            body.extend(views);
            body.push(spacer().height(18));
        }
        agenda.links.rail_section(&agenda.preferences, &mut body);
        body.push(spacer().height(18));
        let prefs = &agenda.preferences;
        let focus = &prefs.focus;
        let detail = format!(
            "{} min/day, minimum {} min",
            focus.daily_target_minutes, focus.minimum_block_minutes
        );
        let protect = if focus.enabled { "Protected" } else { "Off" };
        let detail_width = 120;
        let detail_height = (style::lines(&detail, detail_width, 11) * 33).div_ceil(2);
        body.extend([
            heading("calendar-planning-title", "Planning"),
            spacer().height(6),
            row([
                column([
                    column([
                        spacer().height(3),
                        label("calendar-focus-title", "Focus protection").control_style(
                            ControlStyle {
                                text: style::neon(12, palette.text[1]),
                                ..Default::default()
                            },
                        ),
                    ])
                    .gap(0)
                    .height(18),
                    note(
                        "calendar-focus-detail",
                        &detail,
                        palette.text[4],
                        detail_width,
                    ),
                ])
                .gap(0)
                .width(detail_width),
                spacer(),
                column([
                    spacer(),
                    small_button(
                        "toggle-focus-protection",
                        protect,
                        edit(Edit::ProtectFocus),
                        Kind::Outline,
                        true,
                    ),
                    spacer(),
                ])
                .gap(0)
                .width(small_width(protect)),
            ])
            .gap(8)
            .height(18 + detail_height),
            spacer().height(6),
        ]);
        let hours = prefs.availability.first().map_or_else(
            || "No availability rule".to_owned(),
            |rule| {
                format!(
                    "{}, weekdays, {:02}:{:02} to {:02}:{:02}",
                    rule.label,
                    rule.start_minute / 60,
                    rule.start_minute % 60,
                    rule.end_minute / 60,
                    rule.end_minute % 60
                )
            },
        );
        body.push(note(
            "calendar-hours",
            &hours,
            palette.text[4],
            RAIL_CONTENT,
        ));
        body.push(spacer().height(6));
        let adjustable = !prefs.availability.is_empty();
        let adjust = [
            ("availability-start-minus", "Start −30m", true, -30),
            ("availability-start-plus", "Start +30m", true, 30),
            ("availability-end-minus", "End −30m", false, -30),
            ("availability-end-plus", "End +30m", false, 30),
        ]
        .into_iter()
        .map(|(key, title, start, delta)| {
            (
                small_button(
                    key,
                    title,
                    edit(Edit::AdjustHours(start, delta)),
                    Kind::Ghost,
                    adjustable,
                ),
                small_width(title),
            )
        })
        .collect();
        let mut rows = wrap(adjust, 4, RAIL_CONTENT).into_iter();
        if let Some(first) = rows.next() {
            body.push(first);
        }
        for next in rows {
            body.push(spacer().height(4));
            body.push(next);
        }
        body.push(spacer().height(6));
        let title = self.chosen.as_ref().map_or_else(
            || "Choose an unscheduled task".to_string(),
            |(_, t)| {
                format!(
                    "{}, {} min",
                    t.title,
                    t.planning.estimate_minutes.unwrap_or(60)
                )
            },
        );
        let choose = small_width(&title).min(RAIL_CONTENT);
        let actions = vec![
            (
                small_button(
                    "calendar-choose",
                    &title,
                    edit(Edit::ChooseTask),
                    Kind::Outline,
                    true,
                )
                .width(choose),
                choose,
            ),
            (
                small_button(
                    "calendar-schedule",
                    "Find time",
                    edit(Edit::Schedule),
                    Kind::Soft,
                    self.chosen.is_some(),
                ),
                small_width("Find time"),
            ),
            (
                small_button(
                    "ask-agent-about-schedule",
                    "Ask agent to plan",
                    edit(Edit::AskAgent),
                    Kind::Ghost,
                    true,
                ),
                small_width("Ask agent to plan"),
            ),
        ];
        let mut rows = wrap(actions, 6, RAIL_CONTENT).into_iter();
        if let Some(first) = rows.next() {
            body.push(first);
        }
        for next in rows {
            body.push(spacer().height(6));
            body.push(next);
        }
        if let Some(review) = conflict {
            body.extend([spacer().height(12), review]);
        }
        if let Some(error) = self.error {
            body.push(spacer().height(18));
            body.push(note(
                "calendar-slot-error",
                error,
                if theme.dark { 0xf7a29b } else { 0x9f2a22 },
                RAIL_CONTENT,
            ));
        }
        body.push(spacer());
        let border = appearance::overlay(theme.window, peel::Rgb::from_hex(palette.surface[2]), 40);
        let content = column(body).gap(0);
        row([
            spacer().width(1).background(border),
            spacer().width(if scroll { 0 } else { 12 - LABEL_INSET }),
            if scroll {
                content
                    .padding_xy(12 - LABEL_INSET, 0)
                    .scroll_y_fit("calendar-panel-scroll")
                    .scroll_label("Calendar and scheduling")
            } else {
                content
            },
        ])
        .gap(0)
        .width(style::RAIL_WIDTH)
    }

    fn planning_controls(
        &self,
        prefs: &bruhs_models::SchedulingPreferences,
        body: &mut Vec<View<Action>>,
    ) {
        let focus = &prefs.focus;
        let small = |key, text: String| {
            label(key, text).control_style(ControlStyle {
                text: appearance::small_label(),
                wrap_label: true,
                ..Default::default()
            })
        };
        let action = |key, title: &str, cmd| {
            button(key, title, edit(cmd)).control_style(ControlStyle {
                text: appearance::small_action(),
                ..Default::default()
            })
        };
        body.push(label("calendar-planning-title", "Planning").height(22));
        body.push(
            row([
                column([
                    small("calendar-focus-title", "Focus protection".into()).height(18),
                    small(
                        "calendar-focus-detail",
                        format!(
                            "{} min/day, minimum {} min",
                            focus.daily_target_minutes, focus.minimum_block_minutes
                        ),
                    )
                    .fill_height(),
                ])
                .gap(0),
                action(
                    "toggle-focus-protection",
                    if focus.enabled { "Protected" } else { "Off" },
                    Edit::ProtectFocus,
                )
                .width(86),
            ])
            .height(54),
        );
        let hours = prefs.availability.first().map_or_else(
            || "No availability rule".to_owned(),
            |rule| {
                format!(
                    "{}, weekdays, {:02}:{:02} to {:02}:{:02}",
                    rule.label,
                    rule.start_minute / 60,
                    rule.start_minute % 60,
                    rule.end_minute / 60,
                    rule.end_minute % 60
                )
            },
        );
        body.push(small("calendar-hours", hours).height(34));
        for (start, minus, plus, earlier, later) in [
            (
                true,
                "availability-start-minus",
                "availability-start-plus",
                "Start −30m",
                "Start +30m",
            ),
            (
                false,
                "availability-end-minus",
                "availability-end-plus",
                "End −30m",
                "End +30m",
            ),
        ] {
            body.push(
                row([
                    action(minus, earlier, Edit::AdjustHours(start, -30))
                        .enabled(!prefs.availability.is_empty()),
                    action(plus, later, Edit::AdjustHours(start, 30))
                        .enabled(!prefs.availability.is_empty()),
                ])
                .height(26),
            );
        }
        let title = self.chosen.as_ref().map_or_else(
            || "Choose an unscheduled task".to_string(),
            |(_, t)| {
                format!(
                    "{}, {} min",
                    t.title,
                    t.planning.estimate_minutes.unwrap_or(60)
                )
            },
        );
        body.push(action("calendar-choose", &title, Edit::ChooseTask).height(28));
        body.push(
            action("calendar-schedule", "Find time", Edit::Schedule)
                .enabled(self.chosen.is_some())
                .height(28),
        );
        body.push(
            action(
                "ask-agent-about-schedule",
                "Ask agent to plan",
                Edit::AskAgent,
            )
            .height(28),
        );
    }
}

impl Agenda {
    fn focus_block(&self, task: &Task, now: EpochMs) -> Option<Appointment> {
        let busy = self
            .events
            .iter()
            .chain(&self.provider)
            .filter_map(instants);
        let start = now.as_millis();
        let (s, e) = self.preferences.first_slot_between_busy_intervals(
            busy,
            start,
            start + 30 * 86_400_000,
            minutes(task),
            offset,
        )?;
        Self::task_event(task, s, e)
    }

    fn task_event(task: &Task, s: i64, e: i64) -> Option<Appointment> {
        if e <= s {
            return None;
        }
        Some(Appointment {
            id: Uuid::new_v4().to_string(),
            title: format!("Focus: {}", task.title),
            start_at: wall(s)?.format(STORED).to_string(),
            end_at: wall(e)?.format(STORED).to_string(),
            start_at_ms: Some(s),
            end_at_ms: Some(e),
            color: Some("blueberry".into()),
            notes: Some(format!("Time block for task {}", task.id)),
            ..Default::default()
        })
    }
}

impl Sidebar {
    pub(crate) fn show_scheduling(&mut self, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.enter_agenda(false, cx);
        let calendar = &mut self.dock.agenda;
        calendar.rail_hidden = false;
        calendar.rail.planning = true;
        calendar.drawer = true;
        cx.focus("toggle-focus-protection");
    }

    fn ask_agent_about_schedule(&mut self, cx: &mut Context<Action>) {
        let agenda = &mut self.dock.agenda;
        let Some(thread) = self.threads.get_mut(&self.current) else {
            agenda.rail.error = Some("Start a chat before asking the agent to plan.");
            return;
        };
        let Ok(events) = agenda.planning_events() else {
            agenda.rail.error = Some("Check the calendar event times before planning.");
            return;
        };
        let tasks: Vec<_> = self
            .dock
            .board
            .items
            .iter()
            .map(|t| t.planning_record())
            .collect();
        thread.draft = bruhs_models::scheduling_agent_prompt(&agenda.preferences, &tasks, &events);
        thread.chips.clear();
        agenda.drawer = false;
        agenda.rail.error = None;
        self.workspace_action(Event::Chat, cx);
        self.schedule_checkpoint(cx, false);
    }

    pub(super) fn plan(&mut self, cmd: Edit, cx: &mut Context<Action>) {
        let agenda = &mut self.dock.agenda;
        let items = &mut self.dock.board.items;
        let manual = if let Edit::DropTask(_, at, offset) = cmd {
            let (first, count) = agenda.range();
            let day = at.date().unix_days() - first.unix_days();
            if agenda.mode == Mode::Month || agenda.drawer || !(0..count).contains(&day) {
                return;
            }
            Some((at, offset))
        } else {
            None
        };
        let rail = &mut agenda.rail;
        let now = EpochMs::now();
        let Some((index, task)) = (match cmd {
            Edit::AskAgent => return self.ask_agent_about_schedule(cx),
            Edit::Planning(show) => {
                rail.planning = show;
                cx.focus("calendar-planning");
                return;
            }
            Edit::AdjustHours(..) | Edit::ProtectFocus => {
                let prefs = Arc::make_mut(&mut agenda.preferences);
                if let Edit::AdjustHours(start, delta) = cmd {
                    if !prefs.adjust_availability(start, delta, now.as_millis()) {
                        return;
                    }
                } else {
                    prefs.focus.enabled = !prefs.focus.enabled;
                    prefs.updated_at_ms = now.as_millis();
                }
                if let Some(copy) = &mut self.workspace_copy {
                    copy.save_schedule(agenda.preferences.clone(), cx);
                }
                rail.error = None;
                self.schedule_checkpoint(cx, false);
                return;
            }
            Edit::ChooseTask => {
                let start = rail.chosen.as_ref().map_or(0, |(i, _)| i + 1);
                rail.chosen = items
                    .iter()
                    .enumerate()
                    .skip(start)
                    .find(|(_, t)| t.unscheduled())
                    .map(|(i, t)| (i, t.clone()))
                    .or_else(|| rail.rows.first().cloned());
                rail.error = None;
                return;
            }
            Edit::Schedule => rail.chosen.as_ref(),
            Edit::FindTime(index) | Edit::DropTask(index, ..) => {
                rail.rows.iter().find(|(i, _)| *i == index)
            }
            _ => None,
        })
        .cloned() else {
            return;
        };
        if !items.get(index).is_some_and(|t| Arc::ptr_eq(t, &task)) {
            return;
        }
        let position = rail.rows.iter().position(|(i, _)| *i == index).unwrap_or(0);
        let Some(event) = (if let Some((start, _)) = manual {
            let end = start + Span::minutes(i64::from(minutes(&task).min(1440)));
            Agenda::task_event(&task, instant(start), instant(end))
        } else {
            agenda.focus_block(&task, now)
        }) else {
            agenda.rail.error = Some("No open slot matches your availability in the next 30 days.");
            return;
        };
        if let Some((start, offset)) = manual {
            agenda.time_offset = Some(offset);
            agenda.reveal_hour = Some(start.hour());
        }
        let task = &mut Arc::make_mut(items)[index];
        let changed = Arc::make_mut(task);
        changed.planning.time_block_event_ids.push(event.id.clone());
        changed.updated_at = now;
        if let Some(writer) = &mut self.workspace_copy {
            writer.save_task_block(index, task, &event, cx);
        }
        Arc::make_mut(&mut agenda.events).insert(0, event);
        agenda.refresh(false, items);
        let remaining = agenda.rail.rows.len();
        cx.focus(if remaining == 0 {
            if agenda.drawer {
                "calendar-drawer-close"
            } else {
                "calendar-rail"
            }
        } else {
            ROW_KEYS[position.min(remaining - 1)].2
        });
        self.schedule_checkpoint(cx, false);
    }
}
