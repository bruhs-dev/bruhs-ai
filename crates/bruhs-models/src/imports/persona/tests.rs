use super::*;
use crate::crew::{create_command, BruhAccess, BruhLook};
use crate::reactive::{ProposalStatus, ReactiveChange, ReactiveCommand, ReactiveProposal};

fn persona(memory: &str) -> PersonaCandidate {
    PersonaCandidate {
        id: "p1".into(),
        source: ImportSource::OpenClaw,
        folder: "/home/example/clawd".into(),
        name: "Pinch".into(),
        instructions: "Be kind.".into(),
        memory: memory.into(),
        files: Vec::new(),
        clipped: false,
        dropped_identity: Vec::new(),
        left_out_logs: 0,
    }
}

#[test]
fn identity_reads_the_template_and_drops_placeholders() {
    let text = "# IDENTITY\n- **Name:** Pinch\n- **Creature:** a tidy crab\n- **Vibe:** (pick something you like)\n- emoji: 🦀\nAvatar: avatars/pinch.png\n";
    let id = identity_fields(text);
    assert_eq!(id.name.as_deref(), Some("Pinch"));
    assert_eq!(id.creature.as_deref(), Some("a tidy crab"));
    assert_eq!(id.vibe, None);
    assert_eq!(id.emoji.as_deref(), Some("🦀"));
    assert_eq!(id.avatar.as_deref(), Some("avatars/pinch.png"));
    let id = identity_fields("- **Name:**\n- NAME: https://example.com/a:b\n- Theme: dark\n");
    assert_eq!(id.name.as_deref(), Some("https://example.com/a:b"));
    assert_eq!(
        identity_fields("Just prose: no labels\n"),
        IdentityFields::default()
    );
    let id = identity_fields(
            "- **Name:** *Pinch*\n- **Vibe:** _(how do you come across?)_\n- **Creature:** *(pick)*\n- Emoji: __\n",
        );
    assert_eq!(id.name.as_deref(), Some("Pinch"));
    assert_eq!((id.vibe, id.creature, id.emoji), (None, None, None));
}

#[test]
fn hermes_entries_split_on_the_section_sign() {
    assert_eq!(
        hermes_entries("Likes tea\n§\nWorks in Lisbon\nOn weekdays\n§\nLikes tea\n§\n"),
        vec![
            "Likes tea".to_string(),
            "Works in Lisbon\nOn weekdays".to_string()
        ]
    );
    assert!(hermes_entries("\n§\n  \n§\n").is_empty());
}

#[test]
fn personas_assemble_in_order_and_cut_to_fit() {
    let texts = PersonaTexts {
        source: ImportSource::OpenClaw,
        fallback_name: "OpenClaw".into(),
        identity: Some(IdentityFields {
            name: Some(" Pin\u{202e}ch ".into()),
            creature: Some("a crab".into()),
            emoji: Some("🦀".into()),
            ..Default::default()
        }),
        instructions: vec![
            ("SOUL.md".into(), "Be kind.".into()),
            ("AGENTS.md".into(), "x".repeat(MAX_TEXT_CHARS)),
        ],
        memory: vec![("USER.md".into(), "Prefers short answers.".into())],
    };
    let p = assemble_persona(&texts);
    assert_eq!(p.name, "Pinch");
    assert!(p.instructions.starts_with(
        "Identity from IDENTITY.md\nName: Pinch\nCreature: a crab\n\n## SOUL.md\n\nBe kind."
    ));
    assert!(
        p.clipped
            && p.instructions.chars().count() <= MAX_TEXT_CHARS
            && p.instructions.ends_with(CUT_MARK)
    );
    assert!(p.instructions.contains("\n\n## AGENTS.md\n\nxxx"));
    assert_eq!(p.memory, "## OpenClaw: USER.md\n\nPrefers short answers.");
    assert_eq!(p.dropped_identity, vec!["Emoji".to_string()]);
    assert_eq!(persona_name(None, "Hermes Agent"), "Hermes Agent");
    assert_eq!(persona_name(Some(&"n".repeat(60)), "x").chars().count(), 40);
    assert_eq!(persona_name(Some(" \u{200b}\u{7} "), "work"), "work");
    // Bidi isolates and the Arabic letter mark reorder text: dropped.
    assert_eq!(
        persona_name(Some("\u{2066}Sc\u{2067}out\u{2068}\u{2069}\u{61c}"), "x"),
        "Scout"
    );
    assert_eq!(persona_name(Some("\u{2069}\u{61c}"), "work"), "work");
}

