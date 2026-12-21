use super::*;
use crate::{
    appearance::{prose_for, theme_for},
    companion::{conversation::review_lines, phone::display},
};
use bruhs_models::num::ToIntSaturating;
use peel::{document, row, spacer, ControlStyle, Raster, Rect, Rgb, TextBuffer, TextStyle};

impl Review {
    pub(in crate::companion::paired) fn view(
        &self,
        inbox: &Inbox,
        active: bool,
        mode: ThemeMode,
        bounds: Rect,
    ) -> View<Action> {
        let theme = theme_for(mode);
        let p = prose_for(mode);
        let width = (bounds.width.min(760.) - 32.).max(1.);
        let title = "Review linked draft";
        let size = display(18).min(32);
        let height = (review_lines(title, width - 36., size, 3) * (size + 8)).max(52);
        let opening = inbox.opening.as_ref();
        let (back, dismiss) = if opening.is_some() {
            (
                "close-progress",
                Action::Creation(crate::companion::creation::Event::Close),
            )
        } else {
            ("dismiss-link", action(Link::Dismiss(self.offer.key)))
        };
        let header = row([
            spacer().width(10),
            inbox
                .icon_action(back, "Back", asset!("chevron-left"), dismiss)
                .enabled(!self.saving() && opening.is_none_or(|o| o.can_close())),
            heading("link-heading", title)
                .height(height)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size,
                        font: p.strong,
                        ..theme.heading
                    },
                    wrap_label: true,
                    ..Default::default()
                }),
        ])
        .gap(6)
        .height(height)
        .center_items();
        let body = TextStyle {
            size: display(14),
            ..theme.body
        };
        let description = |key, text: &str| {
            let warning = key == "linked-fallback";
            let side = display(16);
            let available = if warning {
                width - f64::from(side + 34)
            } else {
                width
            };
            let lines = review_lines(text, available, body.size, 11);
            if lines > 10 {
                let mut content = TextBuffer::default();
                content.push_styled(text, theme.body);
                document(
                    key,
                    if key == "linked-text" {
                        "Linked text"
                    } else {
                        "Destination"
                    },
                    content.snapshot().start_at_top(true),
                )
                .height((bounds.height * 0.32).to_u16_saturating().clamp(140, 320))
            } else if warning {
                let ink = Rgb::from_hex(if theme.dark { 0xf6ca72 } else { 0x704400 });
                let height = display(21) * lines;
                let text_style = TextStyle {
                    foreground: Some(ink),
                    ..body
                };
                row([
                    label("linked-warning-icon", "")
                        .height(side)
                        .width(side)
                        .control_style(ControlStyle {
                            image: Some(asset!("triangle-alert")),
                            text: text_style,
                            ..Default::default()
                        }),
                    label(key, text).height(height).control_style(ControlStyle {
                        text: text_style,
                        wrap_label: true,
                        ..Default::default()
                    }),
                ])
                .gap(10)
                .padding(12)
                .height(height + 24)
                .center_items()
                .background(crate::appearance::overlay(theme.window, ink, 12))
                .corner_radius(12)
            } else {
                label(key, text)
                    .height(display(21) * lines)
                    .control_style(ControlStyle {
                        text: body,
                        wrap_label: true,
                        ..Default::default()
                    })
            }
        };
        let mut parts = Vec::new();
        if let Some(prompt) = &self.offer.prompt {
            parts.push(description("linked-text", &prompt.text));
            if prompt.removed_hidden_characters {
                parts.push(description(
                    "link-warning",
                    "Hidden characters were removed.",
                ));
            }
        }
        if let Some(connection) = &inbox.pages.connection {
            parts.push(description(
                "linked-host",
                inbox
                    .pages
                    .origin
                    .as_deref()
                    .unwrap_or_else(|| display_name(&connection.host)),
            ));
        }
        if let Route::Create(target) | Route::Prepared(target, _) = &self.offer.route {
            let destination = target
                .repository
                .as_deref()
                .or(target.pull_request.as_deref())
                .unwrap_or("New thread");
            parts.push(description("linked-target", destination));
            if let Some(provider) = &target.provider {
                parts.push(description("linked-provider", provider));
            }
            if let Some(model) = &target.model {
                parts.push(description("linked-model", model));
            }
        }
        if let Some(id) = self.offer.thread() {
            let name = inbox.threads.iter().find(|t| t.id == id).map_or_else(
                || id.to_owned(),
                |thread| format!("{} · {id}", display_name(&thread.title)),
            );
            parts.push(description("linked-thread", &name));
        }
        if let Route::Prepared(_, link) = &self.offer.route {
            if let MobileLinkStatus::Ready {
                model,
                model_fallback,
                without_project,
                ..
            } = &link.state
            {
                if *without_project {
                    parts.push(description(
                        "linked-without-project",
                        "This thread has no project.",
                    ));
                }
                if *model_fallback {
                    parts.push(description(
                        "linked-fallback",
                        &format!("The requested model is unavailable. This thread uses {model}."),
                    ));
                }
            }
        }
        if let Some(error) = self.error {
            parts.push(description("link-error", error));
        }
        let command = |key, title: &'static str, event| {
            let caption = TextStyle {
                size: body.size.min(28),
                ..body
            };
            let lines = caption
                .wrapped_lines(title, width - 26., 5)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_else(|| review_lines(title, width - 26., caption.size, 5));
            let alternate = key == "without-project";
            let ink = if alternate {
                p.palette.accent[4]
            } else {
                p.palette.surface[0]
            };
            button(key, title, event)
                .height((display(21) * lines + 16).max(44))
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(ink)),
                        ..caption
                    },
                    radius: 8,
                    wrap_label: true,
                    fill: (!alternate).then(|| Rgb::from_hex(p.palette.accent[4])),
                    ..Default::default()
                })
        };
        if let Some(opening) = opening {
            opening.controls(&mut parts, description, command);
        } else {
            let prepare = matches!(self.offer.route, Route::Create(_));
            let title = if prepare {
                "Prepare on computer"
            } else if self.saving() {
                "Saving draft…"
            } else if self.phase == Phase::Reading {
                "Opening…"
            } else if self.offer.prompt.is_none() {
                "Open thread"
            } else if self.expected.is_empty() {
                "Open draft"
            } else {
                "Append to saved draft"
            };
            let ready = active
                && self.phase == Phase::Ready
                && self
                    .offer
                    .destination(inbox)
                    .is_some_and(|current| current == self.expected);
            let (key, event) = if prepare {
                ("prepare-linked-draft", Link::Prepare(self.offer.key))
            } else {
                ("open-linked-draft", Link::Open(self.offer.key))
            };
            parts.push(command(key, title, action(event)).enabled(ready));
        }
        let page = column([
            header,
            spacer()
                .height(1)
                .background(Rgb::from_hex(p.palette.surface[2])),
            column(parts)
                .gap(12)
                .padding(16)
                .scroll_y_fit("link-review")
                .scroll_label("Review linked draft"),
        ])
        .gap(0)
        .width(760);
        row([spacer(), page, spacer()]).gap(0)
    }
}

