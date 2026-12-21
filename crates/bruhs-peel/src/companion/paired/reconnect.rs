use super::*;
use crate::{
    appearance::{overlay, prose_for, small_action_width, wrapped_lines},
    companion::phone::{display, text_scale},
};
use bruhs_models::num::ToIntSaturating;
use peel::{rich_label, row, spacer, ControlStyle, Raster, Rect, Rgb, TextBuffer, TextStyle};
use std::time::{Duration, Instant};

enum State {
    Connecting,
    Offline,
    Retrying(Instant),
    Delayed,
}

pub(super) struct Waiting {
    pub(super) host: Computer,
    key: u64,
    state: State,
}

impl Paired {
    pub(super) fn pause_connect(&mut self, cx: &mut Context<Action>) {
        if let Screen::Waiting(page) = &mut self.screen {
            cx.cancel("computers");
            cx.cancel("retry-delay");
            page.state = State::Offline;
        }
    }
}

impl Waiting {
    pub(super) fn new(host: &Computer, key: u64, retry: bool, active: bool) -> Self {
        Self {
            host: host.clone(),
            key,
            state: if !active {
                State::Offline
            } else if retry {
                State::Retrying(Instant::now())
            } else {
                State::Connecting
            },
        }
    }

    pub(super) fn connecting(&self) -> bool {
        matches!(self.state, State::Connecting)
    }

    pub(super) fn can_retry(&self, key: u64) -> bool {
        self.key == key && matches!(self.state, State::Offline)
    }

    pub(super) fn failed(&mut self, cx: &mut Context<Action>) {
        if let State::Retrying(start) = self.state {
            if let Some(delay) = Duration::from_secs(1).checked_sub(start.elapsed()) {
                self.state = State::Delayed;
                cx.after(
                    "retry-delay",
                    delay,
                    Action::Connection(Event::RetryReady(self.key)),
                );
                return;
            }
        }
        self.state = State::Offline;
    }

    pub(super) fn ready(&mut self, key: u64) {
        if self.key == key && matches!(self.state, State::Delayed) {
            self.state = State::Offline;
        }
    }

