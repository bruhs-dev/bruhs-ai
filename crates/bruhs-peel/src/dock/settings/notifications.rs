use super::*;
#[cfg(target_os = "macos")]
pub(in crate::dock) mod agents;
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
use bruhs_ui::controls::SWITCH_WIDTH;
const LINE: u16 = 20;
const LINE_GAP: u16 = 4;
const ROW_PADDING: u16 = 12;
const STACK_GAP: u16 = 12;
const SWITCH_SLACK: u16 = (SWITCH_WIDTH - 20) / 2;
const STACKED_SELECT_ROW: u16 = 2 * ROW_PADDING + LINE + STACK_GAP + SELECT_HEIGHT;
const STACKED_SWITCH_ROW: u16 =
    2 * ROW_PADDING + 2 * LINE + LINE_GAP + STACK_GAP + SWITCH_WIDTH - 2 * SWITCH_SLACK;

#[derive(Clone)]
pub(crate) enum Change {
    #[cfg(target_os = "macos")]
    Agents(agents::Event),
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
    let keywords = if cfg!(target_os = "macos") {
        "thread notifications desktop alerts sound in-app system notifications updates questions quiet hours agent notifications time zone"
    } else {
        KEYWORDS
    };
    (NOTIFICATIONS, TITLE, TITLE, keywords)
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
        let mut names = changed(self.alerts.prefs, self.layout.width);
        #[cfg(target_os = "macos")]
        if !bruhs_ui::zoom::is_default(self.zoom()) {
            names.push("Zoom");
        }
        if cfg!(target_os = "macos") && self.layout.themes.customized() {
            names.push("Theme");
        }
        if self.appearance.wrap_code.is_some() {
            names.push("Word wrap");
        }
        #[cfg(target_os = "macos")]
        if self
            .panel
            .browser_settings()
            .is_ok_and(|prefs| prefs.has_changed_settings())
        {
            names.push("Browser preferences");
        }
        names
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
                    #[cfg(target_os = "macos")]
                    self.reset_zoom(cx);
                    if let Some(copy) = &mut self.workspace_copy {
                        copy.save_width(ChatWidth::default(), cx);
                    }
                    if self.appearance.wrap_code.is_some() {
                        self.set_word_wrap(None, cx);
                    }
                    #[cfg(target_os = "macos")]
                    self.restore_browser_defaults(cx);
                    if cfg!(target_os = "macos") && self.layout.themes.customized() {
                        self.layout.themes.reset();
                        self.apply_theme(cx);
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
            #[cfg(target_os = "macos")]
            Change::Agents(_) => {}
            Change::Confirm | Change::Cancel => {}
        }
    }

    pub(super) fn notifications_page(&self, page: &Page, width: f64) -> View<Action> {
        let compact = super::voice::stacked_width(width).is_some();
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
        let section = |key, text: &str| {
            label(key, text.to_owned()).control_style(ControlStyle {
                text: TextStyle {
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
                wrap_label: cfg!(target_os = "macos"),
                line_height: compact.then_some(f64::from(LINE)),
                ..Default::default()
            })
        };
        let prefs = self.alerts.prefs;
        let control = overlay(fill, ink, 5);
        let select_width = SELECT_WIDTH;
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
            .width(select_width);
        let mut rows = vec![if compact {
            column([
                spacer().height(ROW_PADDING + TEXT_DROP),
                row([
                    spacer().width(TEXT_INSET),
                    strong("settings-desktop-alerts", "Desktop alerts"),
                ])
                .gap(0)
                .height(LINE),
                spacer().height(STACK_GAP - TEXT_DROP),
                row([spacer().width(ROW_INSET), select, spacer()])
                    .gap(0)
                    .height(SELECT_HEIGHT),
                spacer().height(ROW_PADDING),
            ])
            .gap(0)
            .height(STACKED_SELECT_ROW)
        } else {
            row([
                spacer().width(TEXT_INSET),
                dropped(
                    strong("settings-desktop-alerts", "Desktop alerts"),
                    LINE,
                    SELECT_ROW,
                    TEXT_DROP,
                ),
                centered(select, SELECT_HEIGHT, SELECT_ROW).width(select_width),
                spacer().width(ROW_INSET + 1),
            ])
            .gap(0)
            .height(SELECT_ROW)
        }];
        let switch_row = if compact {
            STACKED_SWITCH_ROW
        } else {
            SWITCH_ROW
        };
        let mut inner = if compact {
            STACKED_SELECT_ROW
        } else {
            SELECT_ROW
        } + 1
            + switch_row;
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
                    if compact {
                        spacer().width(ROW_INSET)
                    } else {
                        spacer()
                    },
                    list_box(MODES, "Desktop alerts", options, |id| {
                        change(Change::Mode(id))
                    })
                    .initial_selection(mode_id(prefs.mode))
                    .wrap_navigation()
                    .width(select_width)
                    .height(height),
                    if compact {
                        spacer()
                    } else {
                        spacer().width(ROW_INSET + 1)
                    },
                ])
                .gap(0)
                .height(height + ROW_INSET / 2),
            );
        }
        let switch = appearance::controls().switch(
            IN_APP,
            "In-app alerts",
            (prefs.in_app, true),
            change(Change::InApp),
            fill,
            control,
        );
        let text_height = 2 * LINE + LINE_GAP;
        rows.push(spacer().height(1).background(overlay(
            fill,
            Rgb::from_hex(palette.surface[2]),
            70,
        )));
        let words = column([
            strong("settings-in-app-alerts", "In-app alerts").height(LINE),
            muted(
                "settings-in-app-alerts-detail",
                "For other threads while the app is active.",
            )
            .height(LINE),
        ])
        .gap(if compact {
            LINE_GAP - TEXT_DROP
        } else {
            LINE_GAP
        });
        rows.push(if compact {
            column([
                spacer().height(ROW_PADDING + TEXT_DROP),
                row([spacer().width(TEXT_INSET), words])
                    .gap(0)
                    .height(text_height - TEXT_DROP),
                spacer().height(STACK_GAP - SWITCH_SLACK),
                row([
                    spacer().width(ROW_INSET),
                    switch.width(SWITCH_WIDTH).height(SWITCH_WIDTH),
                    spacer(),
                ])
                .gap(0)
                .height(SWITCH_WIDTH),
                spacer().height(ROW_PADDING - SWITCH_SLACK),
            ])
            .gap(0)
            .height(switch_row)
        } else {
            row([
                spacer().width(TEXT_INSET),
                dropped(words, text_height, switch_row, TEXT_DROP),
                centered(switch, SWITCH_WIDTH, switch_row).width(SWITCH_WIDTH),
                spacer().width(ROW_INSET),
            ])
            .gap(0)
            .height(switch_row)
        });
        let card = column([column(rows)
            .gap(0)
            .background(fill)
            .corner_radius(CARD_RADIUS - 1)])
        .gap(0)
        .padding(1)
        .background(overlay(fill, ink, 5))
        .corner_radius(CARD_RADIUS)
        .height(inner + 2);
        let detail = if compact { 2 * LINE } else { HEADING_LINE };
        column([
            row([
                spacer().width(TEXT_INSET + 1),
                column([
                    spacer().height(TEXT_DROP),
                    column([
                        section(
                            "settings-thread-notifications-title",
                            "Thread notifications",
                        )
                        .height(HEADING_LINE),
                        muted(
                            "settings-thread-notifications-detail",
                            "Alerts when a thread is done, hits an error or is waiting on you.",
                        )
                        .height(detail),
                    ])
                    .gap(if compact { 0 } else { HEADING_GAP }),
                ])
                .gap(0),
                spacer().width(if compact { TEXT_INSET + 1 } else { 0 }),
            ])
            .gap(0)
            .height(TEXT_DROP + HEADING_LINE + detail + HEADING_GAP),
            spacer().height(CARD_GAP),
            card,
            #[cfg(target_os = "macos")]
            spacer().height(24),
            #[cfg(target_os = "macos")]
            self.dock
                .agent_alerts
                .view(width, self.can_change_automations()),
            #[cfg(not(target_os = "macos"))]
            spacer(),
        ])
        .gap(0)
    }
}
