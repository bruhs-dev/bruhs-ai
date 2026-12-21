use super::*;
use peel::input;

impl Recorder {
    pub(super) fn primary(&self) -> Key {
        match self.state.phase {
            Phase::Live(_) => STOP,
            Phase::Unknown(_) => CHECK,
            Phase::Finish(..) | Phase::Cache(_) => SAVE,
            Phase::Idle => RECORD,
        }
    }
    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let review = self.review.as_ref()?;
        let prefs = &review.prefs;
        let source = match prefs.audio_mode {
            Some(Mode::MicrophoneOnly) => "Microphone only",
            Some(Mode::MicrophoneAndSystem) => "Microphone and system audio",
            None => "Set up meeting audio before recording.",
        };
        let transcription = match prefs.transcription.provider {
            TranscriptionProvider::LocalWhisper => {
                "Whisper transcribes audio on this Mac. Models may download on first use."
                    .to_owned()
            }
            TranscriptionProvider::OpenAiCompatible if prefs.transcription.validate().is_err() => {
                "Set a transcription model in Meetings settings.".to_owned()
            }
            TranscriptionProvider::OpenAiCompatible => format!(
                "Audio goes to your configured transcription server using {}.",
                prefs.transcription.remote_model
            ),
        };
        let dismiss = event(Edit::Cancel);
        let width = (bounds.width - 24.).clamp(0., 478.);
        let height = (bounds.height - 24.).clamp(0., 448.);
        let mut lines = vec![
            heading("meeting-recording-heading", "Record meeting").height(28),
            if review.owner.is_some() {
                label("meeting-recording-title", review.title.as_str())
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(48)
            } else {
                input(
                    "meeting-recording-title",
                    "Meeting title",
                    &review.title,
                    |s| event(Edit::Title(s)),
                )
                .select_on_focus()
                .height(34)
            },
            label("meeting-recording-source", source).height(26),
            note("meeting-recording-transcription", transcription),
        ];
        if review.owner.is_some() {
            lines.push(note(
                "meeting-recording-event-link",
                "This meeting will be linked to the saved calendar event.",
            ));
        }
        if prefs.diarize.video_ocr_enabled && prefs.audio_mode == Some(Mode::MicrophoneAndSystem) {
            lines.push(note(
                "meeting-recording-video",
                "Video frames are used to read participant names.",
            ));
        }
        if prefs.diarize.cross_meeting_linking_auto {
            lines.push(note(
                "meeting-recording-voices",
                "Speaker voices may be linked across meetings.",
            ));
        }
        lines.extend([
            button(SETTINGS,"Meetings settings",event(Edit::Configure)).height(32),
            note("meeting-recording-permission","Get everyone’s permission before you start. Closing this window will try to stop the recording."),
        ]);
        let actions = row([
            button(CANCEL, "Cancel", dismiss.clone()).width(84),
            spacer(),
            button(START, "Start recording", event(Edit::Start(review.owner)))
                .button_binding(&review.start_binding)
                .enabled(review.valid())
                .width(148),
        ])
        .height(34);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column([
                column(lines)
                    .gap(8)
                    .scroll_y_fit("meeting-recording-review"),
                actions,
            ])
            .padding(16)
            .gap(12)
            .background(appearance::theme().surface)
            .corner_radius(12),
            dismiss,
        })
    }
}
fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(46)
}

impl Sidebar {
    pub(crate) fn recording_panel(&self) -> Option<peel::CompactPanel> {
        let recorder = &self.dock.recording;
        if !recorder.compact || self.dock.open() || !matches!(recorder.state.phase, Phase::Live(_))
        {
            return None;
        }
        let busy = recorder.busy.is_some();
        Some(peel::CompactPanel {
            title: "Meeting dock",
            status: if busy {
                "Stopping"
            } else if recorder.state.message.is_some() {
                "Needs review"
            } else {
                "Live"
            },
            started: recorder.state.started,
            expand: EXPAND,
            expand_label: "Expand meeting dock",
            action: STOP,
            action_title: "Stop",
            action_label: "Stop recording",
            busy,
        })
    }
    pub(crate) fn recording_wrap(&self, body: View<Action>) -> View<Action> {
        if let Some(bar) = self.recording_bar() {
            column([body, bar]).gap(0)
        } else {
            body
        }
    }
    pub(crate) fn recording_bar(&self) -> Option<View<Action>> {
        let recorder = &self.dock.recording;
        let state = &recorder.state;
        let visible = self.dock.page == Page::Meetings;
        let (name, mut actions) = if let Phase::Live(id) = &state.phase {
            let (key, title) = if recorder.compact {
                (EXPAND, "Expand")
            } else {
                (COLLAPSE, "Compact")
            };
            (
                recorder.busy.unwrap_or("● Recording meeting"),
                vec![
                    button(
                        key,
                        title,
                        event(Edit::Compact(id.clone(), !recorder.compact)),
                    )
                    .width(88)
                    .control_style(ControlStyle {
                        accessibility_label: Some(
                            if recorder.compact {
                                "Expand meeting dock"
                            } else {
                                "Open meeting dock"
                            }
                            .into(),
                        ),
                        ..Default::default()
                    }),
                    button(STOP, "Stop recording", event(Edit::Stop(id.clone())))
                        .enabled(recorder.busy.is_none())
                        .width(136),
                ],
            )
        } else if let Some(progress) = recorder.busy {
            (progress, vec![])
        } else {
            match &state.phase {
                Phase::Idle if visible && self.recording_enabled() => (
                    "",
                    vec![
                        button(CHECK, "Check recording", event(Edit::Check)).width(142),
                        button(RECORD, "Record meeting…", event(Edit::Review))
                            .enabled(self.dock.meetings.prefs.is_some())
                            .width(152),
                    ],
                ),
                Phase::Idle if recorder.calendar_start && state.message.is_some() => (
                    "Meeting recording",
                    vec![button(DISMISS, "Dismiss", event(Edit::Dismiss)).width(85)],
                ),
                Phase::Finish(..) | Phase::Cache(_) => (
                    "Meeting not saved",
                    vec![button(SAVE, "Retry save", event(Edit::Save)).width(112)],
                ),
                Phase::Unknown(_) => (
                    "Check recording status",
                    vec![button(CHECK, "Check recording", event(Edit::Check)).width(144)],
                ),
                _ => return None,
            }
        };
        let mut body = vec![];
        if let Some(message) = state.message.filter(|_| recorder.busy.is_none()) {
            body.push(
                note("meeting-recording-message", message)
                    .alert("meeting-recording-alert", message),
            );
        }
        let mut row_items = vec![label("meeting-recording-status", name)];
        if state.saved && matches!(state.phase, Phase::Idle) && recorder.busy.is_none() {
            row_items = vec![label("meeting-recording-status", "Meeting saved")];
        }
        row_items.append(&mut actions);
        body.push(row(row_items).gap(6).height(32).center_items());
        let h = if body.len() == 2 { 94 } else { 46 };
        Some(
            column(body)
                .gap(2)
                .padding_xy(10, 7)
                .height(h)
                .background(appearance::theme().surface)
                .accessibility_group("meeting-recording-controls", "Meeting recording"),
        )
    }
}
