use super::*;
use crate::imports::{PersonaFile, CLAUDE_MANIFEST};

fn candidate(source: ImportSource, id: &str, updated_at: i64) -> ImportCandidate {
    ImportCandidate {
        source,
        id: id.into(),
        title: id.into(),
        cwd: None,
        updated_at: EpochMs::saturating_from_i64(updated_at),
        provider: None,
        session_id: None,
        model: None,
    }
}

fn file(name: &str, use_: FileUse) -> PersonaFile {
    PersonaFile {
        name: name.into(),
        use_,
    }
}

fn skipped(name: &str, reason: SkipReason) -> PersonaFile {
    file(name, FileUse::Skipped { reason })
}

#[test]
fn lines_read_plainly() {
    assert_eq!(
        reading_line(1, 2, 40),
        "Reading the export: 1 of 2 files, 40 chats so far"
    );
    assert_eq!(
        reading_line(0, 1, 1),
        "Reading the export: 0 of 1 file, 1 chat so far"
    );
    assert_eq!(importing_line(3, 100), "Importing 3 of 100");
    assert_eq!(
        imported_line(1, ImportSource::ChatGpt),
        "Imported 1 chat from ChatGPT."
    );
    assert_eq!(
        imported_line(4, ImportSource::ClaudeAi),
        "Imported 4 chats from Claude.ai."
    );
    assert_eq!(
        memory_found_line(ImportSource::ClaudeAi),
        "This export holds Claude.ai's memory of you."
    );
    assert_eq!(
        looked_in_line(&["~/clawd".into(), "~/openclaw".into()]),
        "Looked in: ~/clawd and ~/openclaw."
    );
    assert_eq!(
        memory_proposed_line("Scout"),
        "Proposed. Approve it on Scout's Memory tab."
    );
    assert_eq!(
        attachment_line("plan.pdf"),
        "Attachment not imported: plan.pdf"
    );
    assert_eq!(attached_line("notes.txt"), "Attached notes.txt:");
    assert_eq!(cut_short_line(12), "[Cut short: 12 more characters]");
    assert_eq!(cut_short_line(1), "[Cut short: 1 more character]");
    assert_eq!(
        rows_shown_line(500, 12_000),
        "Showing 500 of 12000. Search to find the rest."
    );
    // A user's text is placed once and never read as a slot.
    assert_eq!(attached_line("{name}"), "Attached {name}:");
}

#[test]
fn batch_lines_summarise_then_count_then_warn() {
    let batch = ImportBatch {
        candidates: vec![
            candidate(ImportSource::Grok, "g", 1),
            candidate(ImportSource::ChatGpt, "a", 1),
            candidate(ImportSource::ChatGpt, "b", 1),
        ],
        counts: BatchCounts {
            conversations: 3,
            skipped_empty: 1,
            dropped_branches: 2,
            ..Default::default()
        },
        warnings: vec![CLAUDE_MANIFEST.into()],
        best_effort: true,
        ..Default::default()
    };
    assert_eq!(
        batch_lines(&batch),
        vec![
            "3 chats from ChatGPT and Grok.".to_string(),
            "1 empty chat was left out.".to_string(),
            "2 other branches were left out. Each chat comes in as the branch you saw last."
                .to_string(),
            CLAUDE_MANIFEST.to_string(),
        ]
    );
    let every = ImportBatch {
        candidates: vec![
            candidate(ImportSource::ClaudeAi, "c", 1),
            candidate(ImportSource::Grok, "g", 1),
            candidate(ImportSource::ChatGpt, "a", 1),
        ],
        counts: BatchCounts {
            conversations: 1,
            skipped_empty: 2,
            skipped_unknown: 1,
            duplicates: 2,
            dropped_branches: 1,
            over_limit: 7,
            files_read: 3,
            skipped_files: 2,
            cut_short: 1,
        },
        ..Default::default()
    };
    assert_eq!(
        batch_lines(&every),
        vec![
            "1 chat from ChatGPT, Claude.ai and Grok.".to_string(),
            "2 empty chats were left out.".to_string(),
            SKIPPED_UNKNOWN_ONE.to_string(),
            "2 chats came twice and were imported once.".to_string(),
            DROPPED_BRANCHES_ONE.to_string(),
            "7 chats over the 50,000 limit were left out.".to_string(),
            CUT_CHATS_ONE.to_string(),
            "2 files Bruhs couldn't read were left out.".to_string(),
        ]
    );
    assert!(batch_lines(&ImportBatch::default()).is_empty());
}

#[test]
fn export_rows_say_where_and_when() {
    let now = EpochMs::saturating_from_i64(3 * 86_400_000);
    assert_eq!(
        export_row_detail(&candidate(ImportSource::ChatGpt, "a", 86_400_000), now),
        "ChatGPT, 2d, transcript"
    );
    assert_eq!(
        export_row_detail(&candidate(ImportSource::Grok, "g", 3 * 86_400_000), now),
        "Grok, now, transcript, best effort"
    );
}

