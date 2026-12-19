use super::*;

impl Voice {
    fn microphone_card(&self, s: &Style) -> (View<Action>, u16) {
        let test = &self.page.test;
        let width = |title: &str| Controls::small_width(title, false);
        let mut parts = vec![select(
            Picker::Microphone,
            &self.caption(Picker::Microphone),
            Some(icons::MIC),
            s,
        )];
        let mut height = CONTROL;
        let status = match &self.page.microphones {
            Some(Err(error)) => Some(error.clone()),
            Some(Ok(names)) if names.is_empty() => Some("No microphone detected.".into()),
            Some(Ok(names)) => self
                .settings
                .ordered_microphones()
                .first()
                .cloned()
                .flatten()
                .filter(|name| !names.contains(name))
                .map(|_| "Disconnected. Using the system default.".into()),
            None => None,
        };
        let push_line = |parts: &mut Vec<View<Action>>, key, value: &str| {
            parts.push(spacer().height(8));
            parts.push(text(key, value, s.muted, 1));
            8 + LINE
        };
        if let Some(status) = &status {
            height += push_line(&mut parts, "voice-mic-status", status);
        }
        let mut actions = Vec::new();
        if test.capture.is_some() {
            let elapsed = test.level.elapsed_ms.load(Ordering::Relaxed);
            let peak = test.level.peak_percent.load(Ordering::Relaxed).min(100);
            height += push_line(
                &mut parts,
                "voice-mic-progress",
                &format!(
                    "Recording {}.{} s, input level {peak}%",
                    elapsed / 1000,
                    elapsed % 1000 / 100
                ),
            );
            actions.push(
                small(
                    "voice-mic-stop",
                    "Stop recording",
                    Edit::StopRecording,
                    ButtonStyle::Outline,
                    s,
                )
                .width(width("Stop recording")),
            );
        } else {
            if let Some(recording) = &test.recording {
                let ms = recording.duration_ms;
                height += push_line(
                    &mut parts,
                    "voice-mic-length",
                    &format!("Recorded {}.{} s", ms / 1000, ms % 1000 / 100),
                );
                let title = if test.playback.is_some() {
                    "Stop playback"
                } else {
                    "Play recording"
                };
                actions.push(small(
                    "voice-mic-play",
                    title,
                    Edit::Play,
                    ButtonStyle::Outline,
                    s,
                ));
                actions.push(spacer().width(4));
            }
            let title = if test.recording.is_none() {
                "Test microphone"
            } else {
                "Record again"
            };
            actions.push(
                small(
                    "voice-test-mic",
                    title,
                    Edit::TestMicrophone,
                    ButtonStyle::Outline,
                    s,
                )
                .enabled(!self.page.transcribing && test.playback.is_none()),
            );
        }
        if test.busy() || test.recording.is_some() {
            actions.push(spacer().width(4));
            let title = if test.capture.is_some() {
                "Cancel microphone test"
            } else {
                "Discard recording"
            };
            actions.push(small(
                "voice-mic-discard",
                title,
                Edit::Discard,
                ButtonStyle::Outline,
                s,
            ));
        }
        if test.recording.is_none() {
            let peak = if test.capture.is_some() {
                test.level.peak_percent.load(Ordering::Relaxed).min(100)
            } else {
                0
            };
            let palette = appearance::prose().palette;
            let lit = Rgb::from_hex(palette.accent[3]);
            let unlit = Rgb::from_hex(palette.surface[3]);
            let segments = (0..METER_SEGMENTS).map(|index| {
                spacer()
                    .height(METER_HEIGHT)
                    .background(if index * 100 < peak * METER_SEGMENTS {
                        lit
                    } else {
                        unlit
                    })
                    .corner_radius(2)
            });
            actions.push(spacer().width(12));
            actions.push(vcenter(row(segments).gap(2), METER_HEIGHT, SMALL));
        } else {
            actions.push(spacer());
        }
        parts.push(spacer().height(12));
        parts.push(row(actions).gap(0).height(SMALL));
        height += 12 + SMALL;
        if let Some(error) = &test.error {
            height += push_line(&mut parts, "voice-mic-error", error);
        }
        let body = row([
            spacer().width(ROW_INSET),
            column(parts).gap(0),
            spacer().width(ROW_INSET),
        ])
        .gap(0)
        .padding_xy(0, ROW_PADDING);
        card(vec![(body, height + 2 * ROW_PADDING)], s)
    }

