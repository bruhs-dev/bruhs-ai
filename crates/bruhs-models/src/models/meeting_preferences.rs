use super::{AutoRecordSettings, DiarizeSettings, PersonalitySettings, WhisperModel};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MeetingPrefs {
    pub audio_mode: Option<crate::api::MeetingAudioMode>,
    pub transcription: crate::TranscriptionSettings,
    pub whisper_model: WhisperModel,
    pub live_whisper_model: WhisperModel,
    pub diarize: DiarizeSettings,
    pub auto_record: AutoRecordSettings,
    pub personality: PersonalitySettings,
    pub suppressed_events: Vec<String>,
}