#[test]
fn persona_lines_follow_the_preview_order() {
    let persona = PersonaCandidate {
        id: "p1".into(),
        source: ImportSource::OpenClaw,
        folder: "/home/example/clawd".into(),
        name: "Pinch".into(),
        instructions: "Be kind.".into(),
        memory: "## OpenClaw: USER.md\n\nTea".into(),
        files: vec![
            file("IDENTITY.md", FileUse::Identity),
            file("SOUL.md", FileUse::Instructions),
            file("AGENTS.md", FileUse::Instructions),
            file("USER.md", FileUse::Memory),
            file("memory/2026-01-26.md", FileUse::Memory),
            skipped("HEARTBEAT.md", SkipReason::NotImported),
            skipped("skills/", SkipReason::NotImported),
            skipped("TOOLS.md", SkipReason::Link),
            skipped("MEMORY.md", SkipReason::TooLarge),
            skipped("memory/2026-01-27.md", SkipReason::NotAFile),
            skipped("memory/2026-01-28.md", SkipReason::Unreadable),
        ],
        clipped: true,
        dropped_identity: vec!["Emoji".into(), "Avatar".into()],
        left_out_logs: 3,
    };
    assert_eq!(
        persona_lines(&persona),
        vec![
            "Instructions from IDENTITY.md, SOUL.md and AGENTS.md.".to_string(),
            "Memory from USER.md and memory/2026-01-26.md.".to_string(),
            MEMORY_WAITS.to_string(),
            "Not imported: HEARTBEAT.md and skills/.".to_string(),
            "Skipped TOOLS.md: it's a link.".to_string(),
            "Skipped MEMORY.md: it's over 262 KB.".to_string(),
            "Skipped memory/2026-01-27.md: it isn't a file.".to_string(),
            "Skipped memory/2026-01-28.md: Bruhs couldn't read it.".to_string(),
            "Emoji and Avatar aren't carried over: bruhs use faces.".to_string(),
            "3 older daily logs were left out.".to_string(),
            PERSONA_CLIPPED.to_string(),
            STARTS_READ_ONLY.to_string(),
        ]
    );
    let bare = PersonaCandidate {
        memory: String::new(),
        files: vec![file("SOUL.md", FileUse::Instructions)],
        clipped: false,
        dropped_identity: vec!["Emoji".into()],
        left_out_logs: 1,
        ..persona
    };
    assert_eq!(
        persona_lines(&bare),
        vec![
            "Instructions from SOUL.md.".to_string(),
            "Emoji isn't carried over: bruhs use faces.".to_string(),
            LOGS_LEFT_OUT_ONE.to_string(),
            STARTS_READ_ONLY.to_string(),
        ]
    );

    // Thousands of listed names stay one short line (final review).
    let names: Vec<String> = (0..20_000).map(|n| format!("memory/n{n}.dev.md")).collect();
    let crowded = PersonaCandidate {
        files: names
            .iter()
            .map(|name| skipped(name, SkipReason::NotImported))
            .collect(),
        ..bare
    };
    let lines = persona_lines(&crowded);
    let first: Vec<&str> = names[..10].iter().map(String::as_str).collect();
    assert_eq!(
        lines[0],
        format!("Not imported: {} and 19990 more.", first.join(", "))
    );
    assert!(lines[0].len() < 400, "{}", lines[0].len());
    let ten = PersonaCandidate {
        files: crowded.files[..10].to_vec(),
        ..crowded
    };
    assert_eq!(
        persona_lines(&ten)[0],
        format!("Not imported: {} and {}.", first[..9].join(", "), first[9])
    );
}

#[test]
fn import_failures_show_the_same_line_on_both_apps() {
    use super::{import_failure_line, ImportCallFailure};
    use crate::imports::{IMPORT_BUSY, IMPORT_FAILED, IMPORT_UNREACHABLE, NO_SPACE_IMPORT};
    let answered =
        |status, detail| import_failure_line(ImportCallFailure::Answered { status, detail });
    assert_eq!(
        import_failure_line(ImportCallFailure::Unreachable),
        IMPORT_UNREACHABLE
    );
    assert_eq!(
        import_failure_line(ImportCallFailure::Unreadable),
        crate::backup::UNREADABLE_REPLY
    );
    assert_eq!(answered(409, Some(IMPORT_BUSY)), IMPORT_BUSY);
    assert_eq!(answered(503, Some(" No room. ")), "No room.");
    assert_eq!(answered(500, Some(IMPORT_FAILED)), IMPORT_FAILED);
    assert_eq!(answered(500, Some(NO_SPACE_IMPORT)), NO_SPACE_IMPORT);
    // A 500 that isn't import copy, an empty sentence, a long body and
    // a 502 all show the import's own line.
    assert_eq!(
        answered(500, Some("disk on fire at /Users/me")),
        IMPORT_FAILED
    );
    assert_eq!(answered(400, Some("  ")), IMPORT_FAILED);
    let long = "x".repeat(600);
    assert_eq!(answered(400, Some(&long)), IMPORT_FAILED);
    assert_eq!(answered(502, Some("Bad gateway")), IMPORT_FAILED);
    for detail in [None, Some("  ")] {
        assert!(answered(404, detail).contains("Update the Bruhs server"));
    }
    for gone in [
        crate::imports::IMPORT_GONE,
        crate::imports::IMPORT_CHAT_GONE,
    ] {
        assert_eq!(answered(404, Some(gone)), gone);
    }
}
