use super::*;
use crate::logic::portable::ImportSource;
use serde_json::json;

#[test]
fn keys_and_ids_are_safe() {
    assert_eq!(conversation_key("abc-123_x.y:z"), "abc-123_x.y:z");
    let hashed = conversation_key("../etc/passwd");
    assert!(hashed.starts_with("h-") && hashed.len() == 18);
    assert_eq!(conversation_key(&"a".repeat(129)).len(), 18);
    for dots in [".", ".."] {
        assert!(conversation_key(dots).starts_with("h-"), "{dots}");
    }
    assert_eq!(conversation_key("v1.2"), "v1.2");
    assert_eq!(import_key(ImportSource::ChatGpt, "abc"), "chatgpt:abc");
    assert!(valid_batch_id(&"a1".repeat(16)) && !valid_batch_id("../x"));
    assert_eq!(
        (plural(1, "chat", "chats"), plural(3, "chat", "chats")),
        ("1 chat".into(), "3 chats".into())
    );
}

#[test]
fn hidden_characters_are_controls_and_format_characters() {
    for c in [
        '\0',
        '\u{7}',
        '\n',
        '\u{ad}',
        '\u{61c}',
        '\u{180e}',
        '\u{200b}',
        '\u{200f}',
        '\u{2028}',
        '\u{2029}',
        '\u{202a}',
        '\u{202e}',
        '\u{2060}',
        '\u{2064}',
        '\u{2066}',
        '\u{2069}',
        '\u{206f}',
        '\u{feff}',
        '\u{fff9}',
        '\u{fffb}',
        '\u{e0001}',
        '\u{e0041}',
    ] {
        assert!(is_hidden_char(c), "{:04x}", u32::from(c));
    }
    for c in ['a', ' ', 'é', '\u{5d0}', '🦀', '\u{2030}', '\u{fffc}'] {
        assert!(!is_hidden_char(c), "{:04x}", u32::from(c));
    }
}

#[test]
fn copy_states_the_caps() {
    // The caps are binary; the copy says decimal units, rounded down, so
    // "over 33 MB" and "up to 4 GB" are true of every refused file.
    let decimal = |bytes: u64, unit: u64, name: &str| format!("{} {name}", bytes / unit);
    assert_eq!(crate::reactive::MAX_TEXT_CHARS, 16_000);
    assert!(PERSONA_CLIPPED.contains("16,000") && MOVE_IN_TOO_LONG.contains("16,000"));
    assert_eq!(MAX_UPLOAD_FILES, 16);
    assert!(TOO_MANY_FILES.contains("16 files"));
    assert!(EXPORT_TOO_LARGE.contains(&decimal(MAX_UPLOAD_BYTES, 1_000_000_000, "GB")));
    assert!(CONVERSATION_TOO_LARGE.contains(&decimal(MAX_RECORD_BYTES, 1_000_000, "MB")));
    assert!(SKIPPED_TOO_LARGE_TEMPLATE.contains(&decimal(MAX_PERSONA_FILE_BYTES, 1_000, "KB")));
    assert_eq!(MAX_CONVERSATIONS, 50_000);
    assert!(OVER_LIMIT_ONE.contains("50,000") && OVER_LIMIT_MANY.contains("50,000"));
}

#[test]
fn counted_lines_agree_with_their_number() {
    let pairs = [
        (SKIPPED_EMPTY_ONE, SKIPPED_EMPTY_MANY),
        (SKIPPED_UNKNOWN_ONE, SKIPPED_UNKNOWN_MANY),
        (DUPLICATES_ONE, DUPLICATES_MANY),
        (DROPPED_BRANCHES_ONE, DROPPED_BRANCHES_MANY),
        (OVER_LIMIT_ONE, OVER_LIMIT_MANY),
        (SKIPPED_FILES_ONE, SKIPPED_FILES_MANY),
        (CUT_CHATS_ONE, CUT_CHATS_MANY),
        (LOGS_LEFT_OUT_ONE, LOGS_LEFT_OUT_MANY),
    ];
    for (one, many) in pairs {
        assert!(one.starts_with("1 ") && !one.contains('{'), "{one}");
        assert!(one.contains(" was ") && !one.contains(" were "), "{one}");
        assert!(
            many.starts_with("{n} ") && many.matches('{').count() == 1,
            "{many}"
        );
        assert!(many.contains(" were ") && !many.contains(" was "), "{many}");
        for line in [one, many] {
            assert!(ALL_COPY.contains(&line), "{line}");
        }
    }
}

#[test]
fn wire_shapes_are_stable() {
    let job: ImportJob =
        serde_json::from_value(json!({"id":"a","state":{"state":"failed","message":"m"}})).unwrap();
    assert_eq!(
        job.state,
        ImportJobState::Failed {
            message: "m".into()
        }
    );
    let batch: ImportBatch = serde_json::from_value(json!({"id":"a","future":1})).unwrap();
    assert!(batch.candidates.is_empty() && !batch.best_effort);
    assert!(serde_json::from_str::<ImportPaths>(r#"{"paths":[],"x":1}"#).is_err());
    let file = PersonaFile {
        name: "x".into(),
        use_: FileUse::Skipped {
            reason: SkipReason::Link,
        },
    };
    assert_eq!(
        serde_json::to_value(&file).unwrap(),
        json!({"name":"x","use":{"kind":"skipped","reason":"link"}})
    );
}
