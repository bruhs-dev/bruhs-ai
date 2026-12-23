use crate::{appearance, Action, Sidebar};
use bruhs_ui::icons;
use peel::{column, label, row, spacer, Alert, Context, ControlStyle, Rgb, View};
use serde::{Deserialize, Serialize};

pub(crate) const NOTICE: peel::Key = "alert-notice";
pub(crate) const OPEN: peel::Key = "alert-open";
pub(crate) const DISMISS: peel::Key = "alert-dismiss";
const NOTICE_HEIGHT: u16 = 44;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Mode {
    #[default]
    Off,
    Notifications,
    Sound,
    NotificationsAndSound,
}

impl Mode {
    pub(crate) const ALL: [(Self, &'static str); 4] = [
        (Self::Off, "Off"),
        (Self::Notifications, "Notifications"),
        (Self::Sound, "Sound"),
        (Self::NotificationsAndSound, "Notifications and sound"),
    ];

    pub(crate) fn label(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(mode, _)| *mode == self)
            .map_or("Off", |(_, name)| name)
    }

    fn banner(self) -> bool {
        matches!(self, Self::Notifications | Self::NotificationsAndSound)
    }

    fn sound(self) -> bool {
        matches!(self, Self::Sound | Self::NotificationsAndSound)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub(crate) mode: Mode,
    pub(crate) in_app: bool,
}

impl Preferences {
    pub(crate) fn from_saved(value: &serde_json::Value) -> Self {
        Self::deserialize(value).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    Input,
    Approval,
    Completed,
    Failed,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Self::Input => "Input needed",
            Self::Approval => "Approval needed",
            Self::Completed => "Thread completed",
            Self::Failed => "Thread failed",
        }
    }
}

pub(crate) struct Notice {
    id: u64,
    message: String,
    thread: String,
}

pub(crate) struct State {
    pub(crate) prefs: Preferences,
    pub(crate) saved: bool,
    active: bool,
    notice: Option<Notice>,
    next: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            prefs: Preferences::default(),
            saved: false,
            active: true,
            notice: None,
            next: 0,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    Open(u64),
    Dismiss(u64),
    Banner(String),
}

impl State {
    pub(crate) fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    pub(crate) fn opened(&mut self, thread: &str) {
        if self.notice.as_ref().is_some_and(|n| n.thread == thread) {
            self.notice = None;
        }
    }

    pub(crate) fn view(&self) -> Option<View<Action>> {
        let notice = self.notice.as_ref()?;
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let surface = Rgb::from_hex(palette.surface[1]);
        let muted = Rgb::from_hex(palette.text[3]);
        let mark = label("alert-notice-icon", "")
            .control_style(ControlStyle {
                svg: Some(appearance::icon(icons::BELL, "").bytes),
                svg_size: Some(16),
                text: peel::TextStyle {
                    foreground: Some(muted),
                    ..theme.secondary
                },
                centered: true,
                ..Default::default()
            })
            .width(16)
            .height(16);
        let controls = appearance::controls();
        let ghost = bruhs_ui::controls::ButtonStyle::Ghost;
        let open = controls.small_button(
            OPEN,
            "Open",
            None,
            Action::Alert(Event::Open(notice.id)),
            bruhs_ui::controls::ButtonStyle::Outline,
            surface,
        );
        let dismiss = controls.small_icon(
            DISMISS,
            "Dismiss",
            appearance::icon(icons::CLOSE, "").bytes,
            Action::Alert(Event::Dismiss(notice.id)),
            ghost,
            surface,
        );
        let content = row([
            column([spacer().height((NOTICE_HEIGHT - 2 - 16) / 2), mark])
                .gap(0)
                .width(16),
            column([
                spacer().height((NOTICE_HEIGHT - 2 - 20) / 2),
                label(NOTICE, notice.message.as_str()).height(20),
            ])
            .gap(0),
            column([spacer().height((NOTICE_HEIGHT - 2 - 26) / 2), open]).gap(0),
            column([spacer().height((NOTICE_HEIGHT - 2 - 26) / 2), dismiss]).gap(0),
        ])
        .gap(10)
        .padding_xy(14, 0)
        .background(surface)
        .corner_radius(11);
        Some(
            column([content])
                .gap(0)
                .padding(1)
                .height(NOTICE_HEIGHT)
                .background(appearance::overlay(
                    surface,
                    Rgb::from_hex(palette.text[5]),
                    40,
                ))
                .corner_radius(12),
        )
    }
}

impl Sidebar {
    pub(crate) fn thread_attention(&mut self, id: &str, reason: Reason, cx: &mut Context<Action>) {
        let Some(thread) = self.threads.get(id) else {
            return;
        };
        let state = &mut self.alerts;
        let prefs = state.prefs;
        let reading = !self.dock.page.away() && !self.dock.open() && self.current == id;
        if state.active {
            if prefs.mode.sound() {
                cx.post_alert(Alert {
                    sound: true,
                    ..Alert::default()
                });
            }
            if prefs.in_app && !reading {
                let message = format!("{}: {}", reason.text(), thread.title);
                cx.announce(&message);
                state.next += 1;
                state.notice = Some(Notice {
                    id: state.next,
                    message,
                    thread: id.to_owned(),
                });
            }
        } else if prefs.mode != Mode::Off {
            cx.post_alert(Alert {
                title: reason.text().to_owned(),
                body: thread.title.clone(),
                banner: prefs.mode.banner(),
                sound: prefs.mode.sound(),
                target: Some(id.to_owned()),
            });
        }
    }

    pub(crate) fn alert_target(&self, target: &str) -> Option<Action> {
        self.threads
            .contains_key(target)
            .then(|| Action::Alert(Event::Banner(target.to_owned())))
    }

    fn open_from_banner(&mut self, id: &str, cx: &mut Context<Action>) {
        let Some(key) = self.threads.get(id).map(|thread| thread.key) else {
            return;
        };
        for _ in 0..8 {
            if !self.dock.overlay_open() {
                break;
            }
            self.workspace_action(crate::dock::Event::Close, cx);
        }
        self.activate_thread(key, cx);
    }

    pub(crate) fn alert_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Banner(id) => self.open_from_banner(&id, cx),
            Event::Open(id) => {
                let Some(notice) = self.alerts.notice.take_if(|n| n.id == id) else {
                    return;
                };
                if let Some(key) = self.threads.get(&notice.thread).map(|t| t.key) {
                    self.activate_thread(key, cx);
                } else {
                    cx.focus("draft");
                }
            }
            Event::Dismiss(id) => {
                if self.alerts.notice.take_if(|n| n.id == id).is_some() {
                    cx.focus("draft");
                }
            }
        }
    }

    pub(crate) fn set_alert_preferences(&mut self, prefs: Preferences) {
        self.alerts.prefs = prefs;
        self.alerts.saved = true;
        if !prefs.in_app {
            self.alerts.notice = None;
        }
    }

    pub(crate) fn change_alert_preferences(
        &mut self,
        prefs: Preferences,
        cx: &mut Context<Action>,
    ) {
        self.set_alert_preferences(prefs);
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_alerts(prefs, cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}

#[cfg(test)]
mod tests;
