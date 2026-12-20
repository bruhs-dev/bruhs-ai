use super::{appearance, shelf, Action, EpochMs, Sidebar};
use bruhs_models::logic::sidebar::{
    custom_snooze_until, SnoozeUnit, SnoozeWhen, SNOOZE_CUSTOM_LABEL, SNOOZE_CUSTOM_TITLE,
};
use bruhs_ui::snooze::{available, local_datetime_ms, presets, Choice};
use peel::{button, column, input, label, list_box, row, Context, Dialog, Item, Rect, Rows, View};
use std::{collections::HashMap, time::Duration};

mod calendar;

const TIMER: &str = "next-snooze";
const MENU_ROW: u16 = 32;

fn menu_text() -> peel::TextStyle {
    peel::TextStyle {
        foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[1])),
        ..appearance::small_label()
    }
}

fn menu_icon(key: peel::Key, path: &str) -> View<()> {
    label(key, "")
        .control_style(peel::ControlStyle {
            text: peel::TextStyle {
                foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[3])),
                ..appearance::small_label()
            },
            svg: Some(appearance::icon(path, "").bytes),
            svg_size: Some(16),
            ..Default::default()
        })
        .width(16)
        .height(16)
}

fn menu_row(item: &Item, _: peel::Theme) -> View<()> {
    let icon = if item.id == CUSTOM {
        menu_icon("snooze-custom-icon", bruhs_ui::icons::CALENDAR)
    } else {
        peel::spacer().width(16)
    };
    column([
        peel::spacer().height(5),
        row([
            icon,
            label("snooze-choice", item.label.as_ref()).control_style(peel::ControlStyle {
                text: menu_text(),
                ..Default::default()
            }),
        ])
        .gap(8)
        .padding_xy(8, 0)
        .center_items(),
    ])
    .gap(0)
}

fn menu_panel(list: View<Action>, back: bool) -> View<Action> {
    let palette = appearance::prose().palette;
    let surface = peel::Rgb::from_hex(palette.surface[3]);
    let mut body = Vec::with_capacity(3);
    if back {
        body.push(
            button("snooze-back", "Back", Action::Snooze(Event::Back))
                .control_style(peel::ControlStyle {
                    text: menu_text(),
                    svg: Some(appearance::tinted_icon(
                        bruhs_ui::icons::CHEVRON_LEFT,
                        peel::Rgb::from_hex(palette.text[3]),
                    )),
                    preserve_svg_color: true,
                    svg_size: Some(16),
                    svg_spacing: 8,
                    text_padding: Some((8, 0)),
                    leading: true,
                    ..Default::default()
                })
                .accessibility("Back to thread actions")
                .height(MENU_ROW),
        );
        body.push(
            column([peel::spacer().height(1).background(appearance::overlay(
                surface,
                peel::Rgb(255, 255, 255),
                10,
            ))])
            .padding_xy(0, 4)
            .height(9),
        );
    }
    body.push(list);
    column([column(body)
        .gap(0)
        .padding(4)
        .background(surface)
        .corner_radius(7)])
    .padding(1)
    .background(appearance::overlay(surface, peel::Rgb(255, 255, 255), 15))
    .corner_radius(8)
}
const CUSTOM: u64 = bruhs_ui::snooze::MAX_OPTIONS as u64;

#[derive(Default)]
pub(super) struct State {
    pub environment: Option<Vec<Choice>>,
    pub projects: HashMap<String, Vec<Choice>>,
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

    pub fn anchored_row(&self) -> Option<u64> {
        self.menu
            .as_ref()
            .filter(|menu| menu.anchor.is_some() && menu.custom.is_none())
            .map(|menu| menu.key)
    }
}

#[derive(Clone, Copy)]
enum Anchor {
    Menu(Rect),
    Quick(Rect),
}

impl Anchor {
    fn opener(self) -> bruhs_models::logic::menu::MenuRect {
        use bruhs_models::logic::menu::MenuRect;
        match self {
            Self::Menu(card) => {
                let size = f64::from(bruhs_ui::tokens::CONTROL_XS_PX);
                MenuRect {
                    left: card.x + card.width - 23. - size,
                    top: card.y + 9.,
                    width: size,
                    height: size,
                }
            }
            Self::Quick(button) => MenuRect {
                left: button.x,
                top: button.y,
                width: button.width,
                height: button.height,
            },
        }
    }
}

