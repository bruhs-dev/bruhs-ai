use super::*;
use bruhs_models::{
    prepare_day_plan_undo, prepare_day_plan_with_availability, propose_day_plan_with_availability,
    DayPlanChangeError as Error, DayPlanOwnership, DayPlanProposal, DayPlanWindow, EventSource,
    WorkItem,
};
use bruhs_ui::clock_format;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct DayPlanReceipt {
    ownership: DayPlanOwnership,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Cancel,
    Apply,
    Undo,
    Keep,
    Dismiss,
}

#[derive(Default)]
pub(super) struct Review {
    proposal: Option<DayPlanProposal>,
    error: Option<String>,
    binding: peel::ButtonBinding,
}

#[derive(Default)]
struct Changes {
    tasks: Vec<WorkItem>,
    added: Vec<Appointment>,
    removed: Vec<String>,
    receipt: Option<Arc<DayPlanReceipt>>,
}

fn window(now: EpochMs) -> Result<DayPlanWindow, Error> {
    let day = wall(now.as_millis()).ok_or(Error::InvalidWindow)?.date();
    let midnight = |d| {
        EpochMs::new(instant(cal::at_hour(d, 0)))
            .map(EpochMs::as_f64)
            .map_err(|_| Error::InvalidWindow)
    };
    Ok(DayPlanWindow {
        start_at_ms: midnight(day)?,
        end_at_ms: midnight(day.succ().ok_or(Error::InvalidWindow)?)?,
    })
}

fn appointment(event: CalendarEvent) -> Result<Appointment, Error> {
    let time = |ms| {
        let instant = EpochMs::try_from(ms)
            .map_err(|_| Error::InvalidBlock)?
            .as_millis();
        let local = wall(instant).ok_or(Error::InvalidBlock)?;
        Ok::<_, Error>((instant, local.format(STORED).to_string()))
    };
    let (start, start_at) = time(event.start_at_ms)?;
    let (end, end_at) = time(event.end_at_ms)?;
    Ok(Appointment {
        id: event.id,
        title: event.title,
        start_at,
        end_at,
        all_day: event.all_day,
        color: event.color,
        notes: event.notes,
        start_at_ms: Some(start),
        end_at_ms: Some(end),
    })
}

impl Agenda {
    pub(in crate::dock) fn planning_now(&self) -> EpochMs {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(now) = self.test_now {
            return now;
        }
        EpochMs::now()
    }

    pub(super) fn planning_events(&self) -> Result<Vec<CalendarEvent>, Error> {
        self.events
            .iter()
            .map(|e| (e, EventSource::Local))
            .chain(self.provider.iter().map(|e| (e, EventSource::Google)))
            .map(|(e, source)| {
                let (start, end) = instants(e).ok_or(Error::CalendarChanged)?;
                Ok(CalendarEvent {
                    id: e.id.clone(),
                    title: e.title.clone(),
                    all_day: e.all_day,
                    start_at_ms: EpochMs::saturating_from_i64(start).as_f64(),
                    end_at_ms: EpochMs::saturating_from_i64(end).as_f64(),
                    color: e.color.clone(),
                    notes: e.notes.clone(),
                    created_at: 0,
                    updated_at: 0,
                    source,
                    google_event_id: None,
                    calendar_id: None,
                    attendees: vec![],
                    organizer: None,
                    location: None,
                    conferencing: None,
                    recurring_event_id: None,
                    html_link: None,
                })
            })
            .collect()
    }

