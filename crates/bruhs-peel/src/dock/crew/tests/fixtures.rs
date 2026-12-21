use super::*;
pub(super) fn bruh(id: &str, name: &str) -> BruhState {
    serde_json::from_value(
        serde_json::json!({"agent_id":id,"name":name,"look":{},"access":{},"status":"asleep"}),
    )
    .unwrap()
}
pub(super) fn data() -> ReactiveSnapshot {
    let mut s = ReactiveSnapshot {
        protocol: CREW_PROTOCOL,
        ..Default::default()
    };
    for (id, name) in [("ada", "Ada"), ("sol", "Sol")] {
        s.agents.push(ReactiveAgent {
            id: id.into(),
            name: name.into(),
            instructions: "Review orchard notes.".into(),
            memory: "Keep this.".into(),
            model: WriterCatalog::saved_model_metadata().models[0].id.clone(),
            project_path: PROJECT.into(),
            enabled: true,
        });
        s.bruhs.push(bruh(id, name));
    }
    s.rooms.push(RoomState {
        room: Room {
            id: "orchard".into(),
            name: "Orchard".into(),
            members: vec!["ada".into(), "sol".into()],
            lead: Some("ada".into()),
        },
        last_seq: 1,
        working: Vec::new(),
    });
    s.proposals.push(ReactiveProposal {
        id: "proposal".into(),
        status: ProposalStatus::Pending,
        created_at: bruhs_models::EpochMs::saturating_from_i64(1),
        change: ReactiveChange::SetMemory {
            agent_id: "ada".into(),
            memory: "New memory.".into(),
        },
    });
    s
}

#[cfg(target_os = "macos")]
fn questions() -> ReactiveSnapshot {
    let mut state = data();
    for (i, name) in ["Answered", "Passed", "Apple 🍎", "Orange 🍊", "Private"]
        .into_iter()
        .enumerate()
    {
        let mut item: OutboxItem = serde_json::from_value(serde_json::json!({
            "id":name, "agent_id":if i==4 {"sol"} else {"ada"}, "run_id":"task",
            "title":name, "message":"Which orchard?", "kind":"ask", "created_at":i+1
        }))
        .unwrap();
        if i < 2 {
            item.resolved_at = Some(bruhs_models::EpochMs::saturating_from_i64(5));
        }
        if i == 0 {
            item.answer = Some("East 日本語".into());
        }
        state.outbox.push(item);
    }
    state
}

#[cfg(target_os = "macos")]
#[test]
fn crew_chat_preserves_answered_and_dismissed_questions() {
    let (ui, _) = open(questions(), false);
    let text = doc(&ui, "crew-transcript");
    assert!(
        text.contains("You answered: East 日本語"),
        "Crew chat dropped the saved answer"
    );
    assert_eq!(text.matches("Dismissed").count(), 1);
    assert!(!text.contains("Private"));
}

#[cfg(target_os = "macos")]
#[test]
fn crew_chat_opens_the_selected_question_and_keeps_unrelated_drafts() {
    let (mut ui, host) = open(questions(), false);
    write(&mut ui, WRITE, "Keep me");
    let key = "crew-transcript";
    let Control::Document { text, actions, .. } = &ui.node(key).unwrap().control else {
        panic!("missing chat")
    };
    assert_eq!(actions.len(), 2, "Crew chat must link to each open request");
    let units: Vec<_> = text.text().encode_utf16().collect();
    let action = &actions[1];
    assert_eq!(action.name, "Reply to Orange 🍊");
    assert_eq!(
        String::from_utf16(&units[action.utf16.clone()]).unwrap(),
        "Reply"
    );
    let id = action.id();
    assert!(ui.input(key, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(WRITE));
    assert!(doc(&ui, key).contains("Orange 🍊"));
    write(&mut ui, WRITE, "West");
    press(&mut ui, "crew-conversation");
    assert_eq!(ui.model().dock.crew.draft(), "Keep me");
    assert!(!ui.input(key, Input::Open(id)));
    press(&mut ui, "crew-requests");
    assert_eq!(ui.model().dock.crew.draft(), "");
    press(&mut ui, "crew-next");
    assert_eq!(ui.model().dock.crew.draft(), "West");
    press(&mut ui, "crew-approve");
    confirm(&mut ui);
    assert!(
        matches!(&host.writes.lock().unwrap()[..], [ReactiveCommand::AnswerOutbox {id, message}] if id=="Orange 🍊" && message=="West")
    );
}