struct Menu {
    key: u64,
    anchor: Option<Anchor>,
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
    Back,
    ToggleCalendar,
    Calendar(calendar::Edit),
    Date(String),
    Amount(String),
    Unit(SnoozeUnit),
    Submit,
    Deadline,
    Resumed(u64),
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
            return calendar.view(&self.when).padding(15);
        }
        let controls = appearance::controls();
        let surface = controls.modal_surface();
        let field = appearance::field_style(false, Some(surface));
        let close = Action::Snooze(Event::Close);
        let caption = |key, text| {
            label(key, text)
                .control_style(peel::ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::prose().strong,
                        foreground: Some(peel::Rgb::from_hex(palette.text[0])),
                        ..appearance::prose().body
                    },
                    ..Default::default()
                })
                .height(16)
        };
        let when = column([row([
            peel::spacer().width(3),
            button(
                "snooze-calendar",
                "Calendar",
                Action::Snooze(Event::ToggleCalendar),
            )
            .width(if cfg!(target_os = "macos") { 30 } else { 96 })
            .height(30)
            .icon(appearance::icon(bruhs_ui::icons::CALENDAR, "").bytes),
            input("snooze-when", "YYYY-MM-DDTHH:MM", &self.when, |s| {
                Action::Snooze(Event::Date(s))
            })
            .plain_field()
            .height(16)
            .on_cancel(close.clone()),
        ])
        .gap(0)
        .center_items()
        .background(field.fill.unwrap_or(surface))
        .corner_radius(7)])
        .padding(1)
        .background(field.border.unwrap_or(surface))
        .corner_radius(8);
        let units = SnoozeUnit::ALL.map(|unit| {
            (
                unit.label(),
                unit.label(),
                Action::Snooze(Event::Unit(unit)),
                self.unit == unit,
            )
        });
        let duration = row([
            input("snooze-amount", "Snooze amount", &self.amount, |s| {
                Action::Snooze(Event::Amount(s))
            })
            .on_cancel(close)
            .width(96),
            controls.segmented("snooze-unit", surface, units),
        ])
        .gap(8)
        .height(32);
        let mut body = vec![
            peel::spacer().height(20),
            caption("snooze-when-label", "Date and time"),
            peel::spacer().height(9),
            row([when]).padding_xy(2, 0).height(32),
            peel::spacer().height(16),
            caption("snooze-duration", "Or a duration"),
            peel::spacer().height(8),
            duration.padding_xy(2, 0),
            peel::spacer().height(12),
        ];
        if self.invalid {
            body.extend([
                label(
                    "snooze-error",
                    "Choose a future time or a positive duration.",
                )
                .height(16),
                peel::spacer().height(8),
            ]);
        }
        body.push(
            row([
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
            .padding_xy(2, 0)
            .height(32),
        );
        column(body).gap(0).padding_xy(14, 0)
    }

    fn height(&self) -> f64 {
        if self.calendar.is_some() {
            399.
        } else if self.invalid {
            285.
        } else {
            261.
        }
    }
}

