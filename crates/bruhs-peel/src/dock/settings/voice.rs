use super::*;
use crate::chat::{
    MicrophoneLevel, ShortcutMode, TestRecording, VoiceDestination as Destination, VoiceDevices,
    VoiceSettings,
};
use bruhs_models::{cloud_speech::CLOUD_ONLY_LANGUAGES, WhisperModel, WHISPER_LANGUAGES};
use bruhs_ui::controls::{overlay, ButtonStyle, Controls};
use std::sync::{atomic::Ordering, mpsc};

pub(in crate::dock) const LINK: Key = "settings-voice";
pub(in crate::dock) const TITLE: &str = "Voice";
const DEVICES: Key = "voice-devices";
const RECORD: Key = "voice-mic-record";
const PLAY: Key = "voice-mic-play";
const TICK: Key = "voice-mic-tick";
const SAMPLE: Key = "voice-sample";
const CHOICES: Key = "voice-choices";
const SWITCHES: Key = "voice-switches";
const TERMS: Key = "voice-terms";
const BACK: Key = "voice-back";
const SECTION_GAP: u16 = 24;
const TITLE_LINE: u16 = 20;
const TITLE_GAP: u16 = 7;
const TITLE_INSET: u16 = 14;
const ROW_INSET: u16 = 15;
const TEXT_INSET: u16 = 13;
const ROW_PADDING: u16 = 12;
const LINE: u16 = 20;
const TEXT_GAP: u16 = 4;
const CONTROL: u16 = 32;
const CONTROL_WIDTH: u16 = 320;
const SELECT_INSET: u16 = 10;
const SELECT_TEXT: u16 = 14;
const ICON: u16 = 16;
const ICON_GAP: u16 = 6;
const TEXT_WIDTH: u16 = 312;
const CHAR_WIDTH: u16 = 8;
const DISCLOSURE: u16 = 40;
const SMALL: u16 = 28;
const METER_SEGMENTS: u32 = 32;
const METER_HEIGHT: u16 = 8;
const SWITCH_ROW: u16 = 44;
const CUE_LIMIT: usize = 50;
const INSTRUCTIONS_LIMIT: usize = 4096;
const STREAMING: u64 = 1;
const SILENCE: u64 = 2;
const FILLERS: u64 = 3;
const CLEANUP: u64 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Picker {
    Microphone,
    Mode,
    Destination,
    Model,
    Language,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Section {
    Options,
    Dictionary,
    Cleanup,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Open(Picker),
    Choose(u64),
    Section(Section),
    Back,
    Microphones(Result<Vec<String>, String>),
    TestMicrophone,
    StopRecording,
    Discard,
    Recorded(Result<TestRecording, String>),
    Tick,
    Play,
    Played(Result<(), String>),
    Shortcut,
    Toggle(u64),
    Switch(u64, bool),
    TestTranscription,
    Transcribed(Result<String, String>),
    Words(String),
    AddWords,
    Term(u64),
    Alias(String),
    AddAlias,
    RemoveTerm,
    Cue(String),
    Instructions(String),
    Custom(bool),
}

fn voice(edit: Edit) -> Action {
    action(Event::Voice(edit))
}

enum Screen {
    Main,
    Pick(Picker),
    Section(Section),
}

#[derive(Default)]
struct MicrophoneTest {
    level: Arc<MicrophoneLevel>,
    capture: Option<mpsc::Sender<bool>>,
    playback: Option<mpsc::Sender<()>>,
    recording: Option<TestRecording>,
    error: Option<String>,
}

impl MicrophoneTest {
    fn busy(&self) -> bool {
        self.capture.is_some() || self.playback.is_some()
    }
}

#[derive(Default)]
struct Page {
    picker: Option<Picker>,
    section: Option<Section>,
    microphones: Option<Result<Vec<String>, String>>,
    test: MicrophoneTest,
    transcribing: bool,
    transcript: Option<String>,
    words: String,
    alias: String,
    term: Option<String>,
    error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Voice {
    pub(crate) settings: VoiceSettings,
    pub(crate) customized: bool,
    devices: Option<Arc<dyn VoiceDevices>>,
    page: Page,
}

#[derive(Clone)]
enum Value {
    Microphone(Option<String>),
    Mode(ShortcutMode),
    Destination(Destination),
    Model(WhisperModel),
    Language(Option<&'static str>),
}

fn language_name(code: &str) -> String {
    WHISPER_LANGUAGES
        .iter()
        .chain(CLOUD_ONLY_LANGUAGES)
        .find(|(value, _)| *value == code)
        .map_or_else(|| code.to_owned(), |(_, name)| (*name).to_owned())
}

fn model_name(model: WhisperModel) -> &'static str {
    let label = model.descriptor().label;
    label.split_once(',').map_or(label, |(name, _)| name)
}

impl Voice {
    pub(crate) fn attach(
        &mut self,
        imported: Option<VoiceSettings>,
        devices: Option<Arc<dyn VoiceDevices>>,
    ) {
        if let Some(settings) = imported.filter(|_| !self.customized) {
            self.settings = settings;
        }
        self.devices = devices;
    }

    pub(crate) fn saved(&self) -> Option<VoiceSettings> {
        self.customized.then(|| self.settings.clone())
    }

    pub(crate) fn restore(&mut self, saved: Option<VoiceSettings>) {
        if let Some(settings) = saved {
            self.settings = settings;
            self.customized = true;
        }
    }

    pub(in crate::dock) fn available(&self) -> bool {
        self.devices.is_some()
    }

    pub(in crate::dock) fn back(&self) -> Option<Action> {
        (self.page.picker.is_some() || self.page.section.is_some()).then(|| voice(Edit::Back))
    }

    fn view_state(&self) -> Screen {
        match (self.page.picker, self.page.section) {
            (Some(picker), _) => Screen::Pick(picker),
            (None, Some(section)) => Screen::Section(section),
            (None, None) => Screen::Main,
        }
    }

    pub(in crate::dock) fn open(&mut self, cx: &mut Context<Action>) {
        self.page.picker = None;
        self.page.section = None;
        if let Some(devices) = self.devices.clone() {
            cx.latest(DEVICES, move || {
                voice(Edit::Microphones(devices.microphones()))
            });
        }
    }

    pub(in crate::dock) fn leave(&mut self, cx: &mut Context<Action>) {
        for key in [DEVICES, RECORD, PLAY, TICK, SAMPLE] {
            cx.cancel(key);
        }
        self.page = Page::default();
    }

    fn options(&self, picker: Picker) -> (Vec<(String, Value)>, usize) {
        let s = &self.settings;
        let mut selected = 0;
        let options: Vec<(String, Value)> = match picker {
            Picker::Microphone => {
                let current = s.ordered_microphones().into_iter().next().flatten();
                let mut names = self
                    .page
                    .microphones
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .cloned()
                    .unwrap_or_default();
                if let Some(name) = &current {
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
                std::iter::once(("System default".to_owned(), Value::Microphone(None)))
                    .chain(names.into_iter().enumerate().map(|(i, name)| {
                        if Some(&name) == current.as_ref() {
                            selected = i + 1;
                        }
                        (name.clone(), Value::Microphone(Some(name)))
                    }))
                    .collect()
            }
            Picker::Mode => ShortcutMode::ALL
                .iter()
                .enumerate()
                .map(|(i, &mode)| {
                    if mode == s.shortcut_mode {
                        selected = i;
                    }
                    (mode.name().to_owned(), Value::Mode(mode))
                })
                .collect(),
            Picker::Destination => {
                let mut choices = vec![Destination::Off, Destination::Local];
                if !choices.contains(&s.destination) {
                    choices.push(s.destination);
                }
                choices
                    .into_iter()
                    .enumerate()
                    .map(|(i, d)| {
                        if d == s.destination {
                            selected = i;
                        }
                        (d.name().to_owned(), Value::Destination(d))
                    })
                    .collect()
            }
            Picker::Model => WhisperModel::all()
                .iter()
                .enumerate()
                .map(|(i, &m)| {
                    if m == s.model {
                        selected = i;
                    }
                    let d = m.descriptor();
                    (format!("{} ({} MB)", d.label, d.size_mb), Value::Model(m))
                })
                .collect(),
            Picker::Language => {
                let saved = s.language.as_deref();
                let mut choices: Vec<_> = WHISPER_LANGUAGES
                    .iter()
                    .chain(
                        CLOUD_ONLY_LANGUAGES
                            .iter()
                            .filter(|_| matches!(s.destination, Destination::Cloud(_))),
                    )
                    .filter(|(code, _)| s.accepts_language(code))
                    .collect();
                choices.sort_by_key(|(_, name)| *name);
                std::iter::once(("Auto-detect".to_owned(), Value::Language(None)))
                    .chain(choices.into_iter().enumerate().map(|(i, &(code, name))| {
                        if saved == Some(code) {
                            selected = i + 1;
                        }
                        (name.to_owned(), Value::Language(Some(code)))
                    }))
                    .collect()
            }
        };
        (options, selected)
    }

    fn choose(&mut self, picker: Picker, id: u64) -> bool {
        let (options, _) = self.options(picker);
        let Some((_, value)) = usize::try_from(id).ok().and_then(|i| options.get(i)) else {
            return false;
        };
        let s = &mut self.settings;
        match value.clone() {
            Value::Microphone(name) => {
                if s.ordered_microphones().first() == Some(&name) {
                    return false;
                }
                s.prefer_microphone(name);
            }
            Value::Mode(mode) => s.shortcut_mode = mode,
            Value::Destination(d) => s.destination = d,
            Value::Model(m) => s.model = m,
            Value::Language(code) => s.language = code.map(str::to_owned),
        }
        true
    }

    fn caption(&self, picker: Picker) -> String {
        let s = &self.settings;
        match picker {
            Picker::Microphone => s
                .ordered_microphones()
                .into_iter()
                .next()
                .flatten()
                .unwrap_or_else(|| "System default".into()),
            Picker::Mode => s.shortcut_mode.name().into(),
            Picker::Destination => s.destination.name().into(),
            Picker::Model => model_name(s.model).into(),
            Picker::Language => {
                let saved = s.language.as_deref().unwrap_or("auto");
                let effective = s.effective_language();
                let label = effective
                    .as_deref()
                    .map_or_else(|| "Auto-detect".into(), language_name);
                if saved != "auto" && Some(saved) != effective.as_deref() {
                    format!("{label} ({} unavailable)", language_name(saved))
                } else if saved == "auto" && effective.is_some() {
                    format!("Auto ({label})")
                } else {
                    label
                }
            }
        }
    }
}

fn picker_key(picker: Picker) -> Key {
    match picker {
        Picker::Microphone => "settings-voice-microphone",
        Picker::Mode => "settings-voice-shortcut-mode",
        Picker::Destination => "settings-voice-destination",
        Picker::Model => "settings-voice-model",
        Picker::Language => "settings-voice-language",
    }
}

fn picker_name(picker: Picker) -> &'static str {
    match picker {
        Picker::Microphone => "Microphone",
        Picker::Mode => "Shortcut behavior",
        Picker::Destination => "Transcribe with",
        Picker::Model => "Model",
        Picker::Language => "Language",
    }
}

fn section_key(section: Section) -> Key {
    match section {
        Section::Options => "voice-transcription-options",
        Section::Dictionary => "voice-dictionaries",
        Section::Cleanup => "voice-cleanup",
    }
}

fn section_title(section: Section) -> &'static str {
    match section {
        Section::Options => "Transcription options",
        Section::Dictionary => "Custom dictionary",
        Section::Cleanup => "Transcript cleanup",
    }
}

fn truncated(mut value: String, limit: usize) -> String {
    if let Some((end, _)) = value.char_indices().nth(limit) {
        value.truncate(end);
    }
    value
}

struct Style {
    fill: Rgb,
    ring: Rgb,
    divider: Rgb,
    field: Rgb,
    field_ring: Rgb,
    icon: Rgb,
    title: TextStyle,
    text: TextStyle,
    muted: TextStyle,
}

fn style() -> Style {
    let cards = keyboard::section_cards();
    let palette = appearance::prose().palette;
    let theme = appearance::theme();
    let ink = if theme.dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    let field = overlay(cards.fill, ink, 5);
    Style {
        fill: cards.fill,
        ring: cards.ring,
        divider: cards.divider,
        field,
        field_ring: overlay(field, ink, 10),
        icon: Rgb::from_hex(palette.text[3]),
        title: TextStyle {
            font: appearance::neon_medium(),
            foreground: Some(Rgb::from_hex(palette.text[0])),
            ..theme.body
        },
        text: TextStyle {
            foreground: Some(Rgb::from_hex(palette.text[0])),
            ..theme.body
        },
        muted: TextStyle {
            foreground: Some(Rgb::from_hex(palette.text[3])),
            ..theme.body
        },
    }
}

fn text(key: Key, value: &str, style: TextStyle, lines: u16) -> View<Action> {
    label(key, value)
        .control_style(ControlStyle {
            text: style,
            wrap_label: lines > 1,
            line_height: Some(f64::from(LINE)),
            ..Default::default()
        })
        .height(LINE * lines.max(1))
}

fn lines(value: &str, width: u16) -> u16 {
    if value.is_empty() {
        return 0;
    }
    let per_line = usize::from((width / CHAR_WIDTH).max(1));
    let mut count = 0u16;
    let mut used = 0usize;
    for word in value.split(' ') {
        let len = word.chars().count();
        if used == 0 {
            count += 1;
            used = len;
        } else if used + 1 + len <= per_line {
            used += 1 + len;
        } else {
            count += 1;
            used = len;
        }
    }
    count
}

fn vcenter(view: View<Action>, height: u16, outer: u16) -> View<Action> {
    column([
        spacer().height(outer.saturating_sub(height) / 2),
        view.height(height),
    ])
    .gap(0)
    .height(outer)
}

fn card(rows: Vec<(View<Action>, u16)>, s: &Style) -> (View<Action>, u16) {
    let mut parts = Vec::new();
    let mut height = 2;
    for (i, (view, h)) in rows.into_iter().enumerate() {
        if i > 0 {
            parts.push(spacer().height(1).background(s.divider));
            height += 1;
        }
        parts.push(view.height(h));
        height += h;
    }
    let radius = keyboard::section_cards().radius;
    (
        column([column(parts)
            .gap(0)
            .background(s.fill)
            .corner_radius(radius - 1)])
        .gap(0)
        .padding(1)
        .background(s.ring)
        .corner_radius(radius)
        .height(height),
        height,
    )
}

fn section(key: Key, title: &str, card: (View<Action>, u16), s: &Style) -> (View<Action>, u16) {
    let height = TITLE_LINE + TITLE_GAP + card.1;
    (
        column([
            row([spacer().width(TITLE_INSET), text(key, title, s.title, 1)])
                .gap(0)
                .height(TITLE_LINE),
            spacer().height(TITLE_GAP),
            card.0,
        ])
        .gap(0)
        .height(height),
        height,
    )
}

fn setting(
    (key, detail): (Key, Key),
    title: &str,
    description: &str,
    control: View<Action>,
    (control_width, control_height): (u16, u16),
    s: &Style,
) -> (View<Action>, u16) {
    let described = lines(description, TEXT_WIDTH);
    let text_height = LINE
        + if described > 0 {
            TEXT_GAP + LINE * described
        } else {
            0
        };
    let inner = text_height.max(control_height);
    let mut left = vec![text(key, title, s.title, 1)];
    if described > 0 {
        left.push(spacer().height(TEXT_GAP));
        left.push(text(detail, description, s.muted, described));
    }
    let height = inner + 2 * ROW_PADDING;
    (
        row([
            spacer().width(TEXT_INSET),
            vcenter(column(left).gap(0), text_height, inner).width(TEXT_WIDTH),
            spacer(),
            vcenter(control, control_height, inner).width(control_width),
            spacer().width(ROW_INSET),
        ])
        .gap(0)
        .padding_xy(0, ROW_PADDING)
        .height(height),
        height,
    )
}

fn tinted(path: &'static str, ink: Rgb) -> &'static [u8] {
    use std::cell::RefCell;
    thread_local! {
        static ICONS: RefCell<Vec<(&'static str, Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    ICONS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache.iter().find(|(p, c, _)| *p == path && *c == ink) {
            return bytes;
        }
        let Rgb(r, g, b) = ink;
        let svg = String::from_utf8_lossy(appearance::icon(path, "").bytes)
            .replace("currentColor", &format!("#{r:02X}{g:02X}{b:02X}"));
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((path, ink, bytes));
        bytes
    })
}

fn select(picker: Picker, caption: &str, icon: Option<&'static str>, s: &Style) -> View<Action> {
    let prose = appearance::prose();
    let name = picker_name(picker);
    let control = button(picker_key(picker), caption, voice(Edit::Open(picker))).control_style(
        ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: SELECT_TEXT,
                foreground: s.text.foreground,
                ..prose.body
            },
            leading: true,
            svg: icon.map(|path| tinted(path, s.icon)),
            preserve_svg_color: true,
            svg_size: icon.map(|_| ICON),
            svg_spacing: ICON_GAP,
            text_padding: Some((SELECT_INSET, 0)),
            accessory: Some((tinted(icons::CHEVRON_DOWN, s.icon), ICON)),
            accessibility_label: Some(format!("{name}, {caption}")),
            ..Default::default()
        },
    );
    let inner = if icon.is_some() {
        control
    } else {
        row([spacer().width(SELECT_INSET), control]).gap(0)
    };
    column([inner.background(s.field).corner_radius(7)])
        .gap(0)
        .padding(1)
        .background(s.field_ring)
        .corner_radius(8)
        .height(CONTROL)
}

