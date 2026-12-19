use super::*;
use crate::alerts::{Mode, Preferences};
use crate::details::ChatWidth;
use bruhs_ui::controls::overlay;

pub(super) const LINK: Key = "settings-notifications";
pub(super) const TITLE: &str = "Notifications";
pub(super) const MODE: Key = "settings-thread-notifications";
pub(super) const MODES: Key = "settings-thread-notification-modes";
pub(super) const IN_APP: Key = "settings-in-app-notifications";
pub(super) const RESTORE: Key = "settings-restore-device";
pub(super) const CANCEL: Key = "settings-restore-device-cancel";
pub(super) const CONFIRM: Key = "settings-restore-device-confirm";
const KEYWORDS: &str =
    "thread notifications desktop alerts sound in-app system notifications questions";
const HEADING_LINE: u16 = 20;
const HEADING_GAP: u16 = 2;
const CARD_GAP: u16 = 6;
const TEXT_DROP: u16 = 2;
const TEXT_INSET: u16 = 13;
const BLANK: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\" viewBox=\"0 0 1 1\"/>";
const SELECT_IMAGE: u16 = 1;
const CLOSE_GAP: u16 = 9;
const DISABLED_INK: u8 = 60;
const RESTORE_TEXT: u16 = 12;
const RESTORE_ICON: u16 = 14;
const RESTORE_ICON_GAP: u16 = 6;
const RESTORE_PADDING: u16 = 9;
const RESTORE_HEIGHT: u16 = 28;
const CARD_RADIUS: u16 = 14;
const ROW_INSET: u16 = 15;
const SELECT_ROW: u16 = 56;
const SWITCH_ROW: u16 = 68;
const SELECT_WIDTH: u16 = 318;
const SELECT_HEIGHT: u16 = 32;
const SELECT_PADDING: u16 = 7;
const SELECT_TEXT: u16 = 14;
const CHEVRON: u16 = 19;
const CHEVRON_ART: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="28.5" height="28.5" viewBox="0 -2.25 28.5 28.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const OPTION_HEIGHT: u16 = 30;
const SWITCH_WIDTH: u16 = 36;
const SWITCH_HEIGHT: u16 = 20;
const SWITCH_THUMB: u16 = 16;
const LINE: u16 = 20;
const LINE_GAP: u16 = 4;

#[derive(Clone)]
pub(crate) enum Change {
    Choose,
    Mode(u64),
    Close,
    InApp,
    Restore,
    Confirm,
    Cancel,
}

#[derive(Default)]
pub(super) struct Page {
    pub(super) choosing: bool,
    pub(super) restoring: bool,
}

pub(super) fn search_entry() -> (u64, &'static str, &'static str, &'static str) {
    (NOTIFICATIONS, TITLE, TITLE, KEYWORDS)
}

fn mode_id(mode: Mode) -> u64 {
    Mode::ALL
        .iter()
        .position(|(m, _)| *m == mode)
        .and_then(|i| u64::try_from(i).ok())
        .unwrap_or_default()
}

fn change(change: Change) -> Action {
    edit(Edit::Notifications(change))
}

fn changed(prefs: Preferences, width: ChatWidth) -> Vec<&'static str> {
    let mut names = Vec::new();
    if prefs.mode != Mode::Off {
        names.push("Thread notifications");
    }
    if prefs.in_app {
        names.push("In-app notifications");
    }
    if width != ChatWidth::default() {
        names.push("Chat width");
    }
    names
}

fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub(super) fn switch_art(on: bool, track: Rgb, ring: Rgb, thumb: Rgb) -> &'static [u8] {
    use std::cell::RefCell;
    type Art = ((bool, Rgb, Rgb, Rgb), &'static [u8]);
    thread_local! {
        static ART: RefCell<Vec<Art>> = const { RefCell::new(Vec::new()) };
    }
    let key = (on, track, ring, thumb);
    ART.with_borrow_mut(|cache| {
        if let Some(&(_, bytes)) = cache.iter().find(|(k, _)| *k == key) {
            return bytes;
        }
        let side = SWITCH_WIDTH;
        let top = (side - SWITCH_HEIGHT) / 2;
        let radius = SWITCH_THUMB / 2;
        let inset = (SWITCH_HEIGHT - SWITCH_THUMB) / 2;
        let cx = if on {
            SWITCH_WIDTH - inset - radius
        } else {
            inset + radius
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\" viewBox=\"0 0 {side} {side}\"><rect x=\"0.5\" y=\"{y}.5\" width=\"{w}\" height=\"{h}\" rx=\"{r}.5\" fill=\"{fill}\" stroke=\"{stroke}\"/><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\" fill=\"{knob}\"/></svg>",
            y = top,
            w = SWITCH_WIDTH - 1,
            h = SWITCH_HEIGHT - 1,
            r = SWITCH_HEIGHT / 2 - 1,
            fill = hex(track),
            stroke = hex(ring),
            cy = side / 2,
            knob = hex(thumb),
        );
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((key, bytes));
        bytes
    })
}

