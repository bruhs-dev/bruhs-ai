use super::*;
use bruhs_models::num::ToIntSaturating;
use bruhs_models::{logic::booking::*, SchedulingLink, SchedulingPreferences};
use peel::{input, Rgb, TextStyle};

const CHANGED: &str = "That time is no longer available. Check the updated times.";
const SLOTS: [Key; BOOKING_SLOT_COUNT] = [
    "booking-slot-0",
    "booking-slot-1",
    "booking-slot-2",
    "booking-slot-3",
    "booking-slot-4",
    "booking-slot-5",
];

#[derive(Clone)]
pub(crate) enum Command {
    Expand(bool),
    Title(String),
    Duration(String),
    Create,
    Open(u64),
    Name(String),
    Book(Arc<[(i64, i64)]>, usize),
    Back,
}
fn act(command: Command) -> Action {
    edit(Edit::Booking(command))
}

struct Visit {
    link: Option<SchedulingLink>,
    name: String,
    times: Arc<[(i64, i64)]>,
    changed: bool,
    booked: Option<String>,
}

pub(super) struct Links {
    title: String,
    duration: String,
    error: Option<&'static str>,
    pub(super) expanded: bool,
    visit: Option<Visit>,
    rows: std::cell::OnceCell<Rows>,
}

impl Default for Links {
    fn default() -> Self {
        Self {
            title: String::new(),
            duration: "30".into(),
            error: None,
            expanded: false,
            visit: None,
            rows: Default::default(),
        }
    }
}

impl Links {
    pub(super) fn visiting(&self) -> bool {
        self.visit.is_some()
    }
    pub(super) fn leave(&mut self) {
        self.visit = None;
        self.expanded = false;
    }
    pub(super) const HEIGHT: f64 = 108. + 76. + 48.;
    pub(super) const SAVED_HEIGHT: f64 = 78.;
    pub(super) fn toggle(&self, open: bool) -> View<Action> {
        button(
            "booking-toggle",
            if open {
                "Scheduling links"
            } else {
                "Back to planning"
            },
            act(Command::Expand(open)),
        )
        .height(28)
    }
    pub(super) fn panel(&self, prefs: &SchedulingPreferences) -> View<Action> {
        let mut body = vec![self.toggle(false)];
        self.controls(prefs, &mut body);
        body.push(spacer());
        column(body).padding(12).gap(4).width(264)
    }
    pub(super) fn controls(&self, prefs: &SchedulingPreferences, body: &mut Vec<View<Action>>) {
        body.push(label("booking-heading", "Scheduling links"));
        body.push(input("booking-title", "Product review", &self.title, |v| {
            act(Command::Title(v))
        }));
        body.push(
            row([
                input("booking-duration", "Minutes", &self.duration, |v| {
                    act(Command::Duration(v))
                })
                .on_submit(act(Command::Create)),
                button("booking-create", "Create link", act(Command::Create))
                    .enabled(!self.title.trim().is_empty())
                    .width(108),
            ])
            .height(32),
        );
        if let Some(message) = self.error {
            body.push(
                label("booking-error", message)
                    .control_style(ControlStyle {
                        text: appearance::small_label(),
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(44),
            );
        }
        if !prefs.links.is_empty() {
            let rows = self
                .rows
                .get_or_init(|| {
                    Rows::new((0..).zip(&prefs.links).map(|(id, l)| {
                        Item::new(id, format!("{}, {} min", l.title, l.duration_minutes))
                            .detail(format!("#/book/{}", l.slug))
                    }))
                    .expect("sequential link indices")
                })
                .clone();
            body.push(
                list_box("booking-links", "Scheduling links", rows, |id| {
                    act(Command::Open(id))
                })
                .without_default_selection()
                .height(72),
            );
        }
    }
    pub(super) fn rail_section(&self, prefs: &SchedulingPreferences, body: &mut Vec<View<Action>>) {
        use super::style::{heading, inset, note, small_button, Kind, RAIL_CONTENT};
        let field = |view: View<Action>| {
            view.control_style(ControlStyle {
                text_padding: Some((10, 16)),
                ..appearance::field_style(false, None)
            })
            .height(32)
        };
        body.extend([
            heading("booking-heading", "Scheduling links"),
            spacer().height(6),
            inset(
                field(input("booking-title", "Product review", &self.title, |v| {
                    act(Command::Title(v))
                })),
                32,
            ),
            spacer().height(6),
            inset(
                row([
                    field(
                        input("booking-duration", "Minutes", &self.duration, |v| {
                            act(Command::Duration(v))
                        })
                        .on_submit(act(Command::Create)),
                    ),
                    small_button(
                        "booking-create",
                        "Create link",
                        act(Command::Create),
                        Kind::Soft,
                        !self.title.trim().is_empty(),
                    )
                    .height(32),
                ])
                .gap(6),
                32,
            ),
        ]);
        if let Some(message) = self.error {
            body.push(spacer().height(6));
            body.push(note(
                "booking-error",
                message,
                appearance::prose().palette.text[4],
                RAIL_CONTENT,
            ));
        }
        if !prefs.links.is_empty() {
            let rows = self
                .rows
                .get_or_init(|| {
                    Rows::new((0..).zip(&prefs.links).map(|(id, l)| {
                        Item::new(id, format!("{}, {} min", l.title, l.duration_minutes))
                            .detail(format!("#/book/{}", l.slug))
                    }))
                    .expect("sequential link indices")
                })
                .clone();
            body.push(spacer().height(6));
            body.push(
                list_box("booking-links", "Scheduling links", rows, |id| {
                    act(Command::Open(id))
                })
                .without_default_selection()
                .height(72),
            );
        }
    }
    fn new_link(&self) -> Result<SchedulingLink, &'static str> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("Give the scheduling link a title.");
        }
        let minutes = self
            .duration
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| (15..=480).contains(n))
            .ok_or("Enter a duration from 15 to 480 minutes.")?;
        Ok(SchedulingLink::new(title, minutes))
    }
}