impl Paired {
    pub(in crate::companion::paired) fn link_notice(
        &self,
        error: PromptLinkError,
        mut bounds: Rect,
    ) -> View<Action> {
        let theme = theme_for(self.mode);
        let message = error.to_string();
        let width = (bounds.width - 110.).max(1.);
        let size = display(13).min(if bounds.height < 480. { 16 } else { 24 });
        let style = TextStyle { size, ..theme.body };
        let lines = style
            .wrapped_lines(&message, width, 18)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or_else(|| review_lines(&message, width, size, 18));
        let height = (lines * (size + 6) + 18).max(44);
        let notice = crate::companion::conversation::notice(
            theme,
            &message,
            true,
            ("invalid-link-icon", "invalid-link"),
            size,
            height,
        );
        let close = button(
            "dismiss-invalid-link",
            "Dismiss link error",
            action(Link::DismissError),
        )
        .width(44)
        .height(44)
        .control_style(ControlStyle {
            image: Some(asset!("x")),
            icon_only: true,
            text: style,
            ..Default::default()
        });
        let banner = row([notice, close])
            .gap(4)
            .center_items()
            .padding(6)
            .height(height + 12);
        bounds.height = (bounds.height - f64::from(height + 12)).max(1.);
        column([banner, self.page(bounds)]).gap(0)
    }
}
