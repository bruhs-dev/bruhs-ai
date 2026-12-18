use super::*;

#[test]
fn cloud_speech_hint_codes_are_selectable_and_unique() {
    let choices = crate::WHISPER_LANGUAGES
        .iter()
        .chain(CLOUD_ONLY_LANGUAGES)
        .map(|&(id, _)| id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        choices.len(),
        crate::WHISPER_LANGUAGES.len() + CLOUD_ONLY_LANGUAGES.len()
    );
    for codes in [
        GROK,
        COHERE,
        PARAKEET,
        NOVA,
        QWEN,
        VOXTRAL_3,
        MAI_15,
        MAI_2,
        MAI_25_ADDITIONS,
        NEMOTRON_TRANSCRIBE,
        NEMOTRON_STREAMING,
        UNIVERSAL_35,
    ] {
        assert!(codes.windows(2).all(|pair| pair[0] < pair[1]));
        for &code in codes {
            assert!(choices.contains(code), "{code}");
            if codes != GROK && code != "nb" {
                assert!(two_letter_hint(code), "{code}");
            }
        }
    }
    for &code in &choices {
        if Provider::Xai.formats_numbers(code) {
            assert!(Provider::Xai.accepts_language("", code));
        }
    }
}

#[test]
fn cloud_speech_hints_follow_the_selected_route() {
    use Provider::{OpenAi, OpenRouter, Xai};
    for (provider, model, accepted, omitted) in [
        (OpenAi, "", "yue", "fil"),
        (Xai, "", "bs", "cy"),
        (Xai, "", "nb", "no"),
        (Xai, "", "fil", "tl"),
        (OpenRouter, "cohere/transcribe-2", "ko", "ru"),
        (OpenRouter, "cohere/transcribe-2-nano", "vi", "hi"),
        (OpenRouter, "nvidia/parakeet-tdt-0.6b-v3", "mt", "ja"),
        (OpenRouter, "deepgram/nova-3", "cy", "la"),
        (OpenRouter, "qwen/qwen3-asr-1.7b", "fa", "yue"),
        (OpenRouter, "qwen/qwen3-asr-0.6b", "mk", "fil"),
        (OpenRouter, "openai/whisper-large-v3", "cy", "jw"),
        (OpenRouter, "openai/whisper-large-v3-turbo", "sw", "haw"),
        (OpenRouter, "moondream/parakeet-ultra", "mt", "ja"),
        (OpenRouter, "microsoft/mai-transcribe-1.5", "nb", "no"),
        (OpenRouter, "microsoft/mai-transcribe-2", "nb", "cy"),
        (OpenRouter, "microsoft/mai-transcribe-2.5", "cy", "jw"),
        (OpenRouter, "nvidia/nemotron-3.5-transcribe", "tl", "no"),
        (
            OpenRouter,
            "nvidia/nemotron-3.5-asr-streaming-multilingual-0.6b",
            "nb",
            "el",
        ),
        (
            OpenRouter,
            "mistralai/voxtral-mini-transcribe-3-0",
            "mt",
            "af",
        ),
        (
            OpenRouter,
            "mistralai/voxtral-mini-transcribe-3-0:batch",
            "tl",
            "af",
        ),
        (
            OpenRouter,
            "mistralai/voxtral-small-transcribe-3-0",
            "lb",
            "af",
        ),
        (
            OpenRouter,
            "mistralai/voxtral-small-transcribe-3-0:batch",
            "mt",
            "af",
        ),
        (
            OpenRouter,
            "mistralai/voxtral-small-transcribe-3-0:custom",
            "af",
            "fil",
        ),
        (OpenRouter, "assemblyai/universal-3-5-pro", "he", "ko"),
        (OpenRouter, "example/cohere/transcribe-2", "ru", "yue"),
    ] {
        assert!(
            provider.accepts_language(model, accepted),
            "{provider:?} {model} {accepted}"
        );
        for code in [omitted, "", "auto", "zz", "en-US", "Es", "fr ", "en\n"] {
            assert!(
                !provider.accepts_language(model, code),
                "{provider:?} {model} {code:?}"
            );
        }
    }
    assert!(!OpenRouter.accepts_language("   ", "es"));
}