fn centered(view: View<Action>, height: u16, row: u16) -> View<Action> {
    dropped(view, height, row, 0)
}

fn dropped(view: View<Action>, height: u16, row: u16, drop: u16) -> View<Action> {
    column([
        spacer().height((row - height) / 2 + drop),
        view.height(height),
    ])
    .gap(0)
    .height(row)
}

pub(super) fn prompt(bounds: Rect, names: &[&str]) -> Dialog<Action> {
    let width = (bounds.width - 32.).clamp(0., 460.);
    let height = (bounds.height - 32.).clamp(0., 192.);
    let cancel = change(Change::Cancel);
    Dialog {
        bounds: Rect {
            x: (bounds.width - width) / 2.,
            y: (bounds.height - height) / 2.,
            width,
            height,
        },
        body: column([
            heading("settings-restore-device-title", "Restore device defaults?").height(30),
            label(
                "settings-restore-device-text",
                format!(
                    "Restore these device preferences to their defaults? {}",
                    names.join(", ")
                ),
            ),
            row([
                button(CANCEL, "Cancel", cancel.clone()),
                button(CONFIRM, "Restore defaults", change(Change::Confirm)),
            ])
            .height(34),
        ])
        .padding(16)
        .gap(8)
        .background(appearance::theme().window)
        .corner_radius(16),
        dismiss: cancel,
    }
}

