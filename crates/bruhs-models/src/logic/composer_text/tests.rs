use super::*;

fn applied(text: &str, start: usize, end: usize, key: ComposerKey) -> (String, usize) {
    match composer_edit(text, start, end, key) {
        ComposerEdit::Apply {
            text: insert,
            start,
            end,
            caret,
        } => {
            let mut next = String::new();
            next.push_str(&text[..start]);
            next.push_str(&insert);
            next.push_str(&text[end..]);
            (next, caret)
        }
        other => panic!("expected apply, got {other:?}"),
    }
}

#[test]
fn paste_thresholds() {
    assert_eq!(paste_outcome("hi", "", false), PasteOutcome::Insert);
    assert_eq!(paste_outcome("hi", "there", false), PasteOutcome::Insert);
    let large = "x".repeat(LARGE_PASTE_BYTES);
    assert_eq!(paste_outcome("", &large, false), PasteOutcome::Attach);
    assert_eq!(
        paste_outcome("", &large, true),
        PasteOutcome::Insert,
        "cmd-shift-v stays inline"
    );
    let almost = "x".repeat(LARGE_PASTE_BYTES - 1);
    assert_eq!(paste_outcome("", &almost, false), PasteOutcome::Insert);
    let room = "a".repeat(MESSAGE_CHAR_LIMIT - 2);
    assert_eq!(paste_outcome(&room, "abcd", false), PasteOutcome::Attach);
    assert!(exceeds_message_limit(&"a".repeat(MESSAGE_CHAR_LIMIT + 1)));
    assert!(!exceeds_message_limit(&"a".repeat(MESSAGE_CHAR_LIMIT)));
}

#[test]
fn paste_names_and_prompts() {
    assert_eq!(paste_name(["note.txt"]), "paste.txt");
    assert_eq!(paste_name(["paste.txt"]), "paste-2.txt");
    assert_eq!(paste_name(["paste.txt", "paste-2.txt"]), "paste-3.txt");
    assert_eq!(safe_paste_filename("notes.txt"), "notes.txt");
    assert_eq!(safe_paste_filename("../etc/passwd"), "paste.txt");
    assert_eq!(safe_paste_filename(".."), "paste.txt");
    assert_eq!(paste_disk_name("abc", "notes.txt"), "abc-notes.txt");
    let files = [TextAttachment {
        name: "paste.txt".into(),
        text: "body".into(),
    }];
    assert_eq!(
        visible_prompt("  hello  ", &files),
        "hello\n\nAttached: paste.txt"
    );
    assert_eq!(visible_prompt("   ", &files), "Attached: paste.txt");
    assert_eq!(visible_prompt("  hello  ", &[]), "  hello  ");
    assert_eq!(
            agent_prompt("hello\n\nAttached: paste.txt", &[("paste.txt".into(), "/tmp/p".into())]),
            "hello\n\nAttached: paste.txt\n\nRead these text files if you need the pasted text\npaste.txt /tmp/p"
        );
    assert_eq!(agent_prompt("hello", &[]), "hello");
}

#[test]
fn shareable_messages_exclude_the_known_upload_suffix() {
    let files = [crate::logic::attachments::UploadedFile {
        name: "notes.txt".into(),
        path: "/local/notes.txt".into(),
    }];
    assert_eq!(
        without_uploaded_file_labels("Review\n\nAttached: notes.txt", &files),
        "Review"
    );
    assert_eq!(
        without_uploaded_file_labels("Attached: notes.txt", &files),
        ""
    );
    assert_eq!(
        without_uploaded_file_labels("Review Attached: notes.txt", &files),
        "Review Attached: notes.txt"
    );
}

