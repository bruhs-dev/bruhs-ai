use super::*;

fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(38)
}

fn toggle(keys: [Key; 2], title: Key, on: bool, active: bool, change: Change) -> View<Action> {
    let theme = appearance::theme();
    row([
        label(keys[0], title).control_style(ControlStyle {
            wrap_label: true,
            ..Default::default()
        }),
        appearance::controls()
            .switch(
                keys[1],
                title,
                (on, active),
                act(change),
                theme.surface,
                theme.window,
            )
            .height(36),
    ])
    .center_items()
    .gap(8)
    .height(40)
}

impl Number {
    fn row(self, p: &MeetingPrefs, active: bool, page: &Page) -> View<Action> {
        let (keys, title) = match self {
            Self::Attendees => (
                [
                    "meetings-attendees-label",
                    "meetings-attendees-minus",
                    "meetings-attendees",
                    "meetings-attendees-plus",
                ],
                "Minimum attendees",
            ),
            Self::Delay => (
                [
                    "meetings-delay-label",
                    "meetings-delay-minus",
                    "meetings-delay",
                    "meetings-delay-plus",
                ],
                "Seconds after the event ends",
            ),
            Self::Speakers => (
                [
                    "meetings-max-label",
                    "meetings-max-minus",
                    "meetings-max",
                    "meetings-max-plus",
                ],
                "Max speakers",
            ),
            Self::Threshold => (
                [
                    "meetings-threshold-label",
                    "meetings-threshold-minus",
                    "meetings-threshold",
                    "meetings-threshold-plus",
                ],
                "Linking threshold",
            ),
        };
        let value = self.value(p);
        let text = match self {
            Self::Threshold => format!("{:.2}", p.diarize.cross_meeting_linking_threshold),
            _ => value.to_string(),
        };
        let (min, max, _) = self.limits();
        let adjust = |key, increase| {
            let (sign, verb, enabled) = if increase {
                ("+", "Increase", value < max)
            } else {
                ("−", "Decrease", value > min)
            };
            button(key, sign, act(Change::Adjust(self, increase)))
                .control_style(ControlStyle {
                    accessibility_label: Some(format!("{verb} {title}")),
                    ..Default::default()
                })
                .enabled(active && enabled)
                .width(36)
                .height(30)
        };
        row([
            label(keys[0], title).control_style(ControlStyle {
                wrap_label: true,
                ..Default::default()
            }),
            adjust(keys[1], false),
            if matches!(self, Self::Attendees | Self::Delay) {
                let value = page
                    .typing
                    .as_ref()
                    .filter(|(field, _)| *field == self)
                    .map_or(&text, |(_, text)| text);
                let edit: fn(String) -> Action = if self == Self::Attendees {
                    |text| act(Change::Type(Number::Attendees, text))
                } else {
                    |text| act(Change::Type(Number::Delay, text))
                };
                input(keys[2], title, value, edit)
                    .select_on_focus()
                    .on_arrows(
                        act(Change::Adjust(self, true)),
                        act(Change::Adjust(self, false)),
                    )
                    .on_blur(act(Change::Commit(self)))
                    .on_submit(act(Change::Commit(self)))
                    .enabled(active)
                    .width(60)
                    .height(30)
            } else {
                label(keys[2], text).width(60)
            },
            adjust(keys[3], true),
        ])
        .gap(5)
        .center_items()
        .height(40)
    }
}

fn choose(menu: Menu, title: Key, value: &str, editable: bool, narrow: bool) -> View<Action> {
    let key = match menu {
        Menu::Provider => "meetings-provider-label",
        Menu::Live => "meetings-live-label",
        Menu::Final => "meetings-final-label",
        Menu::Audio | Menu::Manual => unreachable!(),
    };
    let select = button(menu.focus(), format!("{value}  ▾"), act(Change::Menu(menu)))
        .enabled(editable)
        .height(32);
    if narrow {
        column([label(key, title).height(20), select])
            .gap(5)
            .height(57)
    } else {
        row([label(key, title), select.width(291)])
            .center_items()
            .gap(8)
            .height(40)
    }
}

fn model_name(model: WhisperModel) -> &'static str {
    let title = model.descriptor().label;
    title.split(", ").next().unwrap_or(title)
}

