use super::*;
use bruhs_ui::controls::ButtonStyle;
use peel::{spacer, Dialog, Rect, TextStyle};

pub(super) fn history(
    title: &str,
    messages: &[LinkedThreadMessage],
    prepend: bool,
) -> TextSnapshot {
    let mut text = TextBuffer::default();
    let theme = appearance::theme();
    if !cfg!(target_os = "macos") {
        text.push_styled(title, theme.heading);
    } else {
        text.set_paragraph(Some(peel::Paragraph {
            line_height: 18,
            ..Default::default()
        }));
    }
    if cfg!(target_os = "macos") && messages.is_empty() {
        text.push_styled("No messages yet.", theme.secondary);
    }
    for (i, m) in messages.iter().enumerate() {
        if i > 0 || !cfg!(target_os = "macos") {
            text.push_styled("\n\n", theme.secondary);
        }
        text.push_styled(
            if m.assistant { "Assistant\n" } else { "You\n" },
            theme.secondary,
        );
        text.push(&m.text);
    }
    text.snapshot().start_at_top(prepend)
}

impl Page {
    pub(crate) fn scheduled_workspace(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if !cfg!(target_os = "macos")
            || !matches!(self.level, Level::History)
            || self.draft.reviewing()
        {
            return None;
        }
        let Thread::Scheduled { thread, .. } =
            self.projects.get(self.project)?.threads.get(self.thread)?
        else {
            return None;
        };
        let host = &self.sources[self.source];
        let theme = appearance::theme();
        let short = bounds.height < 580.;
        let gap = if short { 6 } else { 12 };
        let pending = self.pending.is_some();
        let button = |key, title: &str, action, enabled| {
            appearance::controls()
                .small_button(key, title, None, action, ButtonStyle::Outline, theme.window)
                .enabled(enabled)
        };
        let back_label = if self.scheduled {
            "Back to Scheduled tasks"
        } else {
            "Back to conversations"
        };
        let mut header = vec![
            button("linked-back", back_label, back(), !self.draft.sending()),
            spacer(),
        ];
        let enabled = !pending && !self.draft.sending();
        let split = bounds.width < 480.;
        let mut parts = vec![];
        if split {
            parts.push(row(header).gap(8).height(28));
            header = Vec::new();
        }
        if self.reconnectable.contains(&host.id) {
            header.push(button(
                "linked-reconnect",
                "Reconnect",
                act(Change::Reconnect),
                enabled,
            ));
        }
        header.push(button(
            "linked-refresh",
            "Refresh",
            act(Change::Refresh),
            enabled,
        ));
        if split {
            header.push(spacer());
        }
        parts.push(row(header).gap(8).height(28));
        let permission = if pending {
            "Checking shared access…"
        } else if self.draft.allowed() {
            "Replies enabled"
        } else {
            "Read only"
        };
        let secondary = |key, title: String| {
            label(key, title)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(18)
        };
        parts.push(
            row([
                secondary("linked-host", host.title.clone()),
                secondary("linked-address", host.address.clone()),
                secondary("linked-permission", permission.into()).width(if pending {
                    200
                } else {
                    136
                }),
            ])
            .gap(8)
            .height(18),
        );
        let title = if self.history.is_none() || thread.title.trim().is_empty() {
            "Conversation"
        } else {
            thread.title.as_str()
        };
        parts.push(
            label("linked-title", title)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 18,
                        ..theme.heading
                    },
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(24),
        );
        if pending {
            parts.push(label("linked-busy", "Loading conversation…"));
        } else {
            if let Some(history) = &self.history {
                if self.before.is_some() {
                    parts.push(
                        row([
                            button(
                                "linked-earlier",
                                "Load earlier messages",
                                act(Change::Earlier),
                                enabled,
                            ),
                            spacer(),
                        ])
                        .gap(0)
                        .height(28),
                    );
                }
                parts.push(
                    self.project_document(history.clone())
                        .control_style(ControlStyle {
                            fill: Some(theme.window),
                            text_padding: Some((0, 0)),
                            ..Default::default()
                        }),
                );
            } else {
                parts.push(
                    label("linked-error", self.error.as_deref().unwrap_or(CHANGED)).control_style(
                        ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        },
                    ),
                );
            }
            if self.draft.composing() {
                parts.push(self.draft.scheduled_composer(short));
            } else {
                parts.push(secondary(
                    "linked-read-only",
                    "Read-only conversation".into(),
                ));
            }
        }
        let content = column(parts)
            .gap(gap)
            .padding_xy(16, if short { 8 } else { 16 });
        Some(Dialog {
            bounds,
            body: column([spacer().height(44), content])
                .gap(0)
                .background(theme.window),
            dismiss: back(),
        })
    }
}