#[test]
fn enter_opens_and_closes_fences_without_sending() {
    assert!(matches!(
        composer_edit("hello", 5, 5, ComposerKey::Enter),
        ComposerEdit::Submit
    ));
    let (text, caret) = applied("```rust", 3, 3, ComposerKey::Enter);
    assert_eq!(text, "```rust\n");
    assert_eq!(caret, 8);
    let (text, caret) = applied("```rust\nlet x = 1;\n```", 20, 20, ComposerKey::Enter);
    assert_eq!(text, "```rust\nlet x = 1;\n```\n");
    assert_eq!(caret, text.len());
    let (text, caret) = applied("```rust\nlet x = 1;\n\n", 20, 20, ComposerKey::Enter);
    assert_eq!(text, "```rust\nlet x = 1;\n```\n");
    assert_eq!(caret, text.len());
    let inside = applied("```rust\n  let x = 1;", 20, 20, ComposerKey::Enter);
    assert_eq!(inside.0, "```rust\n  let x = 1;\n  ");
    assert_eq!(inside.1, inside.0.len());
    assert!(matches!(
        composer_edit("```\ncode\n```\nstill", 4, 8, ComposerKey::Enter),
        ComposerEdit::Apply { .. }
    ));
    assert!(matches!(
        composer_edit("```\ncode\n```\nstill", 13, 18, ComposerKey::Enter),
        ComposerEdit::Submit
    ));
}

#[test]
fn shift_enter_continues_lists_and_leaves_empty_ones() {
    let (text, caret) = applied("- alpha", 7, 7, ComposerKey::ShiftEnter);
    assert_eq!(text, "- alpha\n- ");
    assert_eq!(caret, text.len());
    let (text, _) = applied("- alpha", 3, 3, ComposerKey::ShiftEnter);
    assert_eq!(text, "- a\n- lpha");
    let (text, caret) = applied("12. item", 8, 8, ComposerKey::ShiftEnter);
    assert_eq!(text, "12. item\n13. ");
    assert_eq!(caret, text.len());
    let (text, _) = applied("- [x] done", 11, 11, ComposerKey::ShiftEnter);
    assert_eq!(text, "- [x] done\n- [ ] ");
    let (text, _) = applied("> > quote", 9, 9, ComposerKey::ShiftEnter);
    assert_eq!(text, "> > quote\n> > ");
    let (text, caret) = applied("  - ", 4, 4, ComposerKey::ShiftEnter);
    assert_eq!(text, "");
    assert_eq!(caret, 0);
    let (text, caret) = applied("- a\n- \n- b", 5, 5, ComposerKey::ShiftEnter);
    assert_eq!(text, "- a\n\n- b");
    assert_eq!(caret, 4);
    assert!(matches!(
        composer_edit("# heading", 10, 10, ComposerKey::ShiftEnter),
        ComposerEdit::Pass
    ));
    assert!(matches!(
        composer_edit("---", 3, 3, ComposerKey::ShiftEnter),
        ComposerEdit::Pass
    ));
    assert!(matches!(
        composer_edit("- alpha", 0, 7, ComposerKey::ShiftEnter),
        ComposerEdit::Pass
    ));
    assert!(matches!(
        composer_edit("- alpha", 7, 7, ComposerKey::Enter),
        ComposerEdit::Submit
    ));
}

#[test]
fn tab_indents_lists_and_code_and_backspace_opens_a_fence() {
    let (text, _) = applied("- a\n- b", 0, 6, ComposerKey::Tab);
    assert_eq!(text, "  - a\n  - b");
    let (text, _) = applied("  - a\n  - b", 0, 10, ComposerKey::ShiftTab);
    assert_eq!(text, "- a\n- b");
    assert!(matches!(
        composer_edit("- a", 2, 2, ComposerKey::ShiftTab),
        ComposerEdit::Pass
    ));
    assert!(matches!(
        composer_edit("plain", 0, 5, ComposerKey::Tab),
        ComposerEdit::Pass
    ));
    let (text, _) = applied("```\ncode", 4, 4, ComposerKey::Tab);
    assert_eq!(text, "```\n  code");
    assert!(matches!(
        composer_edit("```rust", 0, 0, ComposerKey::Tab),
        ComposerEdit::Pass
    ));
    let (text, caret) = applied("```rust\nhello", 0, 0, ComposerKey::Backspace);
    assert_eq!(text, "hello");
    assert_eq!(caret, 0);
    let (text, _) = applied("```rust\nhello", 8, 8, ComposerKey::Backspace);
    assert_eq!(text, "hello");
    assert!(matches!(
        composer_edit("```rust\nhello", 4, 4, ComposerKey::Backspace),
        ComposerEdit::Pass
    ));
}