fn dialog_header(title: &str, close: Action) -> View<Action> {
    let rule = appearance::pane_border(appearance::controls().modal_surface());
    column([
        row([
            column([
                peel::spacer().height(6),
                label("snooze-title", title)
                    .control_style(peel::ControlStyle {
                        text: appearance::theme().heading,
                        ..Default::default()
                    })
                    .height(24),
            ])
            .gap(0)
            .height(30),
            button("snooze-close", "Close", close)
                .height(30)
                .icon(appearance::icon(bruhs_ui::icons::CLOSE, "").bytes),
            peel::spacer().width(2),
        ])
        .gap(0)
        .center_items()
        .padding_xy(14, 0)
        .height(49),
        peel::spacer().height(1).background(rule),
    ])
    .gap(0)
    .height(50)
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
        let scope = thread.reply.settings_path();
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
                .map(|card| cx.button_anchor().map_or(Anchor::Menu(card), Anchor::Quick))
                .or_else(|| self.snooze.menu.as_ref().filter(|m| m.key == key)?.anchor),
            rows: Rows::new(items).expect("distinct snooze choices"),
            targets,
            custom: None,
        });
        cx.focus("snooze-options");
    }

    pub(super) fn snooze_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Resumed(key) => {
                let id = self.id(key).to_owned();
                self.forget_undo(&id, cx);
                self.arm_snooze(cx);
                return;
            }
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
            Event::Back => {
                let Some(menu) = self.snooze.menu.take() else {
                    return;
                };
                cx.focus("threads");
                if matches!(menu.anchor, Some(Anchor::Menu(_))) && menu.custom.is_none() {
                    cx.open_row_menu("threads", menu.key);
                }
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
            (SNOOZE_CUSTOM_TITLE, form.view(), 448., form.height())
        } else {
            let anchored = menu.anchor.is_some();
            let header = if matches!(menu.anchor, Some(Anchor::Menu(_))) {
                41.
            } else {
                0.
            };
            let rows = if anchored {
                menu.rows.clone().with_cells(MENU_ROW - 2, menu_row)
            } else {
                menu.rows.clone()
            };
            let list = list_box("snooze-options", "Snooze", rows, |id| {
                Action::Snooze(Event::Choose(id))
            })
            .wrap_navigation();
            let count = f64::from(u8::try_from(menu.rows.items().len()).expect("bounded menu"));
            if anchored {
                (
                    "Snooze",
                    list,
                    208.,
                    10. + header + f64::from(MENU_ROW) * count,
                )
            } else {
                ("Snooze", list, 300., 82. + 36. * count)
            }
        };
        let width = width.min((bounds.width - 24.).max(0.));
        let height = height.min((bounds.height - 24.).max(0.));
        let (x, y) = if let Some(anchor) = menu.anchor.filter(|_| menu.custom.is_none()) {
            bruhs_models::logic::menu::menu_origin(
                anchor.opener(),
                (width, height),
                (bounds.width, bounds.height),
            )
        } else {
            ((bounds.width - width) / 2., (bounds.height - height) / 2.)
        };
        let anchored = menu.anchor.is_some() && menu.custom.is_none();
        let body = if anchored {
            menu_panel(body, matches!(menu.anchor, Some(Anchor::Menu(_))))
        } else if menu.custom.is_some() {
            appearance::modal_panel(column([dialog_header(title, close.clone()), body]).gap(0))
        } else {
            let (padding, surface) = (12, 1);
            column([
                row([
                    label("snooze-title", title),
                    button("snooze-close", "Close", close.clone()).width(68),
                ])
                .center_items()
                .height(32),
                body,
            ])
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

#[cfg(test)]
mod tests {
    use super::{Event, CUSTOM};
    use crate::{Action, Sidebar};
    use peel::{App, Input, Rect, Session};

    fn options(ui: &Session<Sidebar>) -> f64 {
        let peel::Control::List { rows, .. } = &ui.node("snooze-options").unwrap().control else {
            panic!("snooze options");
        };
        f64::from(u8::try_from(rows.items().len()).unwrap())
    }

    #[test]
    fn quick_snooze_hangs_from_its_button_and_the_menu_picker_goes_back() {
        use bruhs_models::logic::menu::{menu_origin, MenuRect};
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let key = ui.model().rows.items()[1].id;
        let card = Rect {
            x: 0.,
            y: 80.,
            width: 260.,
            height: 64.,
        };
        let quick = Rect {
            x: 150.,
            y: 86.,
            width: 24.,
            height: 24.,
        };
        assert!(ui.row_action_at("threads", key, "snooze", (card, quick)));
        assert!(ui.node("snooze-back").is_none() && ui.node("snooze-close").is_none());
        let bounds = ui.dialog_bounds().unwrap();
        assert_eq!(bounds.height, 10. + 32. * options(&ui));
        let origin = menu_origin(
            MenuRect {
                left: quick.x,
                top: quick.y,
                width: quick.width,
                height: quick.height,
            },
            (bounds.width, bounds.height),
            (1280., 640.),
        );
        assert_eq!((bounds.x, bounds.y), origin);
        assert!(ui.dismiss_dialog());
        assert_eq!(
            ui.take_row_menu(),
            None,
            "a quick picker has no menu to return to"
        );

        assert!(ui.context_menu_at("threads", key, "snooze", card));
        let bounds = ui.dialog_bounds().unwrap();
        assert_eq!(bounds.height, 51. + 32. * options(&ui));
        assert!(
            bounds.x > origin.0,
            "the menu picker hangs from the menu button"
        );
        let back = ui.node("snooze-back").expect("Back row");
        assert_eq!(
            back.control.accessibility_label(),
            Some("Back to thread actions")
        );
        assert!(ui.input("snooze-back", Input::Activate));
        assert!(ui.dialog_bounds().is_none());
        assert_eq!(ui.take_row_menu(), Some(("threads", key)));

        assert!(ui.input("threads", Input::ContextMenu(key, "snooze")));
        assert!(ui.node("snooze-back").is_none());
        assert!(
            ui.node("snooze-close").is_some(),
            "a centered picker closes"
        );
    }

    #[test]
    fn snooze_holds_the_row_it_hangs_from_until_the_custom_form() {
        let mut ui = Session::new(Sidebar::fixture(), 1280., 640.);
        let key = ui.model().rows.items()[1].id;
        let card = Rect {
            x: 0.,
            y: 80.,
            width: 260.,
            height: 64.,
        };
        assert!(ui.context_menu_at("threads", key, "snooze", card));
        assert_eq!(ui.model().dialog_row(), Some(("threads", key)));
        ui.dispatch(Action::Snooze(Event::Choose(CUSTOM)));
        assert!(ui.dialog_bounds().is_some());
        assert_eq!(
            ui.model().dialog_row(),
            None,
            "the custom time form releases the row"
        );
        ui.dispatch(Action::Snooze(Event::Close));
        assert!(ui.dialog_bounds().is_none() && ui.model().dialog_row().is_none());
        assert!(ui.input("threads", Input::ContextMenu(key, "snooze")));
        assert_eq!(
            ui.model().dialog_row(),
            None,
            "a picker without the row's place stands on its own"
        );
    }
}
