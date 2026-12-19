use super::Provider;

pub const CLOUD_ONLY_LANGUAGES: &[(&str, &str)] =
    &[("fil", "Filipino"), ("nb", "Norwegian Bokmål")];

const GROK: &[&str] = &[
    "ar", "bg", "bs", "ca", "cs", "da", "de", "el", "en", "es", "fa", "fi", "fil", "fr", "hi",
    "hr", "hu", "id", "it", "ja", "ko", "mk", "ms", "nb", "nl", "pl", "pt", "ro", "ru", "sk", "sv",
    "th", "tr", "uk", "ur", "vi", "yue", "zh",
];

const COHERE: &[&str] = &[
    "ar", "de", "el", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "vi", "zh",
];

const PARAKEET: &[&str] = &[
    "bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt",
    "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk",
];

const NOVA: &[&str] = &[
    "af", "am", "ar", "as", "az", "be", "bg", "bn", "bs", "ca", "cs", "cy", "da", "de", "el", "en",
    "es", "et", "eu", "fa", "fi", "fr", "gl", "gu", "ha", "he", "hi", "hr", "hu", "hy", "id", "is",
    "it", "ja", "ka", "kk", "kn", "ko", "lt", "lv", "mk", "ml", "mn", "mr", "ms", "ne", "nl", "no",
    "pa", "pl", "ps", "pt", "ro", "ru", "sd", "si", "sk", "sl", "sq", "sr", "sv", "sw", "ta", "te",
    "th", "tl", "tr", "uk", "ur", "uz", "vi", "yo", "zh",
];

const QWEN: &[&str] = &[
    "ar", "cs", "da", "de", "el", "en", "es", "fa", "fi", "fr", "hi", "hu", "id", "it", "ja", "ko",
    "mk", "ms", "nl", "pl", "pt", "ro", "ru", "sv", "th", "tr", "vi", "zh",
];

const VOXTRAL_3: &[&str] = &[
    "ar", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es", "et", "fa", "fi", "fr", "gu", "hi",
    "hu", "id", "is", "it", "ja", "km", "kn", "ko", "lb", "lt", "lv", "mk", "ml", "mr", "ms", "mt",
    "my", "nl", "no", "pa", "pl", "pt", "ro", "ru", "sk", "sl", "sr", "sv", "ta", "te", "th", "tl",
    "tr", "uk", "vi", "zh",
];

const MAI_15: &[&str] = &[
    "ar", "as", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "gu", "hi",
    "hu", "id", "it", "ja", "kn", "ko", "lt", "ml", "mr", "nb", "nl", "pa", "pl", "pt", "ro", "ru",
    "sk", "sl", "sv", "ta", "te", "th", "tr", "uk", "vi", "zh",
];

const MAI_2: &[&str] = &[
    "af", "ar", "as", "az", "bg", "bn", "bs", "ca", "cs", "da", "de", "el", "en", "es", "et", "fa",
    "fi", "fr", "gl", "gu", "he", "hi", "hu", "hy", "id", "is", "it", "ja", "kk", "kn", "ko", "lt",
    "lv", "mk", "ml", "mr", "ms", "nb", "ne", "nl", "pa", "pl", "pt", "ro", "ru", "sk", "sl", "sv",
    "sw", "ta", "te", "th", "tr", "uk", "ur", "vi", "zh",
];

const MAI_25_ADDITIONS: &[&str] = &["cy", "hr", "my", "sr"];

const NEMOTRON_TRANSCRIBE: &[&str] = &[
    "ar", "bg", "bn", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "he", "hi", "hr", "hu",
    "id", "it", "ja", "ko", "lt", "lv", "mr", "mt", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "ta",
    "te", "th", "tl", "tr", "uk", "vi", "zh",
];

const NEMOTRON_STREAMING: &[&str] = &[
    "ar", "bg", "cs", "da", "de", "en", "es", "et", "fi", "fr", "hi", "hr", "hu", "it", "ja", "ko",
    "nb", "nl", "pl", "pt", "ro", "ru", "sk", "sv", "tr", "uk", "vi", "zh",
];

const UNIVERSAL_35: &[&str] = &[
    "ar", "da", "de", "en", "es", "fi", "fr", "he", "hi", "it", "ja", "nl", "no", "pt", "sv", "tr",
    "vi", "zh",
];

fn two_letter_hint(code: &str) -> bool {
    code.len() == 2 && code != "jw" && crate::WHISPER_LANGUAGES.iter().any(|&(id, _)| id == code)
}

impl Provider {
    /// Whether Bruhs can send this picker value as a hint. The routed model
    /// matters only for OpenRouter. A server may still ignore or reject a hint.
    pub fn accepts_language(self, routed_model: &str, code: &str) -> bool {
        match self {
            Self::OpenAi => code == "yue" || two_letter_hint(code),
            Self::Xai => GROK.contains(&code),
            Self::OpenRouter => match routed_model.trim() {
                "" => false,
                "cohere/transcribe-2" | "cohere/transcribe-2-nano" => COHERE.contains(&code),
                "nvidia/parakeet-tdt-0.6b-v3" | "moondream/parakeet-ultra" => {
                    PARAKEET.contains(&code)
                }
                "deepgram/nova-3" => NOVA.contains(&code),
                "qwen/qwen3-asr-1.7b" | "qwen/qwen3-asr-0.6b" => QWEN.contains(&code),
                "microsoft/mai-transcribe-1.5" => MAI_15.contains(&code),
                "microsoft/mai-transcribe-2" => MAI_2.contains(&code),
                "microsoft/mai-transcribe-2.5" => {
                    MAI_2.contains(&code) || MAI_25_ADDITIONS.contains(&code)
                }
                "nvidia/nemotron-3.5-transcribe" => NEMOTRON_TRANSCRIBE.contains(&code),
                "nvidia/nemotron-3.5-asr-streaming-multilingual-0.6b" => {
                    NEMOTRON_STREAMING.contains(&code)
                }
                "mistralai/voxtral-small-transcribe-3-0"
                | "mistralai/voxtral-small-transcribe-3-0:batch"
                | "mistralai/voxtral-mini-transcribe-3-0"
                | "mistralai/voxtral-mini-transcribe-3-0:batch" => VOXTRAL_3.contains(&code),
                "assemblyai/universal-3-5-pro" => UNIVERSAL_35.contains(&code),
                _ => two_letter_hint(code),
            },
        }
    }

    pub fn formats_numbers(self, code: &str) -> bool {
        self == Self::Xai
            && matches!(
                code,
                "ar" | "zh" | "en" | "fr" | "de" | "ja" | "pt" | "ru" | "es" | "sv" | "vi"
            )
    }
}

#[cfg(test)]
mod tests;