fn offered(
    preferences: &SchedulingPreferences,
    link: &SchedulingLink,
    local: &[Appointment],
    provider: &[Appointment],
    now: i64,
) -> Vec<(i64, i64)> {
    available_booking_slots_for_intervals(
        preferences,
        link,
        local.iter().chain(provider).filter_map(instants),
        now,
        offset,
    )
}

impl Sidebar {
    pub(super) fn booking(&mut self, command: Command, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        let now = a.planning_now().as_millis();
        let links = &mut a.links;
        if let Some(visit) = &mut links.visit {
            match command {
                Command::Back => {
                    links.visit = None;
                    links.expanded = true;
                    cx.focus("agenda-new");
                }
                Command::Name(name) if visit.booked.is_none() => visit.name = name,
                Command::Book(times, i)
                    if visit.booked.is_none() && Arc::ptr_eq(&visit.times, &times) =>
                {
                    let (Some(link), Some(&slot)) = (&visit.link, visit.times.get(i)) else {
                        return;
                    };
                    if booking_link(&a.preferences, &link.slug) != Some(link) {
                        visit.link = None;
                        cx.announce(BOOKING_UNAVAILABLE_DETAIL);
                        cx.focus("booking-back");
                        return;
                    }
                    let current = offered(&a.preferences, link, &a.events, &a.provider, now);
                    if !current.contains(&slot) {
                        visit.times = current.into();
                        visit.changed = true;
                        cx.announce(CHANGED);
                        cx.focus(if visit.times.is_empty() {
                            "booking-back"
                        } else {
                            "booking-name"
                        });
                        return;
                    }
                    let event = booking_event(
                        link,
                        &visit.name,
                        slot,
                        Uuid::new_v4().to_string(),
                        EpochMs::now().as_millis(),
                    );
                    let start = EpochMs::saturating_from_f64(event.start_at_ms).as_millis();
                    let end = EpochMs::saturating_from_f64(event.end_at_ms).as_millis();
                    let (Some(s), Some(e)) = (wall(start), wall(end)) else {
                        return;
                    };
                    let record = Appointment {
                        id: event.id,
                        title: event.title,
                        color: event.color,
                        notes: event.notes,
                        start_at: s.format(STORED).to_string(),
                        end_at: e.format(STORED).to_string(),
                        start_at_ms: Some(start),
                        end_at_ms: Some(end),
                        all_day: false,
                    };
                    if let Some(copy) = &mut self.workspace_copy {
                        copy.save_agenda("calendar_events", &record.id, Some(&record), cx);
                    }
                    Arc::make_mut(&mut a.events).insert(0, record);
                    visit.booked = Some(booking_slot_label(slot.0, offset));
                    a.refresh(false, &self.dock.board.items);
                    self.schedule_checkpoint(cx, false);
                    cx.focus("booking-back");
                }
                _ => {}
            }
            return;
        }
        match command {
            Command::Expand(show) => {
                links.expanded = show;
                cx.focus(if show {
                    "booking-title"
                } else {
                    "booking-toggle"
                });
            }
            Command::Title(v) => {
                links.title = v;
                links.error = None;
            }
            Command::Duration(v) => {
                links.duration = v;
                links.error = None;
            }
            Command::Create => {
                let link = match links.new_link() {
                    Ok(link) => link,
                    Err(message) => {
                        links.error = Some(message);
                        return;
                    }
                };
                Arc::make_mut(&mut a.preferences).add_link(link, EpochMs::now().as_millis());
                links.rows.take();
                links.title.clear();
                links.error = None;
                if let Some(copy) = &mut self.workspace_copy {
                    copy.save_schedule(a.preferences.clone(), cx);
                }
                self.schedule_checkpoint(cx, false);
                cx.focus("booking-title");
            }
            Command::Open(id) => {
                let Some(selected) = usize::try_from(id)
                    .ok()
                    .and_then(|i| a.preferences.links.get(i))
                else {
                    return;
                };
                let link = booking_link(&a.preferences, &selected.slug).cloned();
                let times = link.as_ref().map_or_else(Vec::new, |link| {
                    offered(&a.preferences, link, &a.events, &a.provider, now)
                });
                cx.focus(if link.is_some() {
                    "booking-name"
                } else {
                    "booking-back"
                });
                a.drawer = false;
                links.visit = Some(Visit {
                    link,
                    name: String::new(),
                    times: times.into(),
                    changed: false,
                    booked: None,
                });
            }
            _ => {}
        }
    }