impl Sidebar {
    pub(super) fn device_changes(&self) -> Vec<&'static str> {
        changed(self.alerts.prefs, self.layout.width)
    }

    pub(super) fn restore_device_button(&self) -> View<Action> {
        let title = "Restore device defaults";
        let enabled = !self.device_changes().is_empty();
        let window = appearance::theme().window;
        let width = bruhs_ui::controls::Controls::small_width(title, false)
            + RESTORE_ICON
            + RESTORE_ICON_GAP;
        let ink = Rgb::from_hex(appearance::prose().palette.text[0]);
        let ink = if enabled {
            ink
        } else {
            overlay(window, ink, DISABLED_INK)
        };
        let action = button(RESTORE, title, change(Change::Restore))
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(ink),
                    size: RESTORE_TEXT,
                    ..appearance::small_action()
                },
                radius: 8,
                svg: Some(appearance::icon(icons::ROTATE_CCW, "").bytes),
                svg_size: Some(RESTORE_ICON),
                svg_spacing: RESTORE_ICON_GAP,
                leading: true,
                text_padding: Some((RESTORE_PADDING, 0)),
                accessibility_label: Some(title.to_owned()),
                ..Default::default()
            })
            .width(width)
            .height(RESTORE_HEIGHT)
            .enabled(enabled);
        row([action, spacer().width(CLOSE_GAP)])
            .gap(0)
            .width(width + CLOSE_GAP)
            .height(RESTORE_HEIGHT)
    }

    pub(super) fn notifications_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        let changes = self.device_changes();
        let Some(page) = self.dock.settings.notifications.as_mut() else {
            return;
        };
        if page.restoring {
            match event {
                Change::Cancel => {
                    page.restoring = false;
                    cx.focus(RESTORE);
                }
                Change::Confirm => {
                    page.restoring = false;
                    self.layout.width = ChatWidth::default();
                    if let Some(copy) = &mut self.workspace_copy {
                        copy.save_width(ChatWidth::default(), cx);
                    }
                    self.change_alert_preferences(Preferences::default(), cx);
                    cx.focus(LINK);
                }
                _ => {}
            }
            return;
        }
        match event {
            Change::Choose => {
                page.choosing = !page.choosing;
                if page.choosing {
                    cx.select(MODES, mode_id(self.alerts.prefs.mode));
                    cx.focus(MODES);
                } else {
                    cx.focus(MODE);
                }
            }
            Change::Mode(id) => {
                page.choosing = false;
                let index = usize::try_from(id).unwrap_or(usize::MAX);
                if let Some(&(mode, _)) = Mode::ALL.get(index) {
                    let prefs = Preferences {
                        mode,
                        ..self.alerts.prefs
                    };
                    self.change_alert_preferences(prefs, cx);
                }
                cx.focus(MODE);
            }
            Change::Close => {
                page.choosing = false;
                cx.focus(MODE);
            }
            Change::InApp => {
                page.choosing = false;
                let prefs = Preferences {
                    in_app: !self.alerts.prefs.in_app,
                    ..self.alerts.prefs
                };
                self.change_alert_preferences(prefs, cx);
                cx.focus(IN_APP);
            }
            Change::Restore => {
                if !changes.is_empty() {
                    page.choosing = false;
                    page.restoring = true;
                    cx.focus(CANCEL);
                }
            }
            Change::Confirm | Change::Cancel => {}
        }
    }

    pub(super) fn notifications_page(&self, page: &Page) -> View<Action> {
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let fill = Rgb::from_hex(palette.surface[1]);
        let ink = if theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let strong = |key, text: &str| {
            label(key, text.to_owned()).control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    foreground: Some(Rgb::from_hex(palette.text[0])),
                    ..theme.body
                },
                ..Default::default()
            })
        };
        let muted = |key, text: &'static str| {
            label(key, text).control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(palette.text[3])),
                    ..theme.body
                },
                ..Default::default()
            })
        };
        let prefs = self.alerts.prefs;
        let control = overlay(fill, ink, 5);
        let select = button(MODE, prefs.mode.label(), change(Change::Choose))
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(palette.text[0])),
                    font: appearance::prose().code,
                    size: SELECT_TEXT,
                    ..theme.body
                },
                accessory: Some((CHEVRON_ART, CHEVRON)),
                svg: Some(BLANK),
                svg_size: Some(SELECT_IMAGE),
                text_padding: Some((SELECT_PADDING, 0)),
                border: Some(overlay(fill, ink, 15)),
                radius: 8,
                leading: true,
                accessibility_label: Some(format!("Desktop alerts, {}", prefs.mode.label())),
                ..Default::default()
            })
            .background(control)
            .corner_radius(8)
            .width(SELECT_WIDTH);
        let mut rows = vec![row([
            spacer().width(TEXT_INSET),
            dropped(
                strong("settings-desktop-alerts", "Desktop alerts"),
                LINE,
                SELECT_ROW,
                TEXT_DROP,
            ),
            centered(select, SELECT_HEIGHT, SELECT_ROW).width(SELECT_WIDTH),
            spacer().width(ROW_INSET + 1),
        ])
        .gap(0)
        .height(SELECT_ROW)];
        let mut inner = SELECT_ROW + 1 + SWITCH_ROW;
        if page.choosing {
            let options = Rows::new(
                Mode::ALL
                    .iter()
                    .map(|&(mode, name)| Item::new(mode_id(mode), name)),
            )
            .expect("unique alert modes");
            let count = u16::try_from(Mode::ALL.len()).unwrap_or_default();
            let height = OPTION_HEIGHT * count + 2;
            inner += height + ROW_INSET / 2;
            rows.push(
                row([
                    spacer(),
                    list_box(MODES, "Desktop alerts", options, |id| {
                        change(Change::Mode(id))
                    })
                    .initial_selection(mode_id(prefs.mode))
                    .wrap_navigation()
                    .width(SELECT_WIDTH)
                    .height(height),
                    spacer().width(ROW_INSET + 1),
                ])
                .gap(0)
                .height(height + ROW_INSET / 2),
            );
        }
        let (track, ring, thumb) = if prefs.in_app {
            let on = Rgb::from_hex(palette.accent[4]);
            (on, on, Rgb::from_hex(palette.surface[0]))
        } else {
            (
                control,
                overlay(fill, ink, 24),
                Rgb::from_hex(palette.text[4]),
            )
        };
        let state = if prefs.in_app { "on" } else { "off" };
        let switch = button(IN_APP, "In-app alerts", change(Change::InApp))
            .control_style(ControlStyle {
                svg: Some(switch_art(prefs.in_app, track, ring, thumb)),
                preserve_svg_color: true,
                svg_size: Some(SWITCH_WIDTH),
                icon_only: true,
                accessibility_label: Some(format!("In-app alerts, {state}")),
                ..Default::default()
            })
            .width(SWITCH_WIDTH);
        let text_height = LINE * 2 + LINE_GAP;
        rows.push(spacer().height(1).background(overlay(
            fill,
            Rgb::from_hex(palette.surface[2]),
            70,
        )));
        rows.push(
            row([
                spacer().width(TEXT_INSET),
                dropped(
                    column([
                        strong("settings-in-app-alerts", "In-app alerts").height(LINE),
                        muted(
                            "settings-in-app-alerts-detail",
                            "For other threads while the app is active.",
                        )
                        .height(LINE),
                    ])
                    .gap(LINE_GAP),
                    text_height,
                    SWITCH_ROW,
                    TEXT_DROP,
                ),
                centered(switch, SWITCH_WIDTH, SWITCH_ROW).width(SWITCH_WIDTH),
                spacer().width(ROW_INSET),
            ])
            .gap(0)
            .height(SWITCH_ROW),
        );
        let card = column([column(rows)
            .gap(0)
            .background(fill)
            .corner_radius(CARD_RADIUS - 1)])
        .gap(0)
        .padding(1)
        .background(overlay(fill, ink, 5))
        .corner_radius(CARD_RADIUS)
        .height(inner + 2);
        column([
            row([
                spacer().width(TEXT_INSET + 1),
                column([
                    spacer().height(TEXT_DROP),
                    column([
                        strong(
                            "settings-thread-notifications-title",
                            "Thread notifications",
                        )
                        .height(HEADING_LINE),
                        muted(
                            "settings-thread-notifications-detail",
                            "Alerts when a thread is done, hits an error or is waiting on you.",
                        )
                        .height(HEADING_LINE),
                    ])
                    .gap(HEADING_GAP),
                ])
                .gap(0),
            ])
            .gap(0)
            .height(TEXT_DROP + HEADING_LINE * 2 + HEADING_GAP),
            spacer().height(CARD_GAP),
            card,
            spacer(),
        ])
        .gap(0)
    }
}
