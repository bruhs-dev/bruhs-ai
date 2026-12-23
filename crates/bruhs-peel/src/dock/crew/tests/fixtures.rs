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
    let mut state = questions();
    state.outbox[1].created_at = bruhs_models::EpochMs::saturating_from_i64(6);
    let (mut ui, host) = open(state, false);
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

#[cfg(target_os = "macos")]
#[test]
fn crew_chat_gives_consecutive_questions_independent_inline_editors() {
    let (mut ui, host) = open(questions(), false);
    let names = ["Reply to Apple 🍎", "Reply to Orange 🍊"];
    for (key, name) in ["crew-answer-0", "crew-answer-1"].into_iter().zip(names) {
        let Some(node) = ui.node(key) else {
            panic!("Crew chat has no inline question editor")
        };
        let Control::Editor {
            name: placeholder,
            style,
            value,
            ..
        } = &node.control
        else {
            panic!("expected a multiline editor")
        };
        assert!(placeholder.is_empty());
        assert_eq!(
            style
                .as_ref()
                .and_then(|s| s.accessibility_label.as_deref()),
            Some(name)
        );
        assert!(value.is_empty());
    }
    assert!(ui.node("crew-answer-2").is_none());
    write(&mut ui, WRITE, "Unrelated message");
    write(&mut ui, "crew-answer-0", "East");
    write(&mut ui, "crew-answer-1", "West 🍊");
    assert!(host.writes.lock().unwrap().is_empty());
    ui.resize(680., 720.);
    press(&mut ui, "crew-reply-1");
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains("Orange 🍊") && text.contains("West 🍊"));
    assert!(!text.contains("East") && !text.contains("Unrelated message"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.model().dock.crew.draft(), "Unrelated message");
    press(&mut ui, "crew-reply-1");
    confirm(&mut ui);
    assert!(
        matches!(&host.writes.lock().unwrap()[..], [ReactiveCommand::AnswerOutbox {id, message}] if id=="Orange 🍊" && message=="West 🍊")
    );
    assert_eq!(ui.model().dock.crew.draft(), "Unrelated message");
    assert_eq!(ui.model().dock.crew.answers["Apple 🍎"], "East");
    assert!(!ui.model().dock.crew.answers.contains_key("Orange 🍊"));
}

#[cfg(target_os = "macos")]
#[test]
fn crew_chat_inline_answers_cannot_bypass_read_only_or_a_changed_question() {
    let (ui, host) = open(questions(), true);
    assert!(ui.node("crew-answer-0").is_none());
    assert!(host.writes.lock().unwrap().is_empty());

    let (mut ui, host) = open(questions(), false);
    assert!(
        ui.node("crew-answer-0").is_some(),
        "Missing chat reply field"
    );
    assert!(!ui.input("crew-reply-0", Input::Activate));
    write(&mut ui, "crew-answer-0", "Yes");
    press(&mut ui, "crew-reply-0");
    host.state.lock().unwrap().outbox[2].message = "Allow a different operation?".into();
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert!(host.writes.lock().unwrap().is_empty());
    assert_eq!(ui.model().dock.crew.answers["Apple 🍎"], "Yes");
}