#[test]
fn cuts_land_on_characters_and_later_sections_drop() {
    let sections = vec![
        ("A.md".to_string(), "ab".to_string()),
        ("B.md".to_string(), "🦀".repeat(40)),
        ("C.md".to_string(), "never".to_string()),
    ];
    let budget = 40;
    let (text, cut) = fit_sections(&sections, |label| format!("## {label}"), budget);
    assert!(cut && text.ends_with(CUT_MARK) && text.chars().count() <= budget);
    assert!(text.starts_with("## A.md\n\nab\n\n## B.md\n\n🦀") && !text.contains("C.md"));
    let (whole, cut) = fit_sections(&sections[..1], |label| format!("## {label}"), budget);
    assert_eq!((whole.as_str(), cut), ("## A.md\n\nab", false));
    let empty = PersonaTexts {
        source: ImportSource::Hermes,
        fallback_name: "work".into(),
        identity: None,
        instructions: vec![("SOUL.md".into(), "  \n".into())],
        memory: Vec::new(),
    };
    let nul = PersonaTexts {
        source: ImportSource::OpenClaw,
        fallback_name: "OpenClaw".into(),
        identity: Some(IdentityFields {
            creature: Some("a\0crab".into()),
            ..Default::default()
        }),
        instructions: vec![("SOUL.md".into(), "Be\0 kind.".into())],
        memory: vec![("USER.md".into(), "\0Tea\0".into())],
    };
    let p = assemble_persona(&nul);
    assert_eq!(
        p.instructions,
        "Identity from IDENTITY.md\nCreature: acrab\n\n## SOUL.md\n\nBe kind."
    );
    assert_eq!(p.memory, "## OpenClaw: USER.md\n\nTea");
    let p = assemble_persona(&empty);
    assert_eq!(
        (p.name.as_str(), p.instructions.as_str(), p.memory.as_str()),
        ("work", "", "")
    );
    assert!(!p.clipped && p.dropped_identity.is_empty());
}

#[test]
fn imported_memory_only_travels_as_a_proposal() {
    let persona = persona("## OpenClaw: USER.md\n\nTea");
    let draft = draft_from_persona(&persona, "claude-sonnet-x");
    assert_eq!(
        (draft.model.as_str(), draft.effort.as_deref()),
        ("claude-sonnet-x", None)
    );
    let ReactiveCommand::CreateBruh { agent, access, .. } =
        create_command("b1".into(), &draft, BruhLook::default(), None)
    else {
        panic!()
    };
    assert_eq!(
        (agent.memory.as_str(), agent.instructions.as_str()),
        ("", "Be kind.")
    );
    assert_eq!(access, BruhAccess::default());
    assert!(
        matches!(propose_memory("b1".into(), persona.memory.clone()),
            ReactiveCommand::Propose { change: ReactiveChange::SetMemory { agent_id, memory } } if agent_id == "b1" && memory == persona.memory)
    );
}

#[test]
fn a_prefill_sends_memory_only_after_the_bruh_exists() {
    let prefill = prefill_from_persona(&persona("## OpenClaw: USER.md\n\nTea"));
    assert_eq!(prefill.draft.name, "Pinch");
    assert_eq!(prefill.draft.instructions, "Be kind.");
    assert_eq!(prefill.draft.model, crate::agent::DEFAULT_AGENT_MODEL);
    assert_eq!(prefill.memory, "## OpenClaw: USER.md\n\nTea");
    assert_eq!(
        prefill.lines,
        persona_lines(&persona("## OpenClaw: USER.md\n\nTea"))
    );
    assert_eq!(
        after_created(&prefill, "b1"),
        Some(propose_memory("b1".into(), prefill.memory.clone()))
    );
    assert_eq!(
        after_created(&prefill_from_persona(&persona("  ")), "b1"),
        None
    );
    let start = MoveInStart {
        tab: MoveInTab::ByPrompt,
        text: Some("Tea".into()),
        from: Some(export_memory_from(ImportSource::ClaudeAi)),
    };
    // Clearing the answer keeps the tab and heading it was opened with.
    let cleared = MoveInStart {
        text: None,
        ..start.clone()
    };
    assert_eq!(cleared.tab, MoveInTab::ByPrompt);
    assert_eq!(cleared.from.as_deref(), Some("Claude.ai export"));
    assert_ne!(cleared, start);
    assert_ne!(MoveInTab::OpenClaw, MoveInTab::Hermes);
    assert_eq!(moved_in_from("2026-11-21"), "Pasted answer, 2026-11-21");
}

#[test]
fn make_a_bruh_carries_the_answer_or_refuses_it() {
    let from = "Claude.ai export";
    let prefill = prefill_for_answer("  Likes tea.  ", from).unwrap().unwrap();
    assert_eq!(prefill.memory, "## Claude.ai export\n\nLikes tea.");
    assert_eq!(prefill.draft.name, "");
    assert_eq!(prefill.draft.instructions, "");
    assert_eq!(prefill.draft.model, crate::agent::DEFAULT_AGENT_MODEL);
    assert_eq!(prefill.lines, [MEMORY_WAITS]);
    assert_eq!(
        after_created(&prefill, "b1"),
        Some(propose_memory("b1".into(), prefill.memory.clone()))
    );
    // Nothing in the area: a blank bruh.
    assert_eq!(prefill_for_answer(" \n", from), Ok(None));
    // Over the cap: refused with its copy, never a blank bruh.
    let long = "x".repeat(MAX_TEXT_CHARS);
    assert_eq!(prefill_for_answer(&long, from), Err(MOVE_IN_TOO_LONG));
}