fn options(menu: Menu, p: &MeetingPrefs) -> View<Action> {
    let (title, names, selected) = if menu == Menu::Provider {
        (
            "Transcription provider",
            Provider::ALL
                .iter()
                .map(|choice| choice.label().to_owned())
                .collect::<Vec<_>>(),
            Provider::ALL
                .iter()
                .position(|choice| *choice == p.transcription.provider),
        )
    } else {
        let (title, model) = if menu == Menu::Final {
            ("Final transcript model", p.whisper_model)
        } else {
            ("Live preview model", p.live_whisper_model)
        };
        (
            title,
            WhisperModel::all()
                .iter()
                .map(|m| {
                    let d = m.descriptor();
                    format!("{} ({} MB)", d.label, d.size_mb)
                })
                .collect::<Vec<_>>(),
            WhisperModel::all()
                .iter()
                .position(|choice| *choice == model),
        )
    };
    let rows = Rows::new(
        names
            .into_iter()
            .enumerate()
            .map(|(i, n)| Item::new(i as u64, n)),
    )
    .expect("unique meeting choices");
    let mut body = vec![heading("meetings-choice-title", title).height(28)];
    if menu == Menu::Provider {
        body.push(note("meetings-server-warning","An OpenAI compatible server receives meeting audio for final transcription. Live previews stay on this device."));
    }
    body.push(
        list_box(MODELS, title, rows, |id| act(Change::Select(id)))
            .initial_selection(selected.unwrap_or_default() as u64)
            .wrap_navigation()
            .height(160),
    );
    body.push(
        button("meetings-choice-back", "Cancel", act(Change::Close))
            .width(100)
            .height(34),
    );
    column(body).gap(12)
}

impl Page {
    fn audio(&self) -> View<Action> {
        let mut body = vec![
            heading("meetings-access-title","Set up meeting audio").height(28),
            note("meetings-access-intro","Choose which audio to record. macOS may ask for permission. This setup won’t start a recording."),
        ];
        if self.checking.is_some() {
            body.push(note("meetings-checking", "Checking audio access…"));
        } else {
            if let Some(error) = &self.notice {
                body.push(note("meetings-access-error", error.clone()));
            }
            body.push(
                button(
                    "meetings-audio-both",
                    "Microphone and system audio",
                    act(Change::Audio(Mode::MicrophoneAndSystem)),
                )
                .height(36),
            );
            body.push(
                button(
                    "meetings-audio-microphone",
                    "Microphone only",
                    act(Change::Audio(Mode::MicrophoneOnly)),
                )
                .height(36),
            );
        }
        body.push(
            button("meetings-cancel-audio", "Cancel", act(Change::Close))
                .width(100)
                .height(34),
        );
        column(body).gap(12)
    }

    fn recording(&self, p: &MeetingPrefs, editable: bool, access: bool) -> View<Action> {
        let a = p.auto_record;
        let mut rows = vec![toggle(
            ["meetings-auto-label", AUTO],
            "Auto-record calendar meetings",
            a.enabled,
            editable && (a.enabled || access),
            Change::Auto,
        )];
        if access {
            let mode = match p.audio_mode {
                None => "Set up meeting audio",
                Some(Mode::MicrophoneOnly) => "Meeting audio · Microphone only",
                Some(Mode::MicrophoneAndSystem) => "Meeting audio · Microphone and system",
            };
            rows.insert(
                0,
                button(Menu::Manual.focus(), mode, act(Change::Menu(Menu::Manual)))
                    .height(36)
                    .enabled(editable),
            );
        }
        rows.push(note("meetings-recorder-hint", "This window saves recording preferences. Automatic recording requires an active meeting recorder."));
        if a.enabled {
            if !a.prompt_before_starting {
                rows.push(note(
                    "meetings-automatic-warning",
                    "Recording starts without asking when an event begins.",
                ));
            }
            rows.extend([
                Number::Attendees.row(p, editable, self),
                Number::Delay.row(p, editable, self),
                toggle(
                    ["meetings-ask-label", "meetings-ask"],
                    "Ask before recording",
                    a.prompt_before_starting,
                    editable,
                    Change::Prompt,
                ),
                toggle(
                    ["meetings-detect-label", "meetings-detect"],
                    "Detect meetings from audio activity",
                    a.audio_driven_enabled,
                    editable,
                    Change::Detection,
                ),
                note(
                    "meetings-detect-hint",
                    "The meeting recorder uses your microphone locally to suggest recordings.",
                ),
            ]);
        } else if !access && editable {
            rows.push(note(
                "meetings-access-unavailable",
                "Connect the local capture service to set up automatic recording.",
            ));
        }
        if !p.suppressed_events.is_empty() {
            let mut list: Vec<_> = p.suppressed_events.iter().collect();
            list.sort();
            let n = list.len();
            let i = self.exclusion.min(n - 1);
            let value = list[i];
            rows.push(note(
                "meetings-exclusions",
                format!("Excluded from auto-recording · {} of {}", i + 1, n),
            ));
            let mut actions = vec![label("meetings-exclusion", value.clone())];
            if n > 1 {
                actions.push(
                    button("meetings-next-exclusion", "Next", act(Change::Next))
                        .width(68)
                        .enabled(editable),
                );
            }
            actions.push(
                button(
                    "meetings-remove-exclusion",
                    "Remove",
                    act(Change::Remove(value.clone())),
                )
                .width(92)
                .enabled(editable),
            );
            rows.push(row(actions).gap(8).height(34).center_items());
        }
        card(rows, 0)
    }