#[cfg(target_os = "macos")]
#[test]
fn crew_chat_and_room_render_safe_assistant_prose_only() {
    let reply = "🍊 **Harvest** <i>tomorrow</i> [unsafe](file:///private) ![schedule](https://orchard.invalid/plan)";
    let run: ReactiveRun = serde_json::from_value(serde_json::json!({
        "id":"reply", "agent_id":"ada", "status":"completed", "trigger":{"type":"chat"},
        "prompt":"**Keep literal**", "thread_id":"t", "created_at":1, "updated_at":2,
        "not_before":1, "result":reply
    }))
    .unwrap();
    let mut failed = run.clone();
    failed.id = "failed".into();
    failed.status = RunStatus::Failed;
    failed.result = None;
    failed.error = Some("**Failed**".into());
    let mut page = Crew {
        snapshot: Arc::new(data()),
        selected: Some(Target::Bruh("ada".into())),
        runs: vec![run, failed],
        tab: Tab::Chat,
        ..Default::default()
    };
    page.render_record();
    let check = |page: &Crew| {
        let doc = page.detail.as_ref().unwrap();
        let text = doc.text();
        assert!(
            text.contains("🍊 Harvest tomorrow unsafe schedule"),
            "Crew showed raw assistant Markdown"
        );
        assert!(!text.contains("file:") && !text.contains("<i>"));
        let links = doc.links();
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target.as_ref(), "https://orchard.invalid/plan");
        let units: Vec<_> = text.encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[links[0].utf16.clone()]).unwrap(),
            "schedule"
        );
        assert_eq!(page.links.len(), 1);
        assert_eq!(page.links[0].utf16, links[0].utf16);
        assert!(doc
            .runs()
            .iter()
            .any(|r| text[r.bytes.clone()] == *"Harvest"
                && r.style.font == appearance::transcript().strong));
    };
    check(&page);
    let chat = page.detail.as_ref().unwrap().text();
    assert!(chat.contains("**Keep literal**") && chat.contains("**Failed**"));
    page.selected = Some(Target::Room("orchard".into()));
    page.messages = vec![RoomMessage {
        id: "room-reply".into(),
        room_id: "orchard".into(),
        seq: 1,
        author: RoomAuthor::Bruh {
            agent_id: "ada".into(),
        },
        text: reply.into(),
        run_id: None,
        outbox_id: None,
        failed: false,
        question: false,
        created_at: bruhs_models::EpochMs::saturating_from_i64(1),
    }];
    page.render_record();
    check(&page);
}
#[cfg(target_os = "macos")]
#[test]
fn crew_prose_opens_only_a_current_link_without_touching_the_draft() {
    use crate::panel::{Backend, Page as PanelPage, Read, Snapshot};
    use std::{future::Future, pin::Pin};
    #[derive(Default)]
    struct Links(Mutex<Vec<String>>);
    impl Backend for Links {
        fn read(&self, _: &str, _: Read) -> Result<PanelPage, String> {
            unreachable!()
        }
        fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
            unreachable!()
        }
        fn stop(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn dismiss(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn open_mail(&self, url: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(url.to_owned());
            Err("fixture error".into())
        }
        fn open_preview(&self, url: &str) -> Result<(), String> {
            self.0.lock().unwrap().push(url.to_owned());
            Ok(())
        }
    }
    let mut state = data();
    state.runs.push(serde_json::from_value(serde_json::json!({
        "id":"turn","agent_id":"ada","status":"completed","trigger":{"type":"chat"},
        "prompt":"[owner](https://owner.invalid)", "thread_id":"t","created_at":2,
        "updated_at":3,"not_before":2,"result":"🍊 [forecast](https://orchard.invalid/weather) [mail](mailto:a@example.invalid) [no](file:///private)"
    })).unwrap());
    let mut model = Sidebar::fixture();
    let links = Arc::new(Links::default());
    model.panel.service = Some(links.clone());
    let host = Arc::new(Host::default());
    *host.state.lock().unwrap() = state;
    model.dock.automations.host = Some(host.clone());
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    finish(&mut ui);
    write(&mut ui, WRITE, "Keep draft");
    let key = "crew-transcript";
    let Control::Document { actions, .. } = &ui.node(key).unwrap().control else {
        panic!("missing transcript")
    };
    assert_eq!(actions.len(), 2, "Crew assistant links are missing");
    let first = actions[0].id();
    let stale = actions[0].action.clone();
    let second = actions[1].id();
    assert!(links.0.lock().unwrap().is_empty());
    assert!(ui.input(key, Input::Open(first)));
    finish(&mut ui);
    assert!(ui.input(key, Input::Open(second)));
    finish(&mut ui);
    assert!(ui
        .model()
        .dock
        .crew
        .error
        .as_deref()
        .is_some_and(|s| s.contains("open the link")));
    assert_eq!(ui.model().dock.crew.draft(), "Keep draft");
    press(&mut ui, "crew-memory");
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert_eq!(
        *links.0.lock().unwrap(),
        [
            "https://orchard.invalid/weather",
            "mailto:a@example.invalid"
        ]
    );
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_reply_lists_and_links_share_one_continuous_background() {
    let mut page = Crew {
        snapshot: Arc::new(data()),
        selected: Some(Target::Bruh("ada".into())),
        runs: vec![serde_json::from_value(serde_json::json!({
            "id":"steps","agent_id":"ada","status":"completed","prompt":"Check the grove",
            "thread_id":"thread","created_at":1,"updated_at":2,"not_before":1,
            "result":"Start **here**.\n\n- Inspect the `east` gate\n- Read the [forecast](https://orchard.invalid/weather)\n\nDone."
        })).unwrap()],
        tab:Tab::Chat,
        ..Default::default()
    };
    page.render_record();
    let doc = page.detail.as_ref().unwrap();
    let text = doc.text();
    let start = text.find("Start").unwrap();
    let end = text.find("Done.").unwrap() + 5;
    let mut covered = start;
    for run in doc
        .runs()
        .into_iter()
        .filter(|r| r.bytes.end > start && r.bytes.start < end)
    {
        assert_eq!(
            run.bytes.start, covered,
            "Crew prose broke its background between blocks"
        );
        assert!(
            matches!(
                run.paragraph.and_then(|p| p.decoration),
                Some(peel::TextDecoration::Background { .. })
            ),
            "Crew prose lost the message background"
        );
        covered = run.bytes.end;
    }
    assert_eq!(
        covered, end,
        "Crew prose background stopped before the last line"
    );
}
