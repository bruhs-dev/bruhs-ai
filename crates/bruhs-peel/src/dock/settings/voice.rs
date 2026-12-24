use super::*;
mod view;
use crate::chat::{
    MicrophoneLevel, ShortcutMode, TestRecording, VoiceDestination as Destination, VoiceDevices,
    VoiceSettings,
};
use bruhs_models::num::ToIntSaturating;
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
pub(super) const TITLE_LINE: f64 = 19.5;
pub(super) const TITLE_GAP: u16 = 8;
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
const CONTENT: u16 = 672;
const GAP: u16 = 32;
const INLINE_WIDTH: f64 = 512.;
const STACK_GAP: u16 = 12;
const STACKED_CHAR_TENTHS: u16 = 81;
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

    pub(in crate::dock) fn scrolls(&self) -> bool {
        matches!(self.view_state(), Screen::Main)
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

pub(super) struct Style {
    pub(super) fill: Rgb,
    pub(super) ring: Rgb,
    pub(super) divider: Rgb,
    pub(super) field: Rgb,
    pub(super) field_ring: Rgb,
    pub(super) icon: Rgb,
    pub(super) title: TextStyle,
    pub(super) text: TextStyle,
    pub(super) muted: TextStyle,
    pub(super) stacked: Option<u16>,
    /// The width a row's text and control share when they sit side by side.
    pub(super) inline: u16,
}

pub(super) fn style() -> Style {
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
        stacked: None,
        inline: CONTENT,
    }
}

pub(super) fn style_at(page: f64) -> Style {
    let inline = if cfg!(target_os = "macos") {
        inner_width(page).clamp(INLINE_WIDTH, f64::from(CONTENT))
    } else {
        f64::from(CONTENT)
    };
    Style {
        stacked: stacked_width(page),
        inline: inline.to_u16_saturating(),
        ..style()
    }
}

fn inner_width(page: f64) -> f64 {
    page - 2. - 2. * f64::from(ROW_INSET)
}

pub(super) fn stacked_width(page: f64) -> Option<u16> {
    let content = inner_width(page);
    (cfg!(target_os = "macos") && content < INLINE_WIDTH).then(|| content.to_u16_saturating())
}

pub(super) fn heading(key: Key, value: &str, style: TextStyle) -> View<Action> {
    label(key, value)
        .control_style(ControlStyle {
            text: style,
            line_height: Some(TITLE_LINE),
            ..Default::default()
        })
        .exact_height(TITLE_LINE)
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

pub(super) fn stacked_lines(value: &str, content: u16) -> u16 {
    wrapped(value, content.saturating_sub(4) * 10 / STACKED_CHAR_TENTHS)
}

pub(super) fn title_lines(title: &str, s: &Style) -> u16 {
    s.stacked
        .map_or(1, |content| stacked_lines(title, content).max(1))
}

fn lines(value: &str, width: u16) -> u16 {
    wrapped(value, width / CHAR_WIDTH)
}

pub(super) fn wrapped(value: &str, per_line: u16) -> u16 {
    if value.is_empty() {
        return 0;
    }
    let per_line = usize::from(per_line.max(1));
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
        spacer().exact_height(f64::from(outer.saturating_sub(height)) / 2.),
        view.height(height),
    ])
    .gap(0)
    .height(outer)
}

pub(super) fn card(rows: Vec<(View<Action>, u16)>, s: &Style) -> (View<Action>, u16) {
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

pub(super) fn section(
    key: Key,
    title: &str,
    card: (View<Action>, u16),
    s: &Style,
) -> (View<Action>, f64) {
    let height = TITLE_LINE + f64::from(TITLE_GAP + card.1);
    (
        column([
            row([spacer().width(TITLE_INSET), heading(key, title, s.text)])
                .gap(0)
                .exact_height(TITLE_LINE),
            spacer().height(TITLE_GAP),
            card.0,
        ])
        .gap(0)
        .exact_height(height),
        height,
    )
}

pub(super) fn unnamed((card, height): (View<Action>, u16)) -> (View<Action>, f64) {
    (card, height.into())
}

fn setting(
    (key, detail): (Key, Key),
    title: &str,
    description: &str,
    control: View<Action>,
    (control_width, control_height): (u16, u16),
    s: &Style,
) -> (View<Action>, u16) {
    let text_width = s.inline + 2 - GAP - control_width;
    let described = stacked_lines(description, s.stacked.unwrap_or(text_width));
    let titled = title_lines(title, s);
    let text_height = LINE * titled
        + if described > 0 {
            TEXT_GAP + LINE * described
        } else {
            0
        };
    let inner = text_height.max(control_height);
    let mut left = vec![text(key, title, s.title, titled)];
    if described > 0 {
        left.push(spacer().height(TEXT_GAP));
        left.push(text(detail, description, s.muted, described));
    }
    if let Some(width) = s.stacked {
        let height = text_height + STACK_GAP + control_height + 2 * ROW_PADDING;
        return (
            column([
                row([
                    spacer().width(TEXT_INSET),
                    column(left).gap(0),
                    spacer().width(ROW_INSET + 2),
                ])
                .gap(0)
                .height(text_height),
                spacer().height(STACK_GAP),
                row([
                    spacer().width(ROW_INSET),
                    control.width(control_width.min(width)),
                    spacer(),
                ])
                .gap(0)
                .height(control_height),
            ])
            .gap(0)
            .padding_xy(0, ROW_PADDING)
            .height(height),
            height,
        );
    }
    let height = inner + 2 * ROW_PADDING;
    (
        row([
            spacer().width(TEXT_INSET),
            vcenter(column(left).gap(0), text_height, inner).width(text_width),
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

pub(super) fn tinted(path: &'static str, ink: Rgb) -> &'static [u8] {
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
    column([control.background(s.field).corner_radius(7)])
        .gap(0)
        .padding(1)
        .background(s.field_ring)
        .corner_radius(8)
        .height(CONTROL)
}

fn small(key: Key, title: &str, edit: Edit, variant: ButtonStyle, s: &Style) -> View<Action> {
    appearance::controls().small_button(key, title, None, voice(edit), variant, s.fill)
}

impl Sidebar {
    fn dictate_rule(&self) -> Option<(usize, &str)> {
        self.dock
            .shortcut_links
            .shown(&self.keybindings)
            .rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.command == "voice.dictate")
            .min_by_key(|(_, rule)| rule.key.is_empty())
            .map(|(index, rule)| (index, rule.key.as_str()))
    }

    pub(in crate::dock) fn voice_page(&self, width: f64) -> View<Action> {
        let voice = &self.dock.voice;
        let s = style_at(width);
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