    pub(in crate::dock::settings) fn view(&self, sidebar: &Sidebar, width: f64) -> View<Action> {
        let Some(p) = sidebar.dock.meetings.prefs.as_deref() else {
            return note(
                "meetings-invalid",
                "These settings were saved in an unsupported format. They’ve been left unchanged.",
            );
        };
        if let Some(menu) = self.menu {
            return if matches!(menu, Menu::Audio | Menu::Manual) {
                self.audio()
            } else {
                options(menu, p)
            };
        }
        let editable = sidebar.can_edit_meetings();
        let mut body = Vec::new();
        if !editable {
            body.push(note(
                "meetings-read-only",
                "Meeting preferences are read only in this window.",
            ));
        }
        body.extend([
            heading("meetings-transcription-title", "Transcription").height(26),
            transcription(p, editable, width < 516.),
            heading("meetings-recording-title", "Recording").height(26),
            self.recording(p, editable, sidebar.dock.meetings.audio.is_some()),
            heading("meetings-speakers-title", "Speakers").height(26),
            speakers(p, editable, self),
        ]);
        column(body).gap(12)
    }
}

fn card(rows: Vec<View<Action>>, extra: u16) -> View<Action> {
    let height = 18 + 42 * u16::try_from(rows.len()).expect("bounded meeting settings") + extra;
    column(rows)
        .height(height)
        .gap(2)
        .padding_xy(14, 10)
        .background(appearance::theme().surface)
        .corner_radius(12)
}

fn transcription(p: &MeetingPrefs, editable: bool, narrow: bool) -> View<Action> {
    let mut rows = vec![choose(
        Menu::Provider,
        "Transcription provider",
        p.transcription.provider.label(),
        editable,
        narrow,
    )];
    if p.transcription.provider == Provider::OpenAiCompatible {
        rows.push(note("meetings-server-audio","Sends meeting audio to your server for the final transcript. Choose a model that returns verbose_json segments."));
        rows.push(label("meetings-server-model-title", "Server transcription model").height(20));
        rows.push(
            input(
                "meetings-server-model",
                "Model ID from your server",
                &p.transcription.remote_model,
                |v| act(Change::Model(v)),
            )
            .height(34)
            .enabled(editable),
        );
        if let Err(error) = p.transcription.validate() {
            rows.push(note("meetings-model-error", error.to_string()));
        }
    } else {
        rows.push(choose(
            Menu::Final,
            "Final transcript model",
            model_name(p.whisper_model),
            editable,
            narrow,
        ));
        rows.push(note(
            "meetings-download",
            "Whisper models download on first use.",
        ));
    }
    rows.push(choose(
        Menu::Live,
        "Live preview model",
        model_name(p.live_whisper_model),
        editable,
        narrow,
    ));
    rows.push(note(
        "meetings-preview-hint",
        "Live previews run on this device during recording.",
    ));
    card(rows, if narrow { 51 } else { 0 })
}

fn speakers(p: &MeetingPrefs, editable: bool, page: &Page) -> View<Action> {
    let d = p.diarize;
    let mut rows = vec![
        toggle(
            ["meetings-separate-label", "meetings-separate"],
            "Separate remote speakers",
            d.subspeaker_enabled,
            editable,
            Change::Separate,
        ),
        note(
            "meetings-separate-hint",
            "Downloads about 30 MB on first use.",
        ),
    ];
    if d.subspeaker_enabled {
        rows.push(Number::Speakers.row(p, editable, page));
    }
    rows.extend([
        toggle(
            ["meetings-video-label", "meetings-video"],
            "Read participant names from video",
            d.video_ocr_enabled,
            editable,
            Change::Video,
        ),
        note(
            "meetings-video-hint",
            "Runs locally and requires Screen Recording permission.",
        ),
        toggle(
            ["meetings-link-label", "meetings-link"],
            "Link voices across meetings",
            d.cross_meeting_linking_auto,
            editable,
            Change::Link,
        ),
    ]);
    if d.cross_meeting_linking_auto {
        rows.push(Number::Threshold.row(p, editable, page));
        rows.push(note(
            "meetings-threshold-hint",
            "Higher thresholds reduce false matches. The default is 0.75.",
        ));
    }
    rows.push(toggle(
        ["meetings-save-notes-label", "meetings-save-notes"],
        "Save notes by speaker",
        p.personality.extract_observations,
        editable,
        Change::Observe,
    ));
    rows.push(note(
        "meetings-save-notes-hint",
        "Include topics, decisions and quotes from meeting summaries.",
    ));
    card(rows, 0)
}
