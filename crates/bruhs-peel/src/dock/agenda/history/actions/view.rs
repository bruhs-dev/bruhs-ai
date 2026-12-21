use super::*;

fn status(key: Key, message: &str, narrow: bool) -> View<Action> {
    label(key, message.to_owned())
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            leading: true,
            ..Default::default()
        })
        .height(if narrow { 66 } else { 36 })
}
impl State {
    pub(in crate::dock::agenda::history) fn has_foreign(&self) -> bool {
        self.foreign.is_some()
    }
}
impl detail::Detail {
    pub(in crate::dock::agenda::history) fn click(&self, intent: Intent) -> Action {
        command(Command::Service(self.intent(intent)))
    }
    pub(in crate::dock::agenda::history) fn summary_controls(
        &self,
        can_write: bool,
        extract: bool,
        narrow: bool,
        body: &mut Vec<View<Action>>,
    ) {
        let controls = &self.services;
        let action = |key, title, intent| button(key, title, self.click(intent)).height(32);
        if let Some(message) = controls.message {
            body.push(status("meeting-message", message, narrow));
        }
        if controls.busy {
            return;
        }
        let Ok(saved) = &self.record.checkpoint else {
            body.push(status("meeting-unresolved", INVALID, narrow));
            return;
        };
        if saved.is_some() {
            body.push(status("meeting-unresolved","A previous meeting request may have finished. Load the latest saved meeting to check. Generation won’t restart automatically.",narrow));
        }
        if !can_write {
            return;
        }
        if saved.is_some() || controls.foreign.is_some() {
            if saved.is_some() {
                body.push(action("meeting-load", "Load latest meeting", Intent::Load));
            } else {
                body.push(action(
                    "meeting-check",
                    "Check server requests",
                    Intent::Check,
                ));
            }
            if controls.foreign.is_some() || saved.as_ref().is_some_and(|c| c.generation.is_some())
            {
                body.push(action(
                    "meeting-cancel-generation",
                    if controls.foreign.is_some() {
                        "Cancel other client’s request"
                    } else {
                        "Cancel generation"
                    },
                    Intent::Cancel,
                ));
            }
            return;
        }
        if self.record.summary.is_none() || controls.more {
            let generate = action(
                "meeting-generate",
                if self.record.summary.is_none() {
                    "Generate summary"
                } else {
                    "Re-summarize"
                },
                Intent::Generate,
            );
            let brief = if extract && !self.record.skip_observations {
                "Generate from the saved transcript and extract observations."
            } else {
                "Generate a summary from the saved transcript."
            };
            let theme = appearance::theme();
            let accent = peel::Rgb::from_hex(appearance::prose().palette.accent[4]);
            let generate = generate
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(theme.window),
                        font: appearance::medium(),
                        size: 13,
                        ..theme.body
                    },
                    fill: Some(accent),
                    centered: true,
                    radius: 8,
                    ..Default::default()
                })
                .background(accent)
                .corner_radius(8);
            let title = heading(
                "meeting-summary-title",
                if self.record.summary.is_none() {
                    "Summary"
                } else {
                    "Summary actions"
                },
            )
            .height(32);
            let hint = label("meeting-generate-hint", brief)
                .control_style(ControlStyle {
                    text: theme.body,
                    wrap_label: true,
                    leading: true,
                    ..Default::default()
                })
                .height(if narrow { 54 } else { 30 });
            let (rows, height) = if narrow {
                (vec![title, hint, generate], 166)
            } else {
                (
                    vec![
                        row([title, generate.width(160)]).height(32).center_items(),
                        hint,
                    ],
                    100,
                )
            };
            body.push(
                column(rows)
                    .padding_xy(16, 14)
                    .gap(8)
                    .height(height)
                    .background(theme.surface)
                    .corner_radius(8),
            );
        }
        if controls.more {
            body.push(self.remove_button());
            body.push(action(
                "meeting-check",
                "Check server requests",
                Intent::Check,
            ));
            body.push(action(
                "meeting-skip",
                if self.record.skip_observations {
                    "Allow observation extraction"
                } else {
                    "Skip observation extraction"
                },
                Intent::Skip,
            ));
            if self.record.summary.is_some() && extract && !self.record.skip_observations {
                body.push(action(
                    "meeting-extract",
                    "Extract observations again",
                    Intent::Extract,
                ));
            }
        }
    }

    pub(in crate::dock::agenda::history) fn app_context(
        &self,
        narrow: bool,
        body: &mut Vec<View<Action>>,
    ) {
        let theme = appearance::theme();
        body.push(
            label("meeting-local-focus", "Local focus: off")
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    ..Default::default()
                })
                .height(20),
        );
        body.push(status("meeting-focus-privacy","Only local app names and bundle IDs are sampled every 2s. No images, window titles, URLs or AI upload. App changes don’t establish what was shared.",narrow));
        match &self.services.context {
            Some(Ok(rows)) if !rows.is_empty() => {
                let mut text = TextBuffer::default();
                text.push_styled(
                    &format!(
                        "Latest {} of {} saved app changes, screenshot unavailable",
                        rows.len().min(10),
                        rows.len()
                    ),
                    theme.secondary,
                );
                for item in rows.iter().rev().take(10) {
                    let stamp = wall(item.observed_at_ms)
                        .map(|time| time.format(bruhs_ui::clock_format::pattern()).to_string())
                        .unwrap_or_default();
                    text.push(&format!("\n{stamp}  {}", item.label()));
                }
                body.push(
                    document(
                        "meeting-focus-history",
                        "Saved app changes",
                        text.snapshot(),
                    )
                    .height(54 + u16::try_from(rows.len().min(7)).unwrap_or(7) * 20),
                );
            }
            Some(Err(())) => body.push(status("meeting-focus-error", FOCUS_ERROR, narrow)),
            _ => {}
        }
    }
}
