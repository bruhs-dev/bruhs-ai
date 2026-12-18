use super::{appearance, shelf, Action, EpochMs, Sidebar};
use bruhs_models::logic::sidebar::{
    custom_snooze_until, SnoozeUnit, SnoozeWhen, SNOOZE_CUSTOM_LABEL, SNOOZE_CUSTOM_TITLE,
};
use bruhs_ui::snooze::{available, local_datetime_ms, presets, Choice};
use peel::{button, column, input, label, list_box, row, Context, Dialog, Item, Rect, Rows, View};
use std::{collections::HashMap, time::Duration};

mod calendar;

const TIMER: &str = "next-snooze";
const CUSTOM: u64 = bruhs_ui::snooze::MAX_OPTIONS as u64;

#[derive(Default)]
pub(super) struct State {
    pub environment: Option<Vec<Choice>>,
    pub projects: HashMap<String, Vec<Choice>>,
    pub settings_roots: HashMap<u64, String>,
    menu: Option<Menu>,
    deadline: Option<i64>,
}

impl State {
    pub fn open(&self) -> bool {
        self.menu.is_some()
    }

    pub fn custom(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.custom.is_some())
    }
}

struct Menu {
    key: u64,
    anchor: Option<Rect>,
    rows: Rows,
    targets: HashMap<u64, Target>,
    custom: Option<Form>,
}

enum Target {
    Preset(SnoozeWhen),
    Saved(Choice),
}

impl Target {
    fn until(&self, now: i64) -> Option<i64> {
        match self {
            Self::Saved(choice) => choice.until(now),
            Self::Preset(when) => presets(now)
                .into_iter()
                .find(|p| p.when == *when)
                .map(|p| p.until_ms),
        }
    }
}

#[derive(Clone)]
pub(super) enum Event {
    Open(u64),
    Choose(u64),
    Close,
    ToggleCalendar,
    Calendar(calendar::Edit),
    Date(String),
    Amount(String),
    Unit(SnoozeUnit),
    Submit,
    Deadline,
}

struct Form {
    calendar: Option<calendar::Calendar>,
    when: String,
    amount: String,
    unit: SnoozeUnit,
    invalid: bool,
}

impl Form {
    fn view(&self) -> View<Action> {
        let palette = appearance::prose().palette;
        if let Some(calendar) = &self.calendar {
            return calendar.view(&self.when);
        }
        let close = Action::Snooze(Event::Close);
        let units = SnoozeUnit::ALL.map(|unit| {
            button(
                unit.label(),
                unit.label(),
                Action::Snooze(Event::Unit(unit)),
            )
            .enabled(self.unit != unit)
        });
        column([
            label("snooze-when-label", "Date and time"),
            row([
                input("snooze-when", "YYYY-MM-DDTHH:MM", &self.when, |s| {
                    Action::Snooze(Event::Date(s))
                })
                .on_cancel(close.clone()),
                button(
                    "snooze-calendar",
                    "Calendar",
                    Action::Snooze(Event::ToggleCalendar),
                )
                .width(96),
            ])
            .height(32),
            label("snooze-duration", "Or a duration"),
            row([
                input("snooze-amount", "Snooze amount", &self.amount, |s| {
                    Action::Snooze(Event::Amount(s))
                })
                .on_cancel(close)
                .width(96),
                row(units).gap(2),
            ])
            .height(32),
            label(
                "snooze-error",
                if self.invalid {
                    "Choose a future time or a positive duration."
                } else {
                    ""
                },
            ),
            button("snooze-submit", "Snooze", Action::Snooze(Event::Submit))
                .height(32)
                .background(peel::Rgb::from_hex(palette.accent[4]))
                .corner_radius(8)
                .control_style(peel::ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(palette.surface[0])),
                        ..appearance::small_action()
                    },
                    ..Default::default()
                }),
        ])
    }
}

impl Sidebar {
    pub(super) fn arm_snooze(&mut self, cx: &mut Context<Action>) {
        let next = self
            .threads
            .values()
            .filter_map(|t| t.shelf.snoozed_until_ms)
            .filter(|&until| until > self.now.as_millis())
            .min();
        if self.snooze.deadline == next {
            return;
        }
        self.snooze.deadline = next;
        if let Some(until) = next {
            let ms = until.saturating_sub(EpochMs::now().as_millis()).max(0);
            cx.after(
                TIMER,
                Duration::from_millis(ms.cast_unsigned()),
                Action::Snooze(Event::Deadline),
            );
        } else {
            cx.cancel(TIMER);
        }
    }

    fn open_snooze(&mut self, key: u64, cx: &mut Context<Action>) {
        let thread = &self.threads[self.id(key)];
        let scope = self
            .snooze
            .settings_roots
            .get(&key)
            .map_or_else(|| thread.reply.project_path(), String::as_str);
        let choices = self
            .snooze
            .projects
            .get(scope)
            .or(self.snooze.environment.as_ref());
        let now = EpochMs::now().as_millis();
        let mut items = Vec::new();
        let mut targets = HashMap::new();
        if let Some(choices) = choices {
            for (slot, choice) in available(choices, now) {
                let id = slot as u64;
                items.push(Item::new(id, choice.label("%H:%M")));
                targets.insert(id, Target::Saved(choice.clone()));
            }
        } else {
            for (id, preset) in (0..).zip(presets(now)) {
                items.push(Item::new(id, preset.label));
                targets.insert(id, Target::Preset(preset.when));
            }
        }
        items.push(Item::new(CUSTOM, SNOOZE_CUSTOM_LABEL));
        cx.select("snooze-options", items[0].id);
        self.snooze.menu = Some(Menu {
            key,
            anchor: cx
                .menu_anchor()
                .or_else(|| self.snooze.menu.as_ref().filter(|m| m.key == key)?.anchor),
            rows: Rows::new(items).expect("distinct snooze choices"),
            targets,
            custom: None,
        });
        cx.focus("snooze-options");
    }