    fn dictation_card(&self, shortcut: Option<&str>, s: &Style) -> (View<Action>, u16) {
        let title = match shortcut {
            Some(key) if !key.is_empty() => keyboard::display(key),
            _ => "Set shortcut".into(),
        };
        let description = if shortcut.is_some_and(|key| !key.is_empty()) {
            "Change dictation shortcut"
        } else {
            "Set dictation shortcut"
        };
        let edit_width = Controls::small_width(&title, false);
        let edit = button("voice-edit-shortcut", title.as_str(), voice(Edit::Shortcut))
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: s.text.foreground,
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!("{description}, {title}")),
                ..Default::default()
            })
            .width(edit_width);
        let mode = self.settings.shortcut_mode;
        card(
            vec![
                setting(
                    ("voice-row-shortcut", "voice-row-shortcut-detail"),
                    "Dictation shortcut",
                    "",
                    edit,
                    (edit_width, SMALL),
                    s,
                ),
                setting(
                    ("voice-row-shortcut-mode", "voice-row-shortcut-mode-detail"),
                    "Shortcut behavior",
                    mode.hint(),
                    select(Picker::Mode, mode.name(), None, s),
                    (CONTROL_WIDTH, CONTROL),
                    s,
                ),
            ],
            s,
        )
    }

    fn transcription_card(&self, s: &Style) -> (View<Action>, u16) {
        let destination = self.settings.destination;
        let mut rows = vec![setting(
            ("voice-row-destination", "voice-row-destination-detail"),
            "Transcribe with",
            match destination {
                Destination::Cloud(_) => "Audio is sent to this provider when recording stops.",
                Destination::Compatible => "Audio is sent to your server when recording stops.",
                _ => "",
            },
            select(Picker::Destination, destination.name(), None, s),
            (CONTROL_WIDTH, CONTROL),
            s,
        )];
        if destination == Destination::Local {
            rows.push(setting(
                ("voice-row-model", "voice-row-model-detail"),
                "Model",
                "Downloaded on first use.",
                select(
                    Picker::Model,
                    &self.caption(Picker::Model),
                    Some(icons::BRAIN),
                    s,
                ),
                (CONTROL_WIDTH, CONTROL),
                s,
            ));
        }
        if destination != Destination::Off {
            rows.push(setting(
                ("voice-row-language", "voice-row-language-detail"),
                "Language",
                "",
                select(
                    Picker::Language,
                    &self.caption(Picker::Language),
                    Some(icons::GLOBE),
                    s,
                ),
                (CONTROL_WIDTH, CONTROL),
                s,
            ));
        }
        for section in [Section::Options, Section::Dictionary, Section::Cleanup] {
            if section == Section::Options && destination == Destination::Off {
                continue;
            }
            let title = section_title(section);
            let open = button(section_key(section), title, voice(Edit::Section(section)))
                .control_style(ControlStyle {
                    text: s.title,
                    leading: true,
                    svg: Some(tinted(icons::CHEVRON_RIGHT, s.icon)),
                    preserve_svg_color: true,
                    svg_size: Some(14),
                    svg_spacing: 7,
                    text_padding: Some((ROW_INSET + 2, 0)),
                    accessibility_label: Some(title.into()),
                    ..Default::default()
                });
            rows.push((open, DISCLOSURE));
        }
        card(rows, s)
    }

    pub(super) fn main(&self, shortcut: Option<&str>, s: &Style) -> View<Action> {
        let parts = [
            section(
                "voice-microphone-title",
                "Microphone",
                self.microphone_card(s),
                s,
            ),
            section(
                "voice-dictation-title",
                "Dictation",
                self.dictation_card(shortcut, s),
                s,
            ),
            section(
                "voice-transcription-title",
                "Transcription",
                self.transcription_card(s),
                s,
            ),
        ];
        column([
            spacer().height(1),
            column(parts.into_iter().map(|(view, h)| view.height(h))).gap(SECTION_GAP),
        ])
        .gap(0)
    }

    fn header(&self, title: &str, s: &Style) -> View<Action> {
        row([
            appearance::controls()
                .small_button(
                    BACK,
                    "Back",
                    Some(appearance::icon(icons::CHEVRON_LEFT, "").bytes),
                    voice(Edit::Back),
                    ButtonStyle::Ghost,
                    appearance::theme().window,
                )
                .control_style(ControlStyle {
                    text: s.text,
                    svg: Some(appearance::icon(icons::CHEVRON_LEFT, "").bytes),
                    svg_size: Some(12),
                    svg_spacing: 6,
                    leading: true,
                    text_padding: Some((9, 0)),
                    accessibility_label: Some(format!("Back to {TITLE}")),
                    ..Default::default()
                }),
            spacer().width(8),
            vcenter(text("voice-section-title", title, s.title, 1), LINE, SMALL),
        ])
        .gap(0)
        .height(SMALL)
    }

    pub(super) fn picker_page(&self, picker: Picker, s: &Style) -> View<Action> {
        let (options, selected) = self.options(picker);
        let rows = Rows::new(
            (0u64..)
                .zip(options)
                .map(|(id, (name, _))| Item::new(id, name)),
        )
        .expect("distinct voice choices");
        let selected = u64::try_from(selected).unwrap_or(0);
        column([
            self.header(picker_name(picker), s),
            list_box(CHOICES, picker_name(picker), rows, |id| {
                voice(Edit::Choose(id))
            })
            .active_row(selected)
            .initial_selection(selected)
            .fill_height(),
        ])
        .gap(12)
    }

    fn switches(&self, items: Vec<Item>, name: &str) -> (View<Action>, u16) {
        let count = u16::try_from(items.len()).unwrap_or(1);
        let height = count * SWITCH_ROW;
        let rows = Rows::new(items).expect("distinct voice switches");
        (
            list_box(SWITCHES, name, rows, |id| voice(Edit::Toggle(id)))
                .on_check(|id, value| voice(Edit::Switch(id, value)))
                .without_default_selection()
                .height(height),
            height,
        )
    }

    fn options_page(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let settings = &self.settings;
        let mut items = Vec::new();
        if settings.destination == Destination::Local {
            items.push(
                Item::new(STREAMING, "Streaming transcription")
                    .detail(
                        "Preview text as you speak. The final transcript uses the full recording.",
                    )
                    .switch(settings.streaming),
            );
        }
        if settings.destination != Destination::Cloud(bruhs_models::cloud_speech::Provider::OpenAi)
        {
            items.push(
                Item::new(SILENCE, "Silence filtering")
                    .detail("Skip quiet recordings and trim silence.")
                    .switch(settings.silence_filtering),
            );
        }
        let busy = self.page.transcribing || self.page.test.busy();
        let test = small(
            "voice-test-model",
            if self.page.transcribing {
                "Testing…"
            } else {
                "Record sample"
            },
            Edit::TestTranscription,
            ButtonStyle::Outline,
            s,
        )
        .enabled(!busy)
        .accessibility("Test transcription");
        let mut cards = Vec::new();
        if !items.is_empty() {
            cards.push(card(vec![self.switches(items, "Transcription options")], s));
        }
        let mut rows = vec![setting(
            ("voice-row-test-model", "voice-row-test-model-detail"),
            "Test transcription",
            "Records two seconds without adding text to your chat.",
            test,
            (Controls::small_width("Record sample", false), SMALL),
            s,
        )];
        if let Some(result) = &self.page.transcript {
            let count = lines(result, 640).clamp(1, 6);
            rows.push((
                row([
                    spacer().width(ROW_INSET),
                    text("voice-test-result", result, s.text, count),
                    spacer().width(ROW_INSET),
                ])
                .gap(0)
                .padding_xy(0, ROW_PADDING),
                LINE * count + 2 * ROW_PADDING,
            ));
        }
        cards.push(card(rows, s));
        cards
    }

    fn dictionary_page(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let page = &self.page;
        let field = |key, name, value: &str, change: fn(String) -> Action, submit| {
            input(key, name, value, change)
                .on_submit(voice(submit))
                .control_style(ControlStyle {
                    fill: Some(s.field),
                    border: Some(s.field_ring),
                    radius: 8,
                    text: s.text,
                    text_padding: Some((10, 0)),
                    ..Default::default()
                })
                .height(CONTROL)
        };
        let add = row([
            field(
                "voice-words",
                "Names or terms, separated by commas",
                &page.words,
                |v| voice(Edit::Words(v)),
                Edit::AddWords,
            ),
            spacer().width(8),
            vcenter(
                small(
                    "voice-add-words",
                    "Add words",
                    Edit::AddWords,
                    ButtonStyle::Outline,
                    s,
                ),
                SMALL,
                CONTROL,
            )
            .width(Controls::small_width("Add words", false)),
        ])
        .gap(0)
        .height(CONTROL);
        let mut rows = vec![(
            column([
                text("voice-dictionary-title", "Your dictionary", s.title, 1),
                text(
                    "voice-dictionary-hint",
                    "Preferred spellings for names and terms. Aliases are replaced with them.",
                    s.muted,
                    2,
                ),
                spacer().height(4),
                add,
            ])
            .gap(0)
            .padding_xy(ROW_INSET, ROW_PADDING),
            LINE * 3 + 4 + CONTROL + 2 * ROW_PADDING,
        )];
        let entries = &self.settings.dictionary.0;
        if !entries.is_empty() {
            let items = (0u64..).zip(entries.iter()).map(|(id, (term, aliases))| {
                let item = Item::new(id, term.as_str());
                if aliases.is_empty() {
                    item
                } else {
                    item.detail(aliases.join(", "))
                }
            });
            let count = u16::try_from(entries.len()).unwrap_or(u16::MAX).min(6);
            let height = count * SWITCH_ROW;
            let mut list = list_box(
                TERMS,
                "Dictionary words",
                Rows::new(items).expect("distinct dictionary words"),
                |id| voice(Edit::Term(id)),
            )
            .without_default_selection()
            .height(height);
            if let Some(index) = page
                .term
                .as_ref()
                .and_then(|term| entries.keys().position(|k| k == term))
            {
                let id = u64::try_from(index).unwrap_or(0);
                list = list.active_row(id).initial_selection(id);
            }
            rows.push((list.padding_xy(ROW_INSET, 8), height + 16));
        }
        if let Some(term) = &page.term {
            let alias = row([
                field(
                    "voice-alias",
                    "Misspelling",
                    &page.alias,
                    |v| voice(Edit::Alias(v)),
                    Edit::AddAlias,
                ),
                spacer().width(8),
                vcenter(
                    small(
                        "voice-add-alias",
                        "Add alias",
                        Edit::AddAlias,
                        ButtonStyle::Outline,
                        s,
                    ),
                    SMALL,
                    CONTROL,
                )
                .width(Controls::small_width("Add alias", false)),
                spacer().width(4),
                vcenter(
                    small(
                        "voice-remove-term",
                        "Remove",
                        Edit::RemoveTerm,
                        ButtonStyle::Outline,
                        s,
                    ),
                    SMALL,
                    CONTROL,
                )
                .width(Controls::small_width("Remove", false)),
            ])
            .gap(0)
            .height(CONTROL);
            rows.push((
                column([
                    text("voice-term", &format!("Selected: {term}"), s.text, 1),
                    alias,
                ])
                .gap(4)
                .padding_xy(ROW_INSET, ROW_PADDING),
                LINE + 4 + CONTROL + 2 * ROW_PADDING,
            ));
        }
        if let Some(error) = &page.error {
            rows.push((
                text("voice-dictionary-error", error, s.text, 1).padding_xy(ROW_INSET, 8),
                LINE + 16,
            ));
        }
        vec![card(rows, s)]
    }

    fn cleanup_page(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let cleanup = &self.settings.cleanup;
        let items = vec![
            Item::new(FILLERS, "Remove filler words").switch(self.settings.remove_filler_words),
            Item::new(CLEANUP, "Clean up transcripts")
                .detail("Use a model to edit text before inserting it.")
                .switch(cleanup.enabled),
        ];
        let mut cards = vec![card(vec![self.switches(items, "Transcript cleanup")], s)];
        if !cleanup.enabled {
            return cards;
        }
        let surface = s.fill;
        let choice = appearance::controls().segmented_fit(
            "voice-cleanup-style",
            surface,
            [
                (
                    "voice-cleanup-default",
                    "Default",
                    voice(Edit::Custom(false)),
                    !cleanup.custom,
                ),
                (
                    "voice-cleanup-custom",
                    "Custom",
                    voice(Edit::Custom(true)),
                    cleanup.custom,
                ),
            ],
        );
        let mut rows = vec![setting(
            ("voice-row-cleanup-style", "voice-row-cleanup-style-detail"),
            "Instructions",
            "",
            row([spacer(), choice]).gap(0),
            (CONTROL_WIDTH, CONTROL),
            s,
        )];
        let field = |key, name, value: &str, change: fn(String) -> Action| {
            input(key, name, value, change).control_style(ControlStyle {
                fill: Some(s.field),
                border: Some(s.field_ring),
                radius: 8,
                text: s.text,
                text_padding: Some((10, 0)),
                ..Default::default()
            })
        };
        if cleanup.custom {
            rows.push(setting(
                (
                    "voice-row-cleanup-prompt",
                    "voice-row-cleanup-prompt-detail",
                ),
                "Custom instructions",
                "How should the model edit your transcript?",
                field(
                    "voice-cleanup-instructions",
                    "Custom cleanup instructions",
                    &cleanup.instructions,
                    |v| voice(Edit::Instructions(v)),
                ),
                (CONTROL_WIDTH, CONTROL),
                s,
            ));
        }
        rows.push(setting(
            (
                "voice-row-correction-cue",
                "voice-row-correction-cue-detail",
            ),
            "Correction cue",
            "Spoken word that triggers a correction. Leave blank to disable.",
            field(
                "voice-correction-cue",
                "Correction cue",
                &cleanup.correction_cue,
                |v| voice(Edit::Cue(v)),
            ),
            (CONTROL_WIDTH, CONTROL),
            s,
        ));
        cards.push(card(rows, s));
        cards
    }

    pub(super) fn section_page(&self, section: Section, s: &Style) -> View<Action> {
        let cards = match section {
            Section::Options => self.options_page(s),
            Section::Dictionary => self.dictionary_page(s),
            Section::Cleanup => self.cleanup_page(s),
        };
        let mut parts = vec![self.header(section_title(section), s)];
        if section == Section::Dictionary
            && matches!(self.settings.destination, Destination::Cloud(p) if p.accepts_vocabulary())
        {
            parts.push(text(
                "voice-shared-terms",
                "Preferred terms are shared with your transcription provider.",
                s.muted,
                1,
            ));
        }
        parts.extend(cards.into_iter().map(|(view, h)| view.height(h)));
        column(parts).gap(12)
    }
}
