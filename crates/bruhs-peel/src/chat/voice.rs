use bruhs_models::{cloud_speech::Provider, voice_dictionary::VoiceDictionary, WhisperModel};
use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    sync::{atomic::AtomicU32, mpsc::Receiver, Arc},
    time::Duration,
};

/// Where dictation audio is transcribed. Serialized as the desktop does.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Off,
    #[default]
    Local,
    Compatible,
    Cloud(Provider),
}

impl Destination {
    /// The composer's dictation button title.
    pub fn action(self) -> &'static str {
        match self {
            Self::Off => "Dictation off",
            Self::Local => "Dictate locally",
            Self::Compatible => "Dictate with server",
            Self::Cloud(_) => "Dictate with cloud provider",
        }
    }

    /// The composer's dictation button title in narrow windows.
    pub fn compact(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Local => "Mic",
            Self::Compatible => "Server",
            Self::Cloud(_) => "Cloud",
        }
    }

    /// The name Settings shows for this destination.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Local => "Local Whisper",
            Self::Compatible => "Compatible server",
            Self::Cloud(Provider::OpenAi) => "OpenAI",
            Self::Cloud(Provider::Xai) => "xAI",
            Self::Cloud(Provider::OpenRouter) => "OpenRouter",
        }
    }
}

/// How the dictation shortcut's key release ends a recording.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutMode {
    #[default]
    Auto,
    Hold,
    Toggle,
}

impl ShortcutMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Hold, Self::Toggle];

    /// Whether releasing the shortcut after `held` stops the recording.
    pub fn stops_on_release(self, held: Duration) -> bool {
        self == Self::Hold || (self == Self::Auto && held >= Duration::from_millis(300))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Hold => "Hold to talk",
            Self::Toggle => "Press to toggle",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Auto => {
                "A short press starts or stops dictation; holding records until you let go."
            }
            Self::Hold | Self::Toggle => "",
        }
    }
}

/// Optional model editing of a transcript before it is inserted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cleanup {
    pub enabled: bool,
    pub custom: bool,
    pub instructions: String,
    pub correction_cue: String,
    pub model: Option<String>,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self {
            enabled: false,
            custom: false,
            instructions: String::new(),
            correction_cue: "sorry".into(),
            model: None,
        }
    }
}

/// Dictation preferences. Field names match the desktop profile's
/// `dictation_prefs`, so a saved desktop value imports unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub model: WhisperModel,
    pub language: Option<String>,
    pub microphone: Option<String>,
    pub microphone_order: Vec<Option<String>>,
    pub shortcut_mode: ShortcutMode,
    pub destination: Destination,
    pub cleanup: Cleanup,
    pub remote_model: String,
    pub openrouter_model: String,
    pub silence_filtering: bool,
    pub streaming: bool,
    pub remove_filler_words: bool,
    pub dictionary: VoiceDictionary,
}

impl VoiceSettings {
    /// Preferred inputs in order, always ending with the system default.
    pub fn ordered_microphones(&self) -> Vec<Option<String>> {
        let mut order = Vec::new();
        if self.microphone_order.is_empty() {
            if let Some(name) = &self.microphone {
                order.push(Some(name.clone()));
            }
        } else {
            for item in &self.microphone_order {
                if !order.contains(item) {
                    order.push(item.clone());
                }
            }
        }
        if !order.contains(&None) {
            order.push(None);
        }
        order
    }

    /// Prefer one input, falling back to the system default.
    pub fn prefer_microphone(&mut self, name: Option<String>) {
        self.microphone_order = match &name {
            Some(_) => vec![name.clone(), None],
            None => vec![None],
        };
        self.microphone = name;
    }

    /// Whether the current destination accepts this language hint.
    pub fn accepts_language(&self, code: &str) -> bool {
        match self.destination {
            Destination::Cloud(provider) => provider.accepts_language(&self.openrouter_model, code),
            Destination::Local if !self.model.descriptor().multilingual => code == "en",
            Destination::Compatible | Destination::Off => true,
            Destination::Local => !bruhs_models::cloud_speech::CLOUD_ONLY_LANGUAGES
                .iter()
                .any(|&(id, _)| id == code),
        }
    }

    /// The language hint sent with a recording, if any.
    pub fn effective_language(&self) -> Option<String> {
        if self.destination == Destination::Local && !self.model.descriptor().multilingual {
            return Some("en".into());
        }
        self.language
            .as_ref()
            .filter(|code| self.accepts_language(code))
            .cloned()
    }
}

/// Live input level of a microphone test.
#[derive(Default)]
pub struct MicrophoneLevel {
    pub elapsed_ms: AtomicU32,
    pub peak_percent: AtomicU32,
}

/// A finished microphone test, held in memory until it is discarded.
#[derive(Clone)]
pub struct TestRecording {
    pub duration_ms: u32,
    pub audio: Arc<dyn Any + Send + Sync>,
}

/// Microphone and transcription access behind Settings → Voice. Every
/// method blocks and runs on a worker thread.
pub trait VoiceDevices: Send + Sync {
    /// Names of the connected input devices.
    fn microphones(&self) -> Result<Vec<String>, String>;
    /// Record from the first available input in `order` for at most ten
    /// seconds, updating `level`. `true` keeps the recording; `false` or a
    /// dropped sender cancels it.
    fn record(
        &self,
        order: &[Option<String>],
        level: &MicrophoneLevel,
        stop: Receiver<bool>,
    ) -> Result<TestRecording, String>;
    /// Play a test recording until it ends or `stop` fires.
    fn play(&self, recording: &TestRecording, stop: Receiver<()>) -> Result<(), String>;
    /// Record two seconds and transcribe them with `settings`, without
    /// touching any draft. `model` is the active chat model for cleanup.
    fn transcribe_sample(&self, settings: &VoiceSettings, model: &str) -> Result<String, String>;
}