    pub(super) fn view(&self, foreground: bool, mode: ThemeMode, bounds: Rect) -> View<Action> {
        let p = prose_for(mode);
        let width = (bounds.width - 36.).clamp(1., 318.);
        let text = |size, ink| TextStyle {
            size,
            foreground: Some(Rgb::from_hex(ink)),
            ..p.body
        };
        let lines = |value: &str, size: u16| wrapped_lines(value, width, f64::from(size) * 0.61);
        let centered = |view: View<Action>, w: u16, h: u16| {
            row([spacer(), view.width(w).height(h), spacer()])
                .gap(0)
                .height(h)
        };
        let first = matches!(self.state, State::Connecting);
        let retrying = matches!(self.state, State::Retrying(_) | State::Delayed);
        let mut views = Vec::new();
        let wide = width.to_u16_saturating();
        let name = display_name(&self.host.name);
        let small = display(14);
        let title_size = display(22).min(32);
        let host_size = display(13).min(28);
        let host_width = small_action_width(name, host_size).saturating_add(50);
        let stacked = f64::from(
            host_width
                .saturating_add(small_action_width("Threads", title_size))
                .saturating_add(54),
        ) > bounds.width
            || host_size >= 20;
        let title = heading("connection-title", "Threads")
            .height(44)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: p.strong,
                    ..text(title_size, p.palette.text[0])
                },
                ..Default::default()
            });
        let host = button(
            "computers",
            format!("\u{fffc} {name}"),
            Action::Connection(Event::List),
        )
        .enabled(foreground)
        .height(44)
        .width(host_width)
        .control_style(ControlStyle {
            image: Some(asset!("chevron-down")),
            accessory: Some((asset!("monitor").png, 16)),
            trailing: true,
            text: text(host_size, p.palette.text[2]),
            accessibility_label: Some(format!("{name}, Saved computers")),
            ..Default::default()
        });
        let header = if stacked {
            column([title, row([host, spacer()]).height(44).gap(0)])
                .height(88)
                .gap(0)
        } else {
            row([title, host]).gap(8).height(44)
        }
        .padding_xy(16, 0);
        if !first {
            let (w, h) = if small >= 21 || bounds.height < 540. {
                (117, 73)
            } else {
                (180, 112)
            };
            let art = label("offline-art", "").control_style(ControlStyle {
                image: Some(asset!("offline")),
                ..Default::default()
            });
            views.push(centered(art, w, h));
        }
        let title = if first {
            "Connecting…"
        } else {
            "Computer offline"
        };

        let heading =
            heading(if first { "loading" } else { "error" }, title).control_style(ControlStyle {
                text: TextStyle {
                    font: p.strong,
                    ..text(title_size, p.palette.text[0])
                },
                centered: true,
                wrap_label: true,
                ..Default::default()
            });
        views.push(centered(
            heading,
            wide,
            lines(title, title_size) * (title_size + 9),
        ));
        if !first {
            let hint = if self.host.remote {
                "Make sure your computer is awake, online, and running Bruhs."
            } else {
                "Open Bruhs on your computer. Use the same Wi‑Fi on both devices."
            };
            let style = text(small, p.palette.text[3]);
            let mut content = TextBuffer::default();
            content.push_styled(hint, TextStyle { size: 14, ..style });
            let scale = text_scale();
            let line = (22. * scale).ceil().to_u16_saturating();
            let message =
                rich_label("connection-hint", content.snapshot()).control_style(ControlStyle {
                    text: style,
                    centered: true,
                    wrap_label: true,
                    line_height: Some(f64::from(line)),
                    ..Default::default()
                });
            let measure = if small < 21 { wide.min(294) } else { wide };
            let count = wrapped_lines(hint, f64::from(measure), 14. * scale * 0.64);
            views.push(centered(message, measure, count * line));
            let caption = if retrying {
                "Reconnecting…"
            } else {
                "Reconnect"
            };
            let accent = Rgb::from_hex(p.palette.accent[4]);
            let size = display(15).min(if wide < 300 { 25 } else { 31 });
            let retry = button(
                "reconnect",
                caption,
                Action::Connection(Event::Reconnect(self.key)),
            )
            .enabled(foreground && !retrying)
            .control_style(ControlStyle {
                text: text(size, p.palette.surface[0]),
                image: Some(asset!("refresh-cw")),
                radius: 8,
                fill: Some(if retrying {
                    overlay(Rgb::from_hex(p.palette.surface[0]), accent, 65)
                } else {
                    accent
                }),
                ..Default::default()
            });
            views.push(centered(
                retry,
                wide.min(display(if retrying { 186 } else { 150 })),
                48.max(display(28) + 14),
            ));
        }
        let panel = column(views).gap(12).padding_xy(16, 12);
        let available =
            (bounds.height - f64::from(display(26).max(44)) - 16. - header.natural_height())
                .max(0.);
        let margin = ((available - panel.natural_height()) * 0.5)
            .max(0.)
            .to_u16_saturating();
        let body = column([
            header,
            column([spacer().height(margin), panel])
                .gap(0)
                .scroll_y_fit("reconnect-panel")
                .scroll_label("Connection"),
            button(
                "disconnect",
                "Cancel",
                Action::Connection(Event::Disconnect),
            )
            .height(display(26).max(44))
            .control_style(ControlStyle {
                text: text(small, p.palette.text[2]),
                ..Default::default()
            }),
        ])
        .padding_xy(0, 8)
        .gap(0)
        .width(760);
        row([spacer(), body, spacer()]).gap(0)
    }
}

impl Paired {
    pub(super) fn connection_error(&self, error: Failure, bounds: Rect) -> View<Action> {
        let p = prose_for(self.mode);
        let width = (bounds.width.min(600.) - 36.).max(1.);
        let body = TextStyle {
            size: display(14).min(28),
            foreground: Some(Rgb::from_hex(p.palette.text[1])),
            ..p.body
        };
        let text = |view: View<Action>, title: &str, face: TextStyle| {
            let lines = face
                .wrapped_lines(title, width, 32)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_else(|| wrapped_lines(title, width, f64::from(face.size) * 0.65));
            view.height(lines * (face.size + 8))
                .control_style(ControlStyle {
                    text: face,
                    wrap_label: true,
                    ..Default::default()
                })
        };
        let title = "Paired computers";
        let heading = text(
            heading("connections", title),
            title,
            TextStyle {
                font: p.strong,
                size: display(22).min(32),
                foreground: Some(Rgb::from_hex(p.palette.text[0])),
                ..body
            },
        );
        let message = text(label("error", error.message()), error.message(), body);
        let action = |key: peel::Key, title: &str, event: Event, primary: bool| {
            button(key, title, Action::Connection(event))
                .height((body.size * 2 + 8).max(44))
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(if primary {
                            p.palette.surface[0]
                        } else {
                            p.palette.text[2]
                        })),
                        ..body
                    },
                    fill: primary.then(|| Rgb::from_hex(p.palette.accent[4])),
                    radius: 8,
                    ..Default::default()
                })
        };
        let content = column([
            heading,
            message,
            action("computers", "Try again", Event::List, true),
            action("disconnect", "Back", Event::Disconnect, false),
        ])
        .gap(14)
        .padding(16)
        .scroll_y_fit("pairing-recovery")
        .scroll_label(title)
        .width(600);
        row([spacer(), content, spacer()]).gap(0)
    }
}