    pub(super) fn booking_page(&self, bounds: Rect) -> Option<View<Action>> {
        let visit = self.dock.agenda.links.visit.as_ref()?;
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let surface = appearance::overlay(theme.window, theme.surface, 65);
        let ink = Rgb::from_hex(if theme.dark { 0xa1cbff } else { 0x214d7c });
        let mut body = vec![
            button("booking-back", BOOKING_BACK, act(Command::Back))
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    text_padding: Some((0, 0)),
                    ..Default::default()
                })
                .width(184)
                .height(24),
            spacer().height(4),
            label("booking-eyebrow", BOOKING_EYEBROW.to_uppercase())
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 12,
                        foreground: Some(Rgb::from_hex(palette.accent[3])),
                        ..appearance::small_action()
                    },
                    ..Default::default()
                })
                .height(16),
        ];
        let detail = |key, text: String| {
            label(key, text)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 13,
                        ..theme.secondary
                    },
                    wrap_label: true,
                    ..Default::default()
                })
                .height(44)
        };
        if let Some(link) = &visit.link {
            body.push(
                heading("booking-heading", &link.title)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 20,
                            ..theme.heading
                        },
                        ..Default::default()
                    })
                    .height(26),
            );
            body.push(detail("booking-length", booking_duration_line(link)));
            if let Some(time) = &visit.booked {
                let copy = self.workspace_copy.as_ref();
                let live = self.live.as_ref();
                let failed =
                    copy.is_some_and(|c| c.failed()) || live.is_some_and(|l| l.failed_save());
                let pending = copy.is_some_and(|c| c.saving()) || live.is_some_and(|l| l.saving());
                let message = if failed {
                    BOOKING_NOT_SAVED.into()
                } else if pending {
                    BOOKING_SAVING.into()
                } else {
                    booking_confirmation(time)
                };
                body.push(detail("booking-status", message));
                if let Some(copy) = copy.filter(|_| failed) {
                    body.push(copy.notice());
                }
                if live.is_some_and(|l| l.failed_save()) {
                    body.push(button("retry-save", "Retry", Action::RetrySave));
                }
            } else {
                body.push(input(
                    "booking-name",
                    BOOKING_NAME_PLACEHOLDER,
                    &visit.name,
                    |v| act(Command::Name(v)),
                ));
                if visit.changed {
                    body.push(detail("booking-changed", CHANGED.into()));
                }
                if visit.times.is_empty() {
                    body.push(detail("booking-no-slots", BOOKING_NO_SLOTS.into()));
                }
                body.push(spacer().height(4));
                let slots = SLOTS.into_iter().zip(visit.times.iter()).enumerate().map(
                    |(i, (key, slot))| {
                        let label = booking_slot_label(slot.0, offset);
                        button(key, &label, act(Command::Book(visit.times.clone(), i)))
                            .control_style(ControlStyle {
                                text: TextStyle {
                                    foreground: Some(ink),
                                    size: 13,
                                    ..theme.body
                                },
                                fill: Some(Rgb::from_hex(palette.surface[2])),
                                border: Some(Rgb::from_hex(palette.surface[3])),
                                text_padding: Some((12, 0)),
                                radius: 4,
                                accessibility_label: Some(format!("Book {label}")),
                                ..Default::default()
                            })
                    },
                );
                if bounds.width < bruhs_models::logic::layout::SM_BREAKPOINT {
                    body.extend(slots.map(|slot| slot.height(44)));
                } else {
                    let mut slots = slots;
                    while let Some(first) = slots.next() {
                        body.push(
                            row([first, slots.next().unwrap_or_else(spacer)])
                                .gap(8)
                                .height(44),
                        );
                    }
                }
            }
        } else {
            body.push(heading("booking-unavailable", BOOKING_UNAVAILABLE_TITLE));
            body.push(detail(
                "booking-unavailable-detail",
                BOOKING_UNAVAILABLE_DETAIL.into(),
            ));
        }
        let page = column(body)
            .gap(8)
            .padding(20)
            .background(surface)
            .corner_radius(4);
        let height = page.natural_height().ceil().to_u16_saturating();
        let card = if bounds.width >= 608. {
            row([spacer(), page.width(576), spacer()])
        } else {
            page
        };
        Some(
            column([card.height(height), spacer()])
                .padding_xy(16, 40)
                .gap(0)
                .scroll_y_fit("booking-page")
                .scroll_label("Book a meeting")
                .background(theme.window),
        )
    }
}

#[cfg(test)]
mod tests;