    pub(super) fn snooze_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Deadline => {
                self.snooze.deadline = None;
                self.now = EpochMs::now();
                self.refresh_shelves();
                self.arm_snooze(cx);
                return;
            }
            Event::Open(key) => return self.open_snooze(key, cx),
            Event::Close => {
                self.snooze.menu = None;
                cx.focus("threads");
                return;
            }
            _ => {}
        }
        let Some(menu) = &mut self.snooze.menu else {
            return;
        };
        let key = menu.key;
        let now = EpochMs::now();
        let until = if let Some(form) = &mut menu.custom {
            let submit = matches!(event, Event::Submit);
            match event {
                Event::ToggleCalendar => {
                    if form.calendar.take().is_none() {
                        form.calendar = Some(calendar::Calendar::new(&form.when));
                        cx.focus("snooze-hour");
                    } else {
                        cx.focus("snooze-when");
                    }
                }
                Event::Calendar(edit) => {
                    if let Some(calendar) = &mut form.calendar {
                        calendar.update(edit, &mut form.when);
                    }
                }
                Event::Date(s) => form.when = s,
                Event::Amount(s) => form.amount = s,
                Event::Unit(unit) => form.unit = unit,
                Event::Submit => {}
                _ => return,
            }
            form.invalid = false;
            if !submit {
                return;
            }
            let Some(until) = custom_snooze_until(
                now.as_millis(),
                &form.amount,
                form.unit,
                local_datetime_ms(&form.when),
            ) else {
                form.invalid = true;
                return;
            };
            until
        } else {
            let Event::Choose(id) = event else { return };
            if id == CUSTOM {
                menu.custom = Some(Form {
                    calendar: None,
                    when: String::new(),
                    amount: String::new(),
                    unit: SnoozeUnit::Hours,
                    invalid: false,
                });
                cx.focus("snooze-when");
                return;
            }
            let Some(target) = menu.targets.get(&id) else {
                return;
            };
            let Some(until) = target.until(now.as_millis()) else {
                return self.open_snooze(key, cx);
            };
            until
        };
        self.now = now;
        self.snooze.menu = None;
        cx.emit(Action::Shelf(key, shelf::Change::Snooze(until)));
        cx.focus("threads");
    }

    pub(super) fn snooze_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let menu = self.snooze.menu.as_ref()?;
        let calendar = menu
            .custom
            .as_ref()
            .is_some_and(|form| form.calendar.is_some());
        let close = Action::Snooze(if calendar {
            Event::ToggleCalendar
        } else {
            Event::Close
        });
        let (title, body, width, height): (_, _, f64, f64) = if let Some(form) = &menu.custom {
            (
                SNOOZE_CUSTOM_TITLE,
                form.view(),
                448.,
                if calendar { 380. } else { 262. },
            )
        } else {
            let list = list_box("snooze-options", "Snooze", menu.rows.clone(), |id| {
                Action::Snooze(Event::Choose(id))
            })
            .wrap_navigation();
            let count = f64::from(u8::try_from(menu.rows.items().len()).expect("bounded menu"));
            if menu.anchor.is_some() {
                ("Snooze", list, 208., 62. + 30. * count)
            } else {
                ("Snooze", list, 300., 82. + 36. * count)
            }
        };
        let width = width.min((bounds.width - 24.).max(0.));
        let height = height.min((bounds.height - 24.).max(0.));
        let (x, y) = if let Some(card) = menu.anchor.filter(|_| menu.custom.is_none()) {
            use bruhs_models::logic::menu::{menu_origin, MenuRect};
            let size = f64::from(bruhs_ui::tokens::CONTROL_XS_PX);
            menu_origin(
                MenuRect {
                    left: card.x + card.width - 16. - size,
                    top: card.y + 8.,
                    width: size,
                    height: size,
                },
                (width, height),
                (bounds.width, bounds.height),
            )
        } else {
            ((bounds.width - width) / 2., (bounds.height - height) / 2.)
        };
        let panel = column([
            row([
                label("snooze-title", title),
                button("snooze-close", "Close", close.clone()).width(68),
            ])
            .center_items()
            .height(32),
            body,
        ]);
        let body = if menu.custom.is_some() {
            appearance::modal_panel(panel.padding(15))
        } else {
            let (padding, surface) = if menu.anchor.is_some() {
                (8, 3)
            } else {
                (12, 1)
            };
            panel
                .padding(padding)
                .background(peel::Rgb::from_hex(
                    appearance::prose().palette.surface[surface],
                ))
                .corner_radius(8)
        };
        Some(Dialog {
            bounds: Rect {
                width,
                height,
                x,
                y,
            },
            body,
            dismiss: close,
        })
    }
}
