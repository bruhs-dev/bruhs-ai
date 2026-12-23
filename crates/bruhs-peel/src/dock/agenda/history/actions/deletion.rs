use super::*;
use bruhs_models::MeetingFolder;

const DELETE: Key = "meeting-delete";
const CANCEL: Key = "meeting-delete-cancel";
const CONFIRM: Key = "meeting-delete-confirm";
const TITLE: &str = "Delete meeting";
const BODY: &str = concat!(
    "This permanently deletes the meeting, its transcript and summary, ",
    "and the observations People learned from it. Notes linked to it and tasks ",
    "made from it stay. Audio files that capture saved on this Mac are not deleted."
);

#[derive(Clone)]
pub(super) enum Step {
    Ask,
    Decide(Arc<()>, bool),
    Completed(Arc<()>, Result<Arc<Vec<MeetingFolder>>, &'static str>),
}

impl detail::Detail {
    pub(in crate::dock::agenda::history) fn confirming_delete(&self) -> bool {
        self.services.removal.is_some()
    }
    fn removal(&self, step: Step) -> Action {
        self.intent(Intent::More).emit(Event::Remove(step))
    }
    pub(super) fn remove_button(&self) -> View<Action> {
        button(DELETE, TITLE, self.removal(Step::Ask))
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(appearance::danger_text()),
                    ..appearance::theme().body
                },
                ..Default::default()
            })
            .height(32)
    }
    pub(in crate::dock::agenda::history) fn deletion_dialog(
        &self,
        bounds: Rect,
    ) -> Option<Dialog<Action>> {
        let token = self.services.removal.as_ref()?;
        let dismiss = self.removal(Step::Decide(token.clone(), false));
        let theme = appearance::theme();
        let width = (bounds.width - 32.).clamp(0., 448.);
        let warning = if width < 330. {
            202
        } else if width < 404. {
            160
        } else {
            116
        };
        let height = (bounds.height - 32.).clamp(0., f64::from(warning + 130));
        let busy = self.services.busy;
        let prose = appearance::prose();
        let heading = row([
            label("meeting-delete-heading", TITLE).control_style(ControlStyle {
                text: peel::TextStyle {
                    size: 16,
                    font: prose.heading,
                    ..theme.body
                },
                ..Default::default()
            }),
            button("meeting-delete-close", "Close", dismiss.clone())
                .width(28)
                .enabled(!busy)
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::CLOSE, "").bytes),
                    svg_size: Some(16),
                    icon_only: true,
                    text: theme.secondary,
                    ..Default::default()
                }),
        ])
        .height(28)
        .center_items()
        .gap(4);
        let buttons = row([
            spacer(),
            button(CANCEL, "Cancel", dismiss.clone())
                .control_style(ControlStyle {
                    accessibility_label: Some("Cancel deletion".into()),
                    text: appearance::small_action(),
                    ..Default::default()
                })
                .enabled(!busy)
                .width(70),
            button(
                CONFIRM,
                if busy { "Deleting…" } else { "Delete" },
                self.removal(Step::Decide(token.clone(), true)),
            )
            .background(peel::Rgb::from_hex(0xbf2a23))
            .corner_radius(7)
            .control_style(ControlStyle {
                accessibility_label: Some(TITLE.into()),
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(0xfef2f2)),
                    ..appearance::small_action()
                },
                ..Default::default()
            })
            .enabled(!busy)
            .width(if busy { 100 } else { 64 }),
        ])
        .gap(8)
        .height(28);
        let content = column([
            heading,
            label(
                "meeting-delete-name",
                format!("{}  ·  {}", self.record.when, self.record.title),
            )
            .height(18)
            .control_style(ControlStyle {
                text: theme.secondary,
                ..Default::default()
            }),
            label("meeting-delete-detail", BODY)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        size: 14,
                        font: prose.code,
                        ..theme.body
                    },
                    wrap_label: true,
                    ..Default::default()
                })
                .height(warning),
            buttons,
        ])
        .padding(16)
        .gap(8);
        let body = appearance::modal_panel(content);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body,
            dismiss,
        })
    }
}

impl Sidebar {
    pub(super) fn remove_meeting(
        &mut self,
        ticket: Edit,
        step: Step,
        allowed: bool,
        modal: bool,
        cx: &mut Context<Action>,
    ) {
        let agenda = &mut self.dock.agenda;
        let Some(detail) = &mut agenda.history.summary else {
            return;
        };
        let state = &mut detail.services;
        let current = |ticket: &Arc<()>| {
            state
                .removal
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(now, ticket))
        };
        match step {
            Step::Ask
                if !modal
                    && !state.busy
                    && allowed
                    && state.more
                    && !detail.showing
                    && state.foreign.is_none()
                    && ticket.record.checkpoint == Ok(None) =>
            {
                state.removal = Some(Arc::new(()));
                cx.focus(CANCEL);
            }
            Step::Decide(key, delete) if current(&key) && !state.busy => {
                if !delete || !allowed {
                    state.removal = None;
                    cx.focus(if allowed { DELETE } else { "meeting-summary" });
                    return;
                }
                let Some((path, host)) = self
                    .dock
                    .library
                    .source
                    .clone()
                    .zip(self.dock.library.meeting_host.clone())
                else {
                    return;
                };
                let folders = agenda.meeting_folders.clone();
                if cx.submit(WRITE, move || {
                    let result = store::remove(&path, host.as_ref(), &ticket.record, folders);
                    ticket.emit(Event::Remove(Step::Completed(key, result)))
                }) {
                    state.busy = true;
                    cx.announce("Deleting meeting…");
                } else {
                    cx.announce("Another meeting request is in progress.");
                }
            }
            Step::Completed(key, result) if current(&key) && state.busy => {
                state.busy = false;
                state.removal = None;
                match result {
                    Err(message) => {
                        state.message = Some(message);
                        cx.announce(message);
                        cx.focus(DELETE);
                    }
                    Ok(folders) => {
                        agenda.history.clear(cx);
                        let changed = agenda.meeting_folders != folders;
                        agenda.meeting_folders = folders;
                        agenda.rebuild_folders();
                        if changed {
                            self.schedule_checkpoint(cx, false);
                        }
                        self.show_agenda(true, false, cx);
                        cx.announce("Meeting deleted.");
                    }
                }
            }
            _ => {}
        }
    }
}