    fn prepare(
        &self,
        command: Command,
        items: &[Arc<Task>],
        now: EpochMs,
    ) -> Result<Changes, Error> {
        if matches!(command, Command::Keep) {
            return Ok(Changes::default());
        }
        let tasks: Vec<_> = items.iter().map(|t| t.planning_record()).collect();
        let events = self.planning_events()?;
        if matches!(command, Command::Undo) {
            let receipt = self.day_plan_undo.as_ref().ok_or(Error::Empty)?;
            let undo = prepare_day_plan_undo(&receipt.ownership, &tasks, &events, now.as_millis())?;
            return Ok(Changes {
                tasks: undo.changed_tasks,
                removed: undo.removed_event_ids,
                ..Default::default()
            });
        }
        let proposal = self.day_plan.proposal.as_ref().ok_or(Error::Empty)?;
        let plan = prepare_day_plan_with_availability(
            proposal,
            &tasks,
            &events,
            window(now)?,
            now.as_millis(),
            &self.preferences.availability,
            offset,
        )?;
        Ok(Changes {
            tasks: plan.changed_tasks,
            added: plan
                .added_events
                .into_iter()
                .map(appointment)
                .collect::<Result<_, _>>()?,
            receipt: Some(Arc::new(DayPlanReceipt {
                ownership: plan.ownership,
            })),
            ..Default::default()
        })
    }
}

impl Sidebar {
    pub(crate) fn plan_my_day(&mut self, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        let a = &mut self.dock.agenda;
        let now = a.planning_now();
        a.mode = Mode::Day;
        a.time_offset = None;
        a.reveal_hour = None;
        a.browsing = None;
        let result = window(now).and_then(|bounds| {
            a.anchor = wall(now.as_millis()).ok_or(Error::InvalidClock)?.date();
            let tasks: Vec<_> = self
                .dock
                .board
                .items
                .iter()
                .map(|t| t.planning_record())
                .collect();
            propose_day_plan_with_availability(
                now.as_f64(),
                bounds,
                &tasks,
                &a.planning_events()?,
                &a.preferences.availability,
                offset,
            )
        });
        a.day_plan = match result {
            Ok(proposal) => Review {
                proposal: Some(proposal),
                ..Default::default()
            },
            Err(error) => Review {
                error: Some(error.to_string()),
                ..Default::default()
            },
        };
        let focus = if a.day_plan.error.is_some() {
            "day-plan-dismiss"
        } else {
            "day-plan-cancel"
        };
        self.show_agenda(false, false, cx);
        cx.focus(focus);
    }

    pub(super) fn can_plan_today(&self) -> bool {
        self.dock.agenda.day_plan.proposal.is_none()
            && (self.dock.agenda.day_plan_undo.is_none() || !self.plan_save_busy())
    }

    fn plan_save_busy(&self) -> bool {
        self.workspace_copy.as_ref().is_some_and(|c| c.saving())
            || self
                .live
                .as_ref()
                .is_some_and(|l| l.saving() || l.failed_save())
    }