#[test]
fn moving_in_appends_and_checks_the_budget() {
    assert_eq!(
        moved_in_memory("", "  Likes tea\u{7}\n", "Pasted answer, 2026-11-21").unwrap(),
        "## Pasted answer, 2026-11-21\n\nLikes tea"
    );
    assert_eq!(
        moved_in_memory("Old\n", "New", "X").unwrap(),
        "Old\n\n## X\n\nNew"
    );
    assert_eq!(
        moved_in_memory("", "a\tb\r\nc\u{200b}\u{feff}d", "X").unwrap(),
        "## X\n\na\tb\ncd"
    );
    // Isolates and the letter mark go; line and paragraph separators
    // keep their break as a newline.
    assert_eq!(
        moved_in_memory("", "a\u{2066}b\u{2069}\u{61c}\u{2028}c\u{2029}d\te", "X").unwrap(),
        "## X\n\nab\nc\nd\te"
    );
    assert_eq!(moved_in_memory("Old", "  ", "X"), Err(MOVE_IN_EMPTY));
    assert_eq!(
        moved_in_memory("Old", "\u{202e}\u{7}", "X"),
        Err(MOVE_IN_EMPTY)
    );
    assert_eq!(
        moved_in_memory(&"o".repeat(MAX_TEXT_CHARS), "New", "X"),
        Err(MOVE_IN_TOO_LONG)
    );
    // Counted in characters, not bytes: 4-byte crabs that fit by count pass.
    let crabs = "🦀".repeat(MAX_TEXT_CHARS - "## X\n\n".len());
    assert!(moved_in_memory("", &crabs, "X").is_ok());
}

fn proposal(id: &str, change: ReactiveChange, status: ProposalStatus, at: i64) -> ReactiveProposal {
    ReactiveProposal {
        id: id.into(),
        change,
        status,
        created_at: EpochMs::saturating_from_i64(at),
    }
}

fn set_memory(agent: &str, memory: &str) -> ReactiveChange {
    ReactiveChange::SetMemory {
        agent_id: agent.into(),
        memory: memory.into(),
    }
}

#[test]
fn a_personas_hidden_characters_never_reach_the_owner() {
    let mut hidden = persona("Likes\u{202E} tea.\u{200B}\nWalks\tdaily.\u{2028}Sleeps early.");
    hidden.instructions = "Be\u{202E} kind.\u{200B}".into();
    let prefill = prefill_from_persona(&hidden);
    assert_eq!(prefill.memory, "Likes tea.\nWalks\tdaily.\nSleeps early.");
    assert_eq!(prefill.draft.instructions, "Be kind.");
    match after_created(&prefill, "new") {
        Some(ReactiveCommand::Propose {
            change: ReactiveChange::SetMemory { memory, .. },
        }) => assert!(!memory.contains(['\u{202E}', '\u{200B}']), "{memory:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(without_hidden_chars("a\u{0}b\u{2029}c"), "ab\nc");
}

#[test]
fn stale_proposals_are_flagged() {
    assert!(!memory_proposal_drops("Old", "Old\n\n## X\n\nNew"));
    assert!(memory_proposal_drops(
        "Old and edited",
        "Old\n\n## X\n\nNew"
    ));
    assert!(!memory_proposal_drops("", "## X\n\nNew"));
    assert!(!memory_proposal_drops("Old  \n", "Old\n\n## X\n\nNew"));
    // The known miss (D12): a deletion at the end of the memory, or
    // clearing it, still leaves a prefix of the proposal, so it isn't
    // flagged. The card shows the full proposed text instead.
    let proposed = "Likes tea. Lives in Lisbon.\n\n## X\n\nNew";
    assert!(!memory_proposal_drops("Likes tea.", proposed));
    assert!(!memory_proposal_drops("", proposed));

    let agent = crate::reactive::ReactiveAgent {
        id: "b1".into(),
        name: "Pinch".into(),
        instructions: String::new(),
        memory: String::new(),
        model: "m".into(),
        project_path: String::new(),
        enabled: true,
    };
    let snapshot = ReactiveSnapshot {
        proposals: vec![
            proposal(
                "older",
                set_memory("b1", "one"),
                ProposalStatus::Pending,
                10,
            ),
            proposal("other", set_memory("b2", "x"), ProposalStatus::Pending, 30),
            proposal("done", set_memory("b1", "y"), ProposalStatus::Approved, 40),
            proposal(
                "save",
                ReactiveChange::SaveAgent { agent },
                ProposalStatus::Pending,
                50,
            ),
            proposal(
                "newer",
                set_memory("b1", "two"),
                ProposalStatus::Pending,
                20,
            ),
        ],
        ..Default::default()
    };
    let pending = pending_memory_proposals(&snapshot, "b1");
    assert_eq!(
        pending,
        vec![
            PendingMemory {
                proposal_id: "newer",
                memory: "two",
                created_at: EpochMs::saturating_from_i64(20),
            },
            PendingMemory {
                proposal_id: "older",
                memory: "one",
                created_at: EpochMs::saturating_from_i64(10),
            },
        ]
    );
    assert!(pending_memory_proposals(&snapshot, "b3").is_empty());
}