fn small(key: Key, title: &str, edit: Edit, variant: ButtonStyle, s: &Style) -> View<Action> {
    appearance::controls().small_button(key, title, None, voice(edit), variant, s.fill)
}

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

    fn main(&self, shortcut: Option<&str>, s: &Style) -> View<Action> {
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

    fn picker_page(&self, picker: Picker, s: &Style) -> View<Action> {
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
        .control_style(ControlStyle {
            accessibility_label: Some("Test transcription".into()),
            ..Default::default()
        });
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
        let mut items = vec![
            Item::new(FILLERS, "Remove filler words").switch(self.settings.remove_filler_words),
            Item::new(CLEANUP, "Clean up transcripts")
                .detail("Use a model to edit text before inserting it.")
                .switch(cleanup.enabled),
        ];
        if !cleanup.enabled {
            items.truncate(2);
        }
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

    fn section_page(&self, section: Section, s: &Style) -> View<Action> {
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

impl Sidebar {
    fn dictate_rule(&self) -> Option<(usize, &str)> {
        self.keybindings
            .rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.command == "voice.dictate")
            .min_by_key(|(_, rule)| rule.key.is_empty())
            .map(|(index, rule)| (index, rule.key.as_str()))
    }

    pub(in crate::dock) fn voice_page(&self) -> View<Action> {
        let voice = &self.dock.voice;
        let s = style();
        match voice.view_state() {
            Screen::Main => voice.main(self.dictate_rule().map(|(_, key)| key), &s),
            Screen::Pick(picker) => voice.picker_page(picker, &s),
            Screen::Section(section) => voice.section_page(section, &s),
        }
    }

    fn voice_changed(&mut self, cx: &mut Context<Action>) {
        self.dock.voice.customized = true;
        self.schedule_checkpoint(cx, false);
    }

    fn tick_microphone(&self, cx: &mut Context<Action>) {
        if self.dock.voice.page.test.busy() {
            cx.after(
                TICK,
                std::time::Duration::from_millis(90),
                voice(Edit::Tick),
            );
        }
    }

    pub(in crate::dock) fn voice_event(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let Overlay::Settings(origin) = self.dock.overlay else {
            return;
        };
        if !self.dock.settings.voice {
            return;
        }
        let state = &mut self.dock.voice;
        let Some(devices) = state.devices.clone() else {
            return;
        };
        let page = &mut state.page;
        match edit {
            Edit::Open(picker) => {
                page.picker = Some(picker);
                cx.focus(CHOICES);
            }
            Edit::Choose(id) => {
                let Some(picker) = page.picker.take() else {
                    return;
                };
                if state.choose(picker, id) {
                    self.voice_changed(cx);
                }
                cx.focus(picker_key(picker));
            }
            Edit::Section(section) => {
                page.section = Some(section);
                page.error = None;
                cx.focus(BACK);
            }
            Edit::Back => {
                if let Some(picker) = page.picker.take() {
                    cx.focus(picker_key(picker));
                } else if let Some(section) = page.section.take() {
                    page.term = None;
                    page.error = None;
                    cx.focus(section_key(section));
                }
            }
            Edit::Microphones(result) => page.microphones = Some(result),
            Edit::TestMicrophone => {
                if page.transcribing || page.test.busy() {
                    return;
                }
                cx.cancel(PLAY);
                page.test = MicrophoneTest::default();
                let (stop, receive) = mpsc::channel();
                page.test.capture = Some(stop);
                let level = page.test.level.clone();
                let order = state.settings.ordered_microphones();
                cx.latest(RECORD, move || {
                    voice(Edit::Recorded(devices.record(&order, &level, receive)))
                });
                self.tick_microphone(cx);
                cx.focus("voice-mic-stop");
            }
            Edit::StopRecording => {
                if let Some(stop) = &page.test.capture {
                    let _ = stop.send(true);
                }
            }
            Edit::Discard => {
                if let Some(stop) = page.test.capture.take() {
                    let _ = stop.send(false);
                }
                if let Some(stop) = page.test.playback.take() {
                    let _ = stop.send(());
                }
                cx.cancel(RECORD);
                cx.cancel(PLAY);
                cx.cancel(TICK);
                page.test = MicrophoneTest::default();
                cx.focus("voice-test-mic");
            }
            Edit::Recorded(result) => {
                if page.test.capture.take().is_none() {
                    return;
                }
                match result {
                    Ok(recording) => {
                        page.test.recording = Some(recording);
                        cx.focus("voice-mic-play");
                    }
                    Err(error) => {
                        page.test.error = Some(error);
                        cx.focus("voice-test-mic");
                    }
                }
            }
            Edit::Tick => self.tick_microphone(cx),
            Edit::Play => {
                if let Some(stop) = page.test.playback.take() {
                    let _ = stop.send(());
                    cx.cancel(PLAY);
                    return;
                }
                let Some(recording) = page.test.recording.clone() else {
                    return;
                };
                let (stop, receive) = mpsc::channel();
                page.test.playback = Some(stop);
                page.test.error = None;
                cx.latest(PLAY, move || {
                    voice(Edit::Played(devices.play(&recording, receive)))
                });
            }
            Edit::Played(result) => {
                if page.test.playback.take().is_some() {
                    page.test.error = result.err();
                }
            }
            Edit::Shortcut => {
                let id = self.dictate_rule().map_or(keyboard_id(), |(index, _)| {
                    keyboard::COMMAND_BASE + u64::try_from(index).unwrap_or(0)
                });
                self.dock.voice.leave(cx);
                self.dock.settings = Settings::default();
                self.open_keyboard(origin, id, cx);
            }
            Edit::Toggle(id) => {
                let value = match id {
                    STREAMING => !state.settings.streaming,
                    SILENCE => !state.settings.silence_filtering,
                    FILLERS => !state.settings.remove_filler_words,
                    CLEANUP => !state.settings.cleanup.enabled,
                    _ => return,
                };
                self.voice_event(Edit::Switch(id, value), cx);
            }
            Edit::Switch(id, value) => {
                let s = &mut state.settings;
                let target = match id {
                    STREAMING => &mut s.streaming,
                    SILENCE => &mut s.silence_filtering,
                    FILLERS => &mut s.remove_filler_words,
                    CLEANUP => &mut s.cleanup.enabled,
                    _ => return,
                };
                if *target != value {
                    *target = value;
                    cx.select(SWITCHES, id);
                    self.voice_changed(cx);
                }
            }
            Edit::TestTranscription => {
                if page.transcribing || page.test.busy() {
                    return;
                }
                page.transcribing = true;
                page.transcript = Some("Recording for two seconds…".into());
                let settings = state.settings.clone();
                let model = self.threads[&self.current].model.id.clone();
                cx.latest(SAMPLE, move || {
                    voice(Edit::Transcribed(
                        devices.transcribe_sample(&settings, &model),
                    ))
                });
            }
            Edit::Transcribed(result) => {
                if !std::mem::take(&mut page.transcribing) {
                    return;
                }
                page.transcript = Some(match result {
                    Ok(text) if text.trim().is_empty() => "No speech detected.".into(),
                    Ok(text) => text,
                    Err(error) => format!("Voice test failed. {error}"),
                });
            }
            Edit::Words(value) => page.words = value,
            Edit::Alias(value) => page.alias = value,
            Edit::AddWords | Edit::AddAlias => {
                let alias = matches!(edit, Edit::AddAlias);
                let (value, term) = if alias {
                    let Some(term) = page.term.clone() else {
                        return;
                    };
                    (page.alias.clone(), Some(term))
                } else {
                    (page.words.clone(), None)
                };
                match state.settings.dictionary.add(&value, term.as_deref()) {
                    Ok(()) => {
                        page.error = None;
                        if alias {
                            page.alias.clear();
                        } else {
                            page.words.clear();
                        }
                        self.voice_changed(cx);
                    }
                    Err(message) => page.error = Some(message),
                }
            }
            Edit::Term(id) => {
                page.term = usize::try_from(id)
                    .ok()
                    .and_then(|i| state.settings.dictionary.0.keys().nth(i))
                    .cloned();
                page.alias.clear();
                page.error = None;
                if page.term.is_some() {
                    cx.focus("voice-alias");
                }
            }
            Edit::RemoveTerm => {
                let Some(term) = page.term.take() else {
                    return;
                };
                if state.settings.dictionary.0.remove(&term).is_some() {
                    self.voice_changed(cx);
                }
                cx.focus("voice-words");
            }
            Edit::Cue(value) => {
                let value = truncated(value, CUE_LIMIT);
                if state.settings.cleanup.correction_cue != value {
                    state.settings.cleanup.correction_cue = value;
                    self.voice_changed(cx);
                }
            }
            Edit::Instructions(value) => {
                let value = truncated(value, INSTRUCTIONS_LIMIT);
                if state.settings.cleanup.instructions != value {
                    state.settings.cleanup.instructions = value;
                    self.voice_changed(cx);
                }
            }
            Edit::Custom(custom) => {
                if state.settings.cleanup.custom != custom {
                    state.settings.cleanup.custom = custom;
                    self.voice_changed(cx);
                }
            }
        }
    }
}

fn keyboard_id() -> u64 {
    KEYBOARD
}

#[cfg(test)]
#[path = "voice/tests.rs"]
pub(crate) mod tests;
