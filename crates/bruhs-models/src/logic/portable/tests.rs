use super::*;

fn user(text: &str) -> PortableMessage {
    PortableMessage {
        role: Role::User,
        parts: vec![PortablePart::Text(text.into())],
        started_at_ms: None,
        model: None,
    }
}

fn assistant(parts: Vec<PortablePart>) -> PortableMessage {
    PortableMessage {
        role: Role::Assistant,
        parts,
        started_at_ms: None,
        model: None,
    }
}

#[test]
fn every_source_round_trips_its_wire_name() {
    for source in ImportSource::ALL {
        let json = serde_json::to_string(&source).unwrap();
        assert_eq!(json, format!("\"{}\"", source.as_str()));
        assert_eq!(ImportSource::parse(source.as_str()), Some(source));
    }
    assert_eq!(ImportSource::parse("vim"), None);
    assert_eq!(
        (
            ImportSource::ChatGpt.as_str(),
            ImportSource::OpenClaw.as_str()
        ),
        ("chatgpt", "openclaw")
    );
    assert_eq!(
        ImportSource::LOCAL,
        [
            ImportSource::ClaudeCode,
            ImportSource::Codex,
            ImportSource::Cursor
        ]
    );
    assert!(
        ImportSource::Grok.is_export()
            && ImportSource::Hermes.is_agent()
            && !ImportSource::Codex.is_export()
    );
    assert_eq!(ImportSource::Hermes.label(), "Hermes Agent");
    let q: ImportThreadQuery = serde_json::from_str(r#"{"source":"codex","id":"x"}"#).unwrap();
    assert_eq!(q.upload, None);
}

#[test]
fn markdown_keeps_text_and_tools_and_drops_thinking() {
    let messages = vec![
        user("Fix the paging bug"),
        assistant(vec![
            PortablePart::Thinking("secret reasoning".into()),
            PortablePart::ToolCall(PortableToolCall {
                id: "t1".into(),
                tool: "Bash".into(),
                input: serde_json::json!({"command": "pytest -q"}),
                output: Some("1 failed\n2 passed".into()),
                is_error: false,
            }),
            PortablePart::Text("Fixed: the last page is kept.".into()),
        ]),
    ];
    let md = transcript_markdown("Paging", "Claude Code", &messages, 10_000);
    assert!(md.starts_with("# Paging\n\n_Conversation from Claude Code._"));
    assert!(md.contains("## User\n\nFix the paging bug"));
    assert!(md.contains("- tool `Bash`: pytest -q\n  output: 1 failed 2 passed"));
    assert!(md.contains("Fixed: the last page is kept."));
    assert!(!md.contains("secret reasoning"));
}

#[test]
fn a_long_transcript_keeps_the_newest_messages() {
    let messages: Vec<_> = (0..50)
        .map(|i| user(&format!("message {i} {}", "x".repeat(80))))
        .collect();
    let md = transcript_markdown("Long", "Cursor", &messages, 1_000);
    assert!(md.chars().count() <= 1_000);
    assert!(md.contains("message 49"));
    assert!(!md.contains("message 0 "));
    assert!(md.contains("earlier messages omitted"));
}

#[test]
fn only_a_thread_without_a_session_carries_context() {
    let candidate = ImportCandidate {
        source: ImportSource::Cursor,
        id: "c1".into(),
        title: "Chat".into(),
        cwd: None,
        updated_at: EpochMs::UNIX_EPOCH,
        provider: None,
        session_id: None,
        model: None,
    };
    let imported = ImportedThread::new(candidate.clone(), vec![user("hi")]);
    assert!(imported
        .context
        .as_deref()
        .is_some_and(|c| c.contains("hi")));
    let resumable = ImportedThread::new(
        ImportCandidate {
            session_id: Some("s".into()),
            provider: Some(AgentProvider::Claude),
            ..candidate
        },
        vec![user("hi")],
    );
    assert_eq!(resumable.context, None);
}

#[test]
fn resume_commands_quote_what_the_shell_would_split() {
    assert_eq!(
        resume_command(AgentProvider::Claude, "abc-1", Some("/Users/me/my repo")),
        "cd '/Users/me/my repo' && claude --resume abc-1"
    );
    assert_eq!(
        resume_command(AgentProvider::Codex, "019a", None),
        "codex resume 019a"
    );
    assert_eq!(
        resume_command(AgentProvider::Claude, "abc-1", None),
        "cd ~ && claude --resume abc-1"
    );
    assert_eq!(shell_quote("it's"), r"'it'\''s'");
}

#[test]
fn an_import_continues_on_its_sessions_provider() {
    let base = ImportCandidate {
        source: ImportSource::Codex,
        id: "x".into(),
        title: "t".into(),
        cwd: None,
        updated_at: EpochMs::UNIX_EPOCH,
        provider: Some(AgentProvider::Codex),
        session_id: Some("s".into()),
        model: Some("gpt-5.5".into()),
    };
    assert_eq!(import_model(&base), "gpt-5.5");
    let unknown = ImportCandidate {
        model: None,
        ..base.clone()
    };
    assert_eq!(
        AgentProvider::for_model(&import_model(&unknown)),
        AgentProvider::Codex
    );
    let claude_model_on_codex = ImportCandidate {
        model: Some("claude-opus-5-5".into()),
        ..base.clone()
    };
    assert_eq!(
        AgentProvider::for_model(&import_model(&claude_model_on_codex)),
        AgentProvider::Codex
    );
    let cursor = ImportCandidate {
        provider: None,
        session_id: None,
        model: None,
        ..base
    };
    assert_eq!(import_model(&cursor), crate::agent::DEFAULT_AGENT_MODEL);
}

#[test]
fn context_rides_ahead_of_prose_but_not_slash_commands() {
    let carried = with_import_context("# Earlier", "next");
    assert!(carried.starts_with("This thread continues"));
    assert!(carried.ends_with("# Earlier\n\n---\n\nnext"));
    assert_eq!(with_import_context("# Earlier", " /compact"), " /compact");
    assert_eq!(thread_context("t", &[]), None);
    assert!(thread_context("t", &[user("hi")]).is_some_and(|text| text.contains("hi")));
}

#[test]
fn titles_come_from_the_first_prompt() {
    assert_eq!(title_from_prompt("  fix\n the bug  "), "fix the bug");
    assert_eq!(title_from_prompt(""), "Imported thread");
    assert_eq!(title_from_prompt(&"a".repeat(80)).chars().count(), 61);
}
