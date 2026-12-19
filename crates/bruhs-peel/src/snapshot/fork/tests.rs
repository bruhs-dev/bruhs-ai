use super::*;
use serde_json::json;

fn history(messages: serde_json::Value) -> History {
    History {
        messages: serde_json::from_value(messages).unwrap(),
        ..History::default()
    }
}

fn texts(fork: &ForkContext) -> Vec<String> {
    fork.history.iter().map(|m| m.text()).collect()
}

#[test]
fn fork_history_names_uploads_once_without_their_transcript_labels() {
    let history = history(json!([
        {"role": "user", "content": "Read this\nAttached: notes.txt",
         "files": [{"name": "notes.txt", "path": "/uploads/notes.txt"}]},
        {"role": "user", "content": "Attached: plan.md",
         "files": [{"name": "plan.md", "path": "/uploads/plan.md"}]},
        {"role": "assistant", "content": "Done", "duration_ms": 10},
    ]));
    let fork = history.fork_through(2, "parent".into(), "Parent".into());
    assert_eq!(
        texts(&fork),
        [
            "Read this\n[Attachments: notes.txt]",
            "[Attachments: plan.md]",
            "Done"
        ]
    );
}

#[test]
fn fork_history_leaves_out_local_notices_and_failed_turns() {
    let history = history(json!([
        {"role": "user", "content": "First"},
        {"role": "assistant", "content": "Agent error: unavailable", "error": "unavailable"},
        {"role": "assistant", "content": "Local command output", "local_only": true},
        {"role": "user", "content": "Second"},
        {"role": "assistant", "content": "Answer", "duration_ms": 10},
    ]));
    let fork = history.fork_through(4, "parent".into(), "Parent".into());
    assert_eq!(texts(&fork), ["First", "Second", "Answer"]);
}

#[test]
fn forked_from_caption_truncates_to_the_room_left_in_the_row() {
    let caption = "Forked from Investigate the flaky worktree cleanup";
    assert_eq!(truncated(caption, caption_width(caption)), caption);
    let cut = truncated(caption, 160);
    assert!(cut.ends_with('…'), "{cut}");
    assert!(caption_width(&cut) <= 160, "{cut}");
    assert!(caption.starts_with(cut.trim_end_matches('…')), "{cut}");
    assert_eq!(truncated(caption, 0), "…");
}
