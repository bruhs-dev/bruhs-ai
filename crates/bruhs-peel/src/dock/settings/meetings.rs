use super::*;
use bruhs_models::{
    api::{MeetingAudioAccess as Access, MeetingAudioMode as Mode},
    MeetingPrefs, TranscriptionProvider as Provider, WhisperModel,
};
mod view;

const AUDIO: Key = "meetings-audio-access";
const MODELS: Key = "meetings-models";
const AUTO: Key = "meetings-auto-record";

pub(crate) type Audio = Arc<dyn Fn(Option<Mode>) -> Result<Access, String> + Send + Sync>;

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_meeting_audio(
        mut self,
        access: impl Fn(Option<Mode>) -> Result<Access, String> + Send + Sync + 'static,
    ) -> Self {
        self.meeting_audio = Some(Arc::new(access));
        self
    }
}

#[derive(Default)]
pub(crate) struct Capture {
    pub(crate) prefs: Option<Arc<MeetingPrefs>>,
    pub(crate) audio: Option<Audio>,
    pub(crate) loaded: bool,
    request: u64,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Menu {
    Provider,
    Final,
    Live,
    Audio,
    Manual,
}
impl Menu {
    fn focus(self) -> Key {
        match self {
            Self::Provider => "meetings-provider",
            Self::Final => "meetings-final-model",
            Self::Live => "meetings-live-model",
            Self::Audio => AUTO,
            Self::Manual => "meetings-setup-audio",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Number {
    Attendees,
    Delay,
    Speakers,
    Threshold,
}
impl Number {
    fn value(self, p: &MeetingPrefs) -> i64 {
        use bruhs_models::num::ToIntSaturating;
        match self {
            Self::Attendees => p.auto_record.min_attendees.into(),
            Self::Delay => p.auto_record.stop_delay_secs,
            Self::Speakers => p.diarize.max_speakers.into(),
            Self::Threshold => f64::from(p.diarize.cross_meeting_linking_threshold * 100.)
                .round()
                .to_i64_saturating(),
        }
    }
    fn limits(self) -> (i64, i64, i64) {
        match self {
            Self::Attendees => (0, 50, 1),
            Self::Delay => (0, 900, 5),
            Self::Speakers => (2, 20, 1),
            Self::Threshold => (50, 95, 5),
        }
    }
    fn commit(self, p: &mut MeetingPrefs, page: &mut Page) {
        use bruhs_models::num::ToIntSaturating;
        if page.typing.as_ref().is_none_or(|(kind, _)| *kind != self) {
            return;
        }
        if let Some((_, text)) = page.typing.take() {
            if let Ok(value) = text.trim().parse::<f64>() {
                if value.is_finite() {
                    self.set(p, value.round().to_i64_saturating());
                }
            }
        }
    }
    fn set(self, p: &mut MeetingPrefs, value: i64) {
        use bruhs_models::num::ToFloatLossy;
        let (lo, hi, step) = self.limits();
        let n = ((value.clamp(lo, hi) + step / 2) / step) * step;
        match self {
            Self::Attendees => p.auto_record.min_attendees = u32::try_from(n).expect("bounded"),
            Self::Delay => p.auto_record.stop_delay_secs = n,
            Self::Speakers => p.diarize.max_speakers = u32::try_from(n).expect("bounded"),
            Self::Threshold => p.diarize.cross_meeting_linking_threshold = n.to_f32_lossy() / 100.,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Menu(Menu),
    Select(u64),
    Model(String),
    Auto,
    Audio(Mode),
    Checked(u64, Mode, Result<Access, String>),
    Close,
    Prompt,
    Detection,
    Separate,
    Video,
    Link,
    Observe,
    Type(Number, String),
    Commit(Number),
    Adjust(Number, bool),
    Next,
    Remove(String),
}

fn act(c: Change) -> Action {
    edit(Edit::Meetings(c))
}

#[derive(Default)]
pub(super) struct Page {
    menu: Option<Menu>,
    checking: Option<u64>,
    notice: Option<String>,
    exclusion: usize,
    typing: Option<(Number, String)>,
}
impl Page {
    pub(super) fn back(&self) -> Option<Action> {
        self.menu.map(|_| act(Change::Close))
    }
}

impl Capture {
    fn check(&mut self, page: &mut Page, mode: Mode, ask: bool, cx: &mut Context<Action>) {
        let Some(host) = self.audio.clone() else {
            return;
        };
        self.request += 1;
        let id = self.request;
        page.menu.get_or_insert(Menu::Audio);
        page.checking = Some(id);
        cx.latest(AUDIO, move || {
            act(Change::Checked(id, mode, host(ask.then_some(mode))))
        });
        cx.focus("meetings-cancel-audio");
    }
}

impl Sidebar {
    fn can_edit_meetings(&self) -> bool {
        self.dock.meetings.loaded
            && self
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store())
    }

    pub(super) fn edit_meetings(&mut self, change: Change, cx: &mut Context<Action>) {
        if !self.can_edit_meetings() || !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return;
        }
        let Some(page) = &mut self.dock.settings.meetings else {
            return;
        };
        let store = &mut self.dock.meetings;
        let Some(current) = store.prefs.as_deref() else {
            return;
        };
        let mut p = current.clone();
        if let Change::Close = change {
            cx.cancel(AUDIO);
            if let Some(menu) = page.menu.take() {
                cx.focus(menu.focus());
            }
            page.checking = None;
            page.notice = None;
            return;
        }
        if page.checking.is_some() && !matches!(change, Change::Checked(..)) {
            return;
        }
        match change {
            Change::Menu(Menu::Manual) if store.audio.is_some() => {
                page.menu = Some(Menu::Manual);
                page.notice = None;
                cx.focus("meetings-cancel-audio");
            }
            Change::Menu(menu @ (Menu::Provider | Menu::Live | Menu::Final)) => {
                page.menu = Some(menu);
                page.notice = None;
                cx.focus(MODELS);
            }
            Change::Select(id) => {
                let Some(menu) = page.menu else { return };
                let Ok(at) = usize::try_from(id) else { return };
                match menu {
                    Menu::Provider => {
                        let Some(&choice) = Provider::ALL.get(at) else {
                            return;
                        };
                        p.transcription.provider = choice;
                    }
                    Menu::Live | Menu::Final => {
                        let Some(&choice) = WhisperModel::all().get(at) else {
                            return;
                        };
                        if menu == Menu::Live {
                            p.live_whisper_model = choice
                        } else {
                            p.whisper_model = choice
                        }
                    }
                    Menu::Audio | Menu::Manual => return,
                }
                page.menu = None;
                cx.focus(menu.focus());
            }
            Change::Model(model) if p.transcription.provider == Provider::OpenAiCompatible => {
                p.transcription.remote_model = model
            }
            Change::Auto if p.auto_record.enabled => {
                page.typing = None;
                p.auto_record.enabled = false;
                page.notice = None;
            }
            Change::Auto if store.audio.is_some() => {
                page.notice = None;
                if let Some(mode) = p.audio_mode {
                    return store.check(page, mode, false, cx);
                }
                page.menu = Some(Menu::Audio);
                cx.focus("meetings-cancel-audio");
            }
            Change::Audio(mode) if matches!(page.menu, Some(Menu::Audio | Menu::Manual)) => {
                page.notice = None;
                return store.check(page, mode, true, cx);
            }
            Change::Checked(id, mode, result) if page.checking == Some(id) => {
                page.checking = None;
                match result {
                    Ok(grants) if grants.allows(mode) => {
                        p.audio_mode = Some(mode);
                        if page.menu == Some(Menu::Audio) {
                            p.auto_record.enabled = true;
                        }
                        if let Some(menu) = page.menu.take() {
                            cx.focus(menu.focus());
                        }
                        page.notice = None;
                    }
                    Ok(grants) if !grants.microphone => {
                        page.notice = Some(
                            "Allow microphone access in System Settings, then try again.".into(),
                        )
                    }
                    Ok(_) => {
                        page.notice =
                            Some("Allow system audio access or choose microphone only.".into())
                    }
                    Err(e) => page.notice = Some(e),
                }
            }
            Change::Prompt if p.auto_record.enabled => p.auto_record.prompt_before_starting ^= true,
            Change::Detection if p.auto_record.enabled => {
                p.auto_record.audio_driven_enabled ^= true
            }
            Change::Separate => p.diarize.subspeaker_enabled ^= true,
            Change::Video => p.diarize.video_ocr_enabled ^= true,
            Change::Link => p.diarize.cross_meeting_linking_auto ^= true,
            Change::Observe => p.personality.extract_observations ^= true,
            Change::Type(kind, text) if p.auto_record.enabled => {
                page.typing = Some((kind, text));
            }
            Change::Commit(kind) if p.auto_record.enabled => kind.commit(&mut p, page),
            Change::Adjust(kind, plus) => {
                kind.commit(&mut p, page);
                let step = kind.limits().2;
                let next = kind
                    .value(&p)
                    .saturating_add(if plus { step } else { -step });
                kind.set(&mut p, next);
            }
            Change::Next if !p.suppressed_events.is_empty() => {
                page.exclusion = (page.exclusion + 1) % p.suppressed_events.len();
            }
            Change::Remove(key) => {
                p.suppressed_events.retain(|k| *k != key);
                page.exclusion = 0;
                cx.focus_first_available(vec!["meetings-remove-exclusion", AUTO]);
            }
            _ => return,
        }
        if &p != current {
            store.prefs = Some(Arc::new(p));
            self.schedule_checkpoint(cx, false);
        }
    }
}