    pub(super) fn change_day_plan(&mut self, command: Command, cx: &mut Context<Action>) {
        let busy = self.plan_save_busy();
        let a = &mut self.dock.agenda;
        match command {
            Command::Cancel | Command::Dismiss => {
                a.day_plan = Review::default();
                cx.focus("calendar-plan");
                return;
            }
            Command::Apply
                if a.day_plan
                    .proposal
                    .as_ref()
                    .is_none_or(|p| p.blocks.is_empty()) =>
            {
                return
            }
            Command::Keep | Command::Undo if a.day_plan_undo.is_none() => return,
            _ => {}
        }
        if busy {
            return;
        }
        let now = a.planning_now();
        let items = &mut self.dock.board.items;
        let changes = match a.prepare(command, items, now) {
            Ok(changes) => changes,
            Err(error) => {
                a.day_plan = Review {
                    error: Some(error.to_string()),
                    ..Default::default()
                };
                cx.focus("day-plan-dismiss");
                return;
            }
        };
        let mut dirty = Vec::new();
        for task in changes.tasks {
            let index = items
                .iter()
                .position(|t| t.id == task.id)
                .expect("validated task");
            let current = &mut Arc::make_mut(items)[index];
            let t = Arc::make_mut(current);
            t.planning = task.planning;
            t.updated_at = t.updated_at.max(now);
            dirty.push((index, current.clone()));
        }
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_day_plan(
                changes.receipt.clone(),
                dirty.into_iter(),
                &changes.added,
                &changes.removed,
                cx,
            );
        }
        if !changes.removed.is_empty() {
            Arc::make_mut(&mut a.events).retain(|e| !changes.removed.contains(&e.id));
        }
        if !changes.added.is_empty() {
            Arc::make_mut(&mut a.events).extend(changes.added);
        }
        a.day_plan_undo = changes.receipt;
        a.day_plan = Review::default();
        a.refresh(false, items);
        self.schedule_checkpoint(cx, false);
        cx.focus("calendar-plan");
    }

    pub(super) fn plan_strip(
        &self,
        strip: &mut Vec<View<Action>>,
        width: f64,
        (left, right): (u16, u16),
    ) -> u16 {
        let a = &self.dock.agenda;
        let review = &a.day_plan;
        let busy = self.plan_save_busy();
        let button_for = |key, title: &str, command| {
            button(key, title, edit(Edit::DayPlan(command))).button_binding(&review.binding)
        };
        let note = |key, text: &str| {
            label(key, text).control_style(ControlStyle {
                text: appearance::small_label(),
                wrap_label: true,
                ..Default::default()
            })
        };
        let palette = appearance::prose().palette;
        let compact = width < 610.;
        let mut body = Vec::new();
        let mut height = 0;
        if let Some(err) = &review.error {
            let h = if compact { 92 } else { 52 };
            body.push(
                row([
                    note("day-plan-error", err).fill_height(),
                    button_for("day-plan-dismiss", "Dismiss", Command::Dismiss).width(84),
                ])
                .height(h)
                .center_items(),
            );
            height += h;
        }
        if let Some(proposal) = &review.proposal {
            let (card, h) = self.plan_card(proposal, compact, busy);
            if height > 0 {
                body.push(spacer().height(8));
                height += 8;
            }
            body.push(card);
            height += h;
        }
        if a.day_plan_undo.is_some() {
            let failed = self.workspace_copy.as_ref().is_some_and(|c| c.failed())
                || self.live.as_ref().is_some_and(|l| l.failed_save());
            let status = if failed {
                "Day plan was not saved."
            } else if busy {
                "Saving day plan…"
            } else {
                "Day plan applied."
            };
            let mut line = vec![label("day-plan-status", status)];
            if !busy {
                line.push(button_for("day-plan-keep", "Keep", Command::Keep).width(65));
                line.push(button_for("day-plan-undo", "Undo", Command::Undo).width(65));
            }
            if height > 0 {
                body.push(spacer().height(8));
                height += 8;
            }
            body.push(
                row(line)
                    .center_items()
                    .padding_xy(8, 4)
                    .height(40)
                    .background(appearance::theme().surface)
                    .corner_radius(8),
            );
            height += 40;
        }
        if height == 0 {
            return 0;
        }
        let line = peel::Rgb::from_hex(palette.surface[2]);
        strip.push(
            column([
                spacer().height(12),
                row([
                    spacer().width(left),
                    column(body).gap(0),
                    spacer().width(right),
                ])
                .gap(0)
                .height(height),
                spacer().height(12),
                spacer().height(1).background(line),
            ])
            .gap(0)
            .height(height + 25),
        );
        height + 25
    }

    fn plan_card(
        &self,
        proposal: &DayPlanProposal,
        compact: bool,
        busy: bool,
    ) -> (View<Action>, u16) {
        let review = &self.dock.agenda.day_plan;
        let palette = appearance::prose().palette;
        let theme = appearance::theme();
        let accent = peel::Rgb::from_hex(palette.accent[4]);
        let neon = |size, color: u32, medium: bool| peel::TextStyle {
            font: if medium {
                appearance::neon_medium()
            } else {
                appearance::prose().code
            },
            size,
            foreground: Some(peel::Rgb::from_hex(color)),
            ..theme.body
        };
        let text = |key, value: String, style: peel::TextStyle, height: u16| {
            label(key, value)
                .control_style(ControlStyle {
                    text: style,
                    wrap_label: true,
                    line_height: Some(f64::from(style.size) * 1.5),
                    ..Default::default()
                })
                .height(height)
        };
        let info = "Using saved working hours and existing calendar commitments.";
        let info_height = if compact { 36 } else { 18 };
        let mut card = vec![
            spacer().height(16),
            text(
                "day-plan-review",
                format!("Review {} focus block(s)", proposal.blocks.len()),
                neon(13, palette.text[0], true),
                20,
            ),
            spacer().height(7),
            text(
                "day-plan-info",
                info.into(),
                neon(12, palette.text[3], false),
                info_height,
            ),
        ];
        const KEYS: [(Key, Key); 6] = [
            ("day-block-0", "day-title-0"),
            ("day-block-1", "day-title-1"),
            ("day-block-2", "day-title-2"),
            ("day-block-3", "day-title-3"),
            ("day-block-4", "day-title-4"),
            ("day-block-5", "day-title-5"),
        ];
        let lines = if clock_format::uses_24_hours() { 1 } else { 2 };
        let row_height = 8 + 18 * lines;
        for ((key, title), block) in KEYS.into_iter().zip(&proposal.blocks) {
            let time = |ms| {
                wall(EpochMs::saturating_from_f64(ms).as_millis())
                    .expect("proposed time today")
                    .format(clock_format::pattern())
                    .to_string()
            };
            let range = format!("{} to {}", time(block.start_at_ms), time(block.end_at_ms));
            card.push(spacer().height(8));
            card.push(
                row([
                    spacer().width(8),
                    text(key, range, neon(12, palette.accent[2], false), 18 * lines).width(105),
                    spacer().width(12),
                    text(
                        title,
                        block.task_title.clone(),
                        neon(12, palette.text[1], false),
                        18 * lines,
                    ),
                ])
                .gap(0)
                .padding_xy(0, 4)
                .height(row_height),
            );
        }
        let enabled = !proposal.blocks.is_empty() && !busy;
        let small = |key, title: &str, command, primary: bool| {
            let width = style::small_width(title);
            let control = button(key, title, edit(Edit::DayPlan(command)))
                .button_binding(&review.binding)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(if primary {
                            theme.window
                        } else {
                            peel::Rgb::from_hex(palette.text[0])
                        }),
                        ..appearance::small_action()
                    },
                    radius: 8,
                    ..Default::default()
                })
                .width(width)
                .height(28);
            if primary {
                control
                    .background(if enabled {
                        accent
                    } else {
                        appearance::overlay(theme.window, accent, 60)
                    })
                    .corner_radius(8)
                    .enabled(enabled)
            } else {
                control
            }
        };
        card.extend([
            spacer().height(8),
            row([
                spacer(),
                small("day-plan-cancel", "Cancel", Command::Cancel, false),
                spacer().width(8),
                small("day-plan-apply", "Apply plan", Command::Apply, true),
                spacer().width(style::LABEL_INSET),
            ])
            .gap(0)
            .height(28),
            spacer().height(17),
        ]);
        let blocks = u16::try_from(proposal.blocks.len()).expect("six focus blocks");
        let inner = 16 + 20 + 7 + info_height + blocks * (8 + row_height) + 8 + 28 + 17;
        let fill = appearance::overlay(theme.window, accent, 8);
        let border = appearance::overlay(fill, peel::Rgb::from_hex(palette.accent[3]), 25);
        let card = column([column(card)
            .gap(0)
            .padding_xy(16 - style::LABEL_INSET, 0)
            .background(fill)
            .corner_radius(11)])
        .gap(0)
        .padding(1)
        .background(border)
        .corner_radius(12)
        .height(inner + 2);
        (card, inner + 2)
    }
}