#[test]
fn overlay_colors_markers_without_weight_or_size() {
    let away = overlay_html("**hi** `<b>`", 3);
    assert!(away.contains("text-transparent"));
    assert!(away.contains("text-rambutan-100"));
    assert!(away.contains("&lt;b&gt;"));
    assert!(!away.contains("<b>"));
    assert!(!away.contains("font-"));
    let on_marker = overlay_html("**hi**", 1);
    assert!(on_marker.contains("text-rambutan-400"));
    let heading = overlay_html("note\n# Title", 0);
    assert!(heading.contains("text-rambutan-500"));
    assert!(heading.contains("text-persimmon-300"));
    let editing = overlay_html("# Title", 2);
    assert!(editing.contains("text-rambutan-400"));
    assert!(!overlay_html("#1234", 0).contains("text-persimmon-300"));
    assert!(overlay_html("> quoted", 0).contains("text-rambutan-300"));
    assert!(overlay_html("---", 0).contains("text-rambutan-600"));
    assert!(overlay_html("```rust\nlet x = 1;", 0).contains("bg-longan-800"));
    assert_eq!(overlay_html("", 0), "");
    let chip = crate::logic::context_chip::ContextChip {
        id: "p".into(),
        start: 4,
        end: 8,
        kind: crate::logic::context_chip::ChipKind::PullRequest {
            number: 128,
            title: "Open the gate".into(),
            url: "https://example/128".into(),
            state: "open".into(),
        },
    };
    let painted = overlay_html_with_chips("see #128 next", 0, &[chip]);
    assert!(painted.contains("data-chip-start=\"4\""));
    assert!(painted.contains(">#128</span>"));
    assert!(!painted.contains("font-"));
    assert!(!painted.contains("px-"));
    assert_eq!(
        overlay_html_with_chips("**hi**", 0, &[]),
        overlay_html("**hi**", 0)
    );
}

#[test]
fn fence_language_rewrites_the_opening_line() {
    let found = fences("```rust\nlet x = 1;\n```");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].info, "rust");
    assert_eq!(found[0].line_index, 0);
    assert_eq!(
        set_fence_language("```rust\nlet x = 1;", 0, "python").as_deref(),
        Some("```python\nlet x = 1;")
    );
    assert_eq!(
        set_fence_language("```\nlet x = 1;", 0, "text").as_deref(),
        Some("```text\nlet x = 1;")
    );
    assert!(set_fence_language("```rust\n```", 8, "python").is_none());
    assert!(set_fence_language("```rust", 0, "nope").is_none());
}

#[test]
fn hash_without_a_space_is_not_a_heading_and_fences_ignore_extra_ticks() {
    assert!(matches!(
        composer_edit("#1234", 5, 5, ComposerKey::Enter),
        ComposerEdit::Submit
    ));
    assert!(fences("````rust").is_empty());
    assert_eq!(fences("``` rust").len(), 1);
    assert_eq!(fences("``` rust")[0].info, "rust");
}

#[test]
fn paste_summary_formats_lines_and_size() {
    assert_eq!(paste_summary("hello"), "1 line, 5 B");
    let two_kb = "a\n".repeat(1_000);
    assert_eq!(paste_summary(&two_kb), "1,000 lines, 2 KB");
}

#[test]
fn approaching_message_limit_warns_between_eighty_and_hundred_percent() {
    assert_eq!(approaching_message_limit_hint("short", 0), None);
    let at_warn = "a".repeat(MESSAGE_WARN_CHARS);
    assert_eq!(
        approaching_message_limit_hint(&at_warn, 0).as_deref(),
        Some("96,000 of 120,000 characters")
    );
    let at_limit = "a".repeat(MESSAGE_CHAR_LIMIT);
    assert_eq!(
        approaching_message_limit_hint(&at_limit, 0).as_deref(),
        Some("120,000 of 120,000 characters")
    );
    let over = "a".repeat(MESSAGE_CHAR_LIMIT + 1);
    assert_eq!(approaching_message_limit_hint(&over, 0), None);
}
