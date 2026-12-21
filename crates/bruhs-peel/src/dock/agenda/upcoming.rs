use super::*;

const KEYS: [(Key, Key); 3] = [
    ("meeting-next-0", "meeting-time-0"),
    ("meeting-next-1", "meeting-time-1"),
    ("meeting-next-2", "meeting-time-2"),
];

struct Visit {
    id: Arc<str>,
    title: String,
    read_only: bool,
    when: String,
}

pub(super) struct Upcoming {
    from: i64,
    until: i64,
    clock: &'static str,
    rows: Vec<Visit>,
}

impl Agenda {
    pub(super) fn prepare_upcoming(&mut self) {
        let now = self.planning_now().as_millis();
        let pattern = bruhs_ui::clock_format::pattern();
        if self
            .upcoming
            .as_ref()
            .is_some_and(|s| s.clock == pattern && (s.from..s.until).contains(&now))
        {
            return;
        }
        let Some(today) = wall(now).map(|t| t.date()) else {
            return;
        };
        let midnight = |days| instant(cal::at_hour(today + Span::days(days), 0));
        let limit = midnight(2);
        let mut next = Vec::with_capacity(KEYS.len());
        for (events, read_only) in [
            (self.events.as_slice(), false),
            (self.provider.as_slice(), true),
        ] {
            for event in events {
                if event.all_day || event.id.is_empty() {
                    continue;
                }
                let Some((start, end)) = instants(event) else {
                    continue;
                };
                if end <= now || start >= limit {
                    continue;
                }
                let order = (start, &event.title, &event.id);
                let slot = next.partition_point(|(key, _, _)| *key <= order);
                if slot < KEYS.len() {
                    if next.len() == KEYS.len() {
                        next.pop();
                    }
                    next.insert(slot, (order, end, read_only));
                }
            }
        }
        let mut until = midnight(1);
        let mut rows = Vec::with_capacity(next.len());
        for ((start, title, id), end, read_only) in next {
            let Some(time) = wall(start) else { continue };
            until = until.min(if start > now { start } else { end });
            let clock = time.format(pattern);
            let when = if start <= now {
                "Now".to_owned()
            } else if time.date() == today {
                clock.to_string()
            } else {
                format!("{} {clock}", time.format("%a"))
            };
            rows.push(Visit {
                id: Arc::from(id.as_str()),
                title: title.clone(),
                read_only,
                when,
            });
        }
        self.upcoming = Some(Upcoming {
            from: now,
            clock: pattern,
            until,
            rows,
        });
    }

    pub(super) fn coming_up(&self, body: &mut Vec<View<Action>>) {
        let Some(upcoming) = &self.upcoming else {
            return;
        };
        let muted = || ControlStyle {
            text: appearance::small_action(),
            ..Default::default()
        };
        let heading = style::section("meeting-upcoming", "Coming up", 11, 36);
        if upcoming.rows.is_empty() {
            body.push(
                column([
                    heading,
                    row([
                        spacer().width(6),
                        label(
                            "meeting-upcoming-empty",
                            "Nothing on the calendar through tomorrow.",
                        )
                        .control_style(ControlStyle {
                            text: peel::TextStyle {
                                size: 12,
                                foreground: Some(peel::Rgb::from_hex(
                                    appearance::prose().palette.text[4],
                                )),
                                ..appearance::prose().body
                            },
                            wrap_label: true,
                            line_height: Some(18.),
                            ..Default::default()
                        })
                        .height(36),
                    ])
                    .gap(0)
                    .height(36),
                    spacer().height(6),
                ])
                .gap(0)
                .height(78),
            );
            return;
        }
        body.push(heading);
        let controls = appearance::controls();
        for ((key, time_key), visit) in KEYS.into_iter().zip(&upcoming.rows) {
            let action = edit(Edit::Upcoming {
                id: visit.id.clone(),
                read_only: visit.read_only,
            });
            let open = controls.sidebar_action(key, &visit.title, icons::CALENDAR, action, false);
            let when = &visit.when;
            let width = if when.len() <= 5 {
                52
            } else if when.len() <= 9 {
                76
            } else {
                98
            };
            let time = label(time_key, when)
                .width(width)
                .control_style(ControlStyle {
                    trailing: true,
                    ..muted()
                });
            body.push(row([open, time]).height(32).gap(2).center_items());
        }
    }
}

#[test]
fn upcoming_replaces_finished_events_and_relabels_tomorrow_after_midnight() {
    let date = Date::new(2026, 5, 12).unwrap();
    let at = |hour| instant(cal::at_hour(date, 0) + Span::hours(hour));
    let mut agenda = Agenda {
        events: Arc::new(
            [48, 29, 27, 25, 23]
                .into_iter()
                .map(|hour| Appointment {
                    id: hour.to_string(),
                    title: format!("Event {hour}"),
                    start_at_ms: Some(at(hour)),
                    end_at_ms: Some(at(hour + 1)),
                    ..Default::default()
                })
                .collect(),
        ),
        ..Default::default()
    };
    let mut show = |hour| {
        agenda.test_now = Some(EpochMs::new(at(hour)).unwrap());
        agenda.prepare_upcoming();
        agenda
            .upcoming
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .map(|v| (v.title.clone(), v.when.clone()))
            .collect::<Vec<_>>()
    };
    let before = show(22);
    assert_eq!(before.len(), 3);
    assert_eq!(before[2].0, "Event 27");
    assert!(before[1].1.starts_with("Wed "));
    assert_eq!(show(23)[0].1, "Now");
    let midnight = show(24);
    assert_eq!(midnight[0].0, "Event 25");
    assert!(!midnight[0].1.starts_with("Wed "));
    assert_eq!(show(26)[2].0, "Event 48");
    assert_eq!(show(22), before);
}

impl Agenda {
    pub(in crate::dock) fn visible_invitations(&self) -> &[Appointment] {
        &self.provider
    }
}

impl Sidebar {
    pub(in crate::dock) fn open_event_record(
        &mut self,
        id: &str,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        let agenda = &self.dock.agenda;
        let mut matches = agenda
            .events
            .iter()
            .map(|event| (event, false))
            .chain(agenda.provider.iter().map(|event| (event, true)))
            .filter(|(event, _)| event.id == id);
        let (event, read_only) = matches.next().ok_or("This event is no longer available.")?;
        if matches.next().is_some() {
            return Err("Multiple events have this ID.".into());
        }
        let mut form = EventForm::from(event, read_only).ok_or("This event has invalid times.")?;
        form.bind(agenda, &self.dock.board.items, None, None);
        self.dock.agenda.anchor = times(event).expect("validated event").0.date();
        self.enter_agenda(false, cx);
        self.dock.agenda.begin(Form::Event(form), cx);
        Ok(())
    }
}
