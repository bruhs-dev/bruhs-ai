use super::*;
mod room;
use bruhs_models::delivery::writer_catalog::WriterCatalog;
use peel::{Control, Input, Session, Shortcut};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

const PROJECT: &str = "/synthetic/orchard";
#[derive(Default)]
struct Host {
    state: Mutex<ReactiveSnapshot>,
    writes: Mutex<Vec<ReactiveCommand>>,
    untrusted: AtomicBool,
    fail: AtomicBool,
    wrong_room: AtomicBool,
    #[cfg(target_os = "macos")]
    plugins: plugins::PluginHost,
    #[cfg(target_os = "macos")]
    listing: Mutex<Option<bruhs_models::vault::VaultListing>>,
    #[cfg(target_os = "macos")]
    browser: Mutex<bruhs_models::local_tools::ComputerState>,
    #[cfg(target_os = "macos")]
    feed: Mutex<Option<Arc<Feed>>>,
    #[cfg(target_os = "macos")]
    commands: Mutex<Vec<bruhs_models::local_tools::ComputerRequest>>,
}
mod fixtures;
use fixtures::{bruh, data};
#[cfg(target_os = "macos")]
mod plugins;
impl AutomationHost for Host {
    #[cfg(target_os = "macos")]
    fn crew_plugins(
        &self,
        change: Option<(&str, &AppGrant, bool)>,
    ) -> Result<bruhs_models::apps::AppsListing, String> {
        if let Some((id, grant, on)) = change {
            self.plugin_grant(id, grant, on)?;
        }
        self.plugin_accounts()
    }
    #[cfg(target_os = "macos")]
    fn crew_vault(&self) -> Result<bruhs_models::vault::VaultListing, String> {
        self.listing
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "private synthetic error".into())
    }
    #[cfg(target_os = "macos")]
    fn set_crew_vault(&self, id: &str, entries: Vec<String>) -> Result<ReactiveSnapshot, String> {
        self.change(ReactiveCommand::SetVault {
            agent_id: id.to_owned(),
            entries,
        })
    }
    #[cfg(target_os = "macos")]
    fn feed_connector(&self) -> Option<crate::FeedConnector> {
        let feed = self.feed.lock().unwrap().clone()?;
        Some(Arc::new(move |id| {
            assert_eq!(id, "synthetic");
            Some(feed.clone())
        }))
    }
    #[cfg(target_os = "macos")]
    fn computer(
        &self,
        id: &str,
        request: Option<bruhs_models::local_tools::ComputerRequest>,
    ) -> Result<bruhs_models::local_tools::ComputerState, String> {
        use bruhs_models::local_tools::{ComputerRequest as Request, Control as Driver};
        assert_eq!(id, "ada");
        let mut browser = self.browser.lock().unwrap();
        if let Some(request) = request {
            self.commands.lock().unwrap().push(request);
            match request {
                Request::Open => browser.session_id = Some("synthetic".into()),
                Request::Close => browser.session_id = None,
                Request::TakeControl => browser.control = Driver::Owner,
                Request::HandBack => {
                    browser.control = Driver::Bruh;
                    browser.headed = false;
                }
                Request::OpenWindow => browser.headed = true,
            }
        }
        Ok(browser.clone())
    }

    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        Ok(self.state.lock().unwrap().clone())
    }
    fn trusted(&self, project: &str) -> bool {
        project == PROJECT && !self.untrusted.load(Ordering::SeqCst)
    }
    fn models(&self, _: &str) -> Result<WriterCatalog, String> {
        Ok(WriterCatalog::saved_model_metadata())
    }
    fn runs(&self, _: &str) -> Result<Vec<ReactiveRun>, String> {
        Ok(Vec::new())
    }
    fn room_messages(&self, room: &str, before: Option<&str>) -> Result<Vec<RoomMessage>, String> {
        let id = if self.wrong_room.load(Ordering::SeqCst) {
            "intruder"
        } else {
            room
        };
        let range = if before.is_none() {
            1..=HISTORY_LIMIT
        } else {
            0..=0
        };
        Ok(range
            .rev()
            .map(|seq| RoomMessage {
                id: format!("message-{seq}"),
                room_id: id.to_string(),
                seq: seq as u64,
                author: RoomAuthor::Owner,
                text: format!("Orchard line {seq}."),
                run_id: None,
                outbox_id: None,
                failed: false,
                question: false,
                created_at: bruhs_models::EpochMs::saturating_from_i64(1),
            })
            .collect())
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        self.writes.lock().unwrap().push(command.clone());
        if self.fail.load(Ordering::SeqCst) {
            return Err("Couldn’t confirm this action. Refresh first.".into());
        }
        let mut s = self.state.lock().unwrap();
        match command {
            #[cfg(target_os = "macos")]
            ReactiveCommand::SetVault { agent_id, entries } => {
                s.bruhs
                    .iter_mut()
                    .find(|b| b.agent_id == agent_id)
                    .unwrap()
                    .vault = entries;
            }
            ReactiveCommand::ResumeAll => {
                for b in &mut s.bruhs {
                    if b.status == BruhStatus::Paused {
                        b.status = BruhStatus::Asleep;
                    }
                }
            }
            ReactiveCommand::CreateBruh { agent, access, .. } => {
                assert_eq!(access, BruhAccess::default());
                s.bruhs.push(bruh(&agent.id, &agent.name));
                s.agents.push(agent);
            }
            ReactiveCommand::Apply {
                change: ReactiveChange::SaveAgent { agent },
            } => {
                s.bruhs
                    .iter_mut()
                    .find(|b| b.agent_id == agent.id)
                    .unwrap()
                    .name
                    .clone_from(&agent.name);
                let i = s.agents.iter().position(|a| a.id == agent.id).unwrap();
                s.agents[i] = agent;
            }
            ReactiveCommand::SetBruh {
                agent_id,
                look,
                access,
                effort,
            } => {
                let b = s.bruhs.iter_mut().find(|b| b.agent_id == agent_id).unwrap();
                b.look = look;
                b.effort = effort;
                b.access = access;
            }
            ReactiveCommand::SetComputer { agent_id, on } => {
                s.bruhs
                    .iter_mut()
                    .find(|b| b.agent_id == agent_id)
                    .unwrap()
                    .computer = on;
            }
            ReactiveCommand::DeleteRoom { id } => s.rooms.retain(|r| r.room.id != id),
            ReactiveCommand::CreateRoom { room } => s.rooms.push(RoomState {
                room,
                last_seq: 0,
                working: Vec::new(),
            }),
            ReactiveCommand::UpdateRoom { room } => {
                let i = s.rooms.iter().position(|r| r.room.id == room.id).unwrap();
                s.rooms[i].room = room;
            }
            ReactiveCommand::StopBruh { agent_id } => {
                s.bruhs
                    .iter_mut()
                    .find(|b| b.agent_id == agent_id)
                    .unwrap()
                    .status = BruhStatus::Paused
            }
            ReactiveCommand::ResumeBruh { agent_id } => {
                s.bruhs
                    .iter_mut()
                    .find(|b| b.agent_id == agent_id)
                    .unwrap()
                    .status = BruhStatus::Asleep
            }
            ReactiveCommand::DecideProposal { id, approve } => {
                assert_eq!(id, s.proposals[0].id);
                if approve {
                    s.agents[0].memory = "New memory.".into();
                }
                s.proposals.clear();
            }
            ReactiveCommand::Chat { .. }
            | ReactiveCommand::PostRoom { .. }
            | ReactiveCommand::DecideApproval { .. }
            | ReactiveCommand::AnswerOutbox { .. }
            | ReactiveCommand::StopAll => {}
            _ => panic!("unexpected synthetic service action"),
        }
        Ok(s.clone())
    }
}
fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}")
}
fn write(ui: &mut Session<Sidebar>, key: Key, text: &str) {
    assert!(ui.input(key, Input::Edit(text.to_owned())), "{key}")
}
fn finish(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    #[cfg(target_os = "macos")]
    creation::finish_grants(ui, &mut jobs);
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}
fn doc(ui: &Session<Sidebar>, key: Key) -> String {
    let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
        panic!("expected a document")
    };
    text.text()
}
fn open(state: ReactiveSnapshot, readonly: bool) -> (Session<Sidebar>, Arc<Host>) {
    let mut model = Sidebar::fixture();
    let host = Arc::new(Host::default());
    #[cfg(target_os = "macos")]
    {
        *host.listing.lock().unwrap() = Some(creation::orchard_vault());
    }
    *host.state.lock().unwrap() = state;
    model.dock.automations.host = Some(host.clone());
    if readonly {
        model.dock.library.source = Some(bruhs_os::temp::tempdir().unwrap().path().join("empty"));
    }
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    if ui.model().dock.crew.selected.is_some() {
        finish(&mut ui);
    }
    (ui, host)
}
fn select(ui: &mut Session<Sidebar>, index: u64) {
    assert!(ui.input(LIST, Input::Open(ui.model().dock.crew.first + index)));
    finish(ui);
}
fn confirm(ui: &mut Session<Sidebar>) {
    press(ui, "crew-confirm");
    assert!(!ui.input("crew-confirm", Input::Activate));
    finish(ui);
    finish(ui);
}

#[test]
fn keyboard_opens_crew_and_cancel_preserves_each_draft_and_rejects_stale_rows() {
    let (mut ui, host) = open(data(), false);
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some(LIST));
        assert!(ui.input(LIST, Input::Activate));
        finish(&mut ui);
    }
    assert_eq!(ui.take_focus(), Some(WRITE));
    let stale = ui.model().dock.crew.first;
    write(&mut ui, WRITE, "Ada draft");
    press(&mut ui, "crew-send");
    assert!(doc(&ui, "crew-review-text").contains("Ada draft"));
    assert!(ui.dismiss_dialog());
    select(&mut ui, 1);
    assert_eq!(ui.model().dock.crew.draft(), "");
    write(&mut ui, WRITE, "Sol draft");
    select(&mut ui, 0);
    assert_eq!(ui.model().dock.crew.draft(), "Ada draft");
    press(&mut ui, "crew-refresh");
    finish(&mut ui);
    finish(&mut ui);
    assert!(!ui.input(LIST, Input::Open(stale + 1)));
    assert!(host.writes.lock().unwrap().is_empty());
    press(&mut ui, "crew-send");
    confirm(&mut ui);
    assert_eq!(ui.model().dock.crew.draft(), "");
    assert!(
        matches!(&host.writes.lock().unwrap()[..],[ReactiveCommand::Chat{agent_id,message,..}] if agent_id=="ada"&&message=="Ada draft")
    );
    select(&mut ui, 1);
    assert_eq!(ui.model().dock.crew.draft(), "Sol draft");
}

#[test]
fn room_membership_lead_and_mentions_are_reviewed_at_compact_width() {
    let (mut ui, host) = open(data(), false);
    ui.resize(390., 720.);
    press(&mut ui, "crew-new-room");
    write(&mut ui, "crew-name", "Harvest");
    press(&mut ui, "crew-review");
    assert!(ui.node("crew-dialog-error").is_some());
    for i in [0, 1] {
        assert!(ui.input("crew-members", Input::Open(i)));
    }
    room::choose(&mut ui, 1);
    press(&mut ui, "crew-review");
    assert!(doc(&ui, "crew-review-text").contains("Lead\nAda"));
    confirm(&mut ui);
    assert_eq!(ui.model().dock.crew.room().unwrap().name, "Harvest");
    press(&mut ui, "crew-edit");
    room::choose(&mut ui, 2);
    press(&mut ui, "crew-review");
    confirm(&mut ui);
    assert_eq!(
        ui.model().dock.crew.room().unwrap().lead.as_deref(),
        Some("sol")
    );
    write(&mut ui, WRITE, "Harvest today.");
    press(&mut ui, "crew-send");
    assert!(doc(&ui, "crew-review-text").contains("Hand work to Sol"));
    press(&mut ui, "crew-cancel");
    write(&mut ui, WRITE, "@Ada Check the weather.");
    press(&mut ui, "crew-send");
    assert!(doc(&ui, "crew-review-text").contains("Hand work to Ada"));
    confirm(&mut ui);
    assert_eq!(host.writes.lock().unwrap().len(), 3);
    assert_eq!(ui.model().dock.crew.draft(), "");
}
#[test]
fn older_room_messages_merge_once_and_wrong_room_data_is_refused() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    assert!(!doc(&ui, "crew-transcript").contains("Orchard line 0."));
    press(&mut ui, "crew-earlier");
    finish(&mut ui);
    assert_eq!(
        doc(&ui, "crew-transcript")
            .matches("Orchard line 0.")
            .count(),
        1
    );
    assert!(ui.node("crew-earlier").is_none());
    host.wrong_room.store(true, Ordering::SeqCst);
    select(&mut ui, 2);
    assert!(ui.node("crew-error").is_some());
    assert!(!doc(&ui, "crew-transcript").contains("Orchard line"));
}
#[test]
fn stale_membership_untrusted_projects_and_failed_sends_keep_the_draft() {
    for scenario in 0..3 {
        let (mut ui, host) = open(data(), false);
        select(&mut ui, 2);
        write(&mut ui, WRITE, "@Sol Check the forecast");
        press(&mut ui, "crew-send");
        match scenario {
            0 => host.state.lock().unwrap().rooms[0].room.lead = Some("sol".into()),
            1 => host.untrusted.store(true, Ordering::SeqCst),
            _ => host.fail.store(true, Ordering::SeqCst),
        }
        press(&mut ui, "crew-confirm");
        finish(&mut ui);
        assert!(ui.node("crew-error").is_some());
        assert!(ui.node("crew-send").is_none());
        assert_eq!(
            host.writes.lock().unwrap().len(),
            usize::from(scenario == 2)
        );
        press(&mut ui, "crew-refresh");
        finish(&mut ui);
        finish(&mut ui);
        assert_eq!(ui.model().dock.crew.draft(), "@Sol Check the forecast");
    }
}
#[test]
fn proposals_present_full_text_and_warn_on_replacement_before_either_decision() {
    for approve in [false, true] {
        let (mut ui, host) = open(data(), false);
        press(&mut ui, "crew-memory");
        let detail = doc(&ui, "crew-transcript");
        for expected in [
            imports::MEMORY_CHANGED,
            imports::PROPOSED_HINT,
            "New memory.",
            "Keep this.",
        ] {
            assert!(detail.contains(expected));
        }
        press(
            &mut ui,
            if approve {
                "crew-approve"
            } else {
                "crew-decline"
            },
        );
        assert!(doc(&ui, "crew-review-text").contains("New memory."));
        assert!(host.writes.lock().unwrap().is_empty());
        confirm(&mut ui);
        assert!(
            matches!(&host.writes.lock().unwrap()[..],[ReactiveCommand::DecideProposal{id,approve: choice}] if id=="proposal"&&*choice==approve)
        );
        assert_eq!(
            ui.model().dock.crew.agent().unwrap().memory,
            if approve { "New memory." } else { "Keep this." }
        );
    }
}

#[test]
fn altered_reassigned_and_resolved_memory_proposals_never_execute() {
    for scenario in 0..5 {
        let (mut ui, host) = open(data(), false);
        press(&mut ui, "crew-memory");
        press(&mut ui, "crew-approve");
        {
            let mut s = host.state.lock().unwrap();
            match scenario {
                0 => s.proposals[0].id = "new".into(),
                1 => {
                    s.proposals[0].change = ReactiveChange::SetMemory {
                        agent_id: "ada".into(),
                        memory: "Changed.".into(),
                    }
                }
                2 => {
                    s.proposals[0].change = ReactiveChange::SetMemory {
                        agent_id: "sol".into(),
                        memory: "New memory.".into(),
                    }
                }
                3 => s.proposals[0].status = ProposalStatus::Rejected,
                _ => s.agents[0].memory = "Another edit.".into(),
            }
        }
        press(&mut ui, "crew-confirm");
        finish(&mut ui);
        assert!(host.writes.lock().unwrap().is_empty());
        assert!(ui.node("crew-error").is_some());
    }
}

#[test]
fn read_only_and_unsupported_versions_never_offer_changes() {
    for readonly in [true, false] {
        let mut s = data();
        if !readonly {
            s.protocol = 0;
        }
        let (mut ui, host) = open(s, readonly);
        assert!(ui.node(WRITE).is_none());
        for key in [
            "crew-new-room",
            "crew-new-bruh",
            "crew-stop",
            "crew-edit",
            "crew-stop-all",
        ] {
            assert!(!ui.input(key, Input::Activate));
        }
        press(&mut ui, "crew-memory");
        assert!(!ui.input("crew-approve", Input::Activate));
        assert!(host.writes.lock().unwrap().is_empty());
    }
}

#[test]
fn new_bruh_starts_without_project_access_and_identity_edits_preserve_memory() {
    let (mut ui, host) = open(
        ReactiveSnapshot {
            protocol: CREW_PROTOCOL,
            ..Default::default()
        },
        false,
    );
    press(&mut ui, "crew-new-bruh");
    finish(&mut ui);
    write(&mut ui, "crew-name", "Jun");
    write(&mut ui, "crew-job", "Check project notes.");
    press(&mut ui, "crew-review");
    assert!(doc(&ui, "crew-review-text").contains("Read only"));
    press(&mut ui, "crew-cancel");
    press(&mut ui, "crew-cancel");
    assert!(ui.node("crew-discard").is_some());
    press(&mut ui, "crew-cancel");
    press(&mut ui, "crew-review");
    confirm(&mut ui);
    assert!(host.snapshot().unwrap().agents[0].project_path.is_empty());
    host.state.lock().unwrap().agents[0].memory = "Retain this.".into();
    press(&mut ui, "crew-refresh");
    finish(&mut ui);
    finish(&mut ui);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    write(&mut ui, "crew-name", "Juniper");
    press(&mut ui, "crew-review");
    confirm(&mut ui);
    let agent = &host.snapshot().unwrap().agents[0];
    assert_eq!(agent.name, "Juniper");
    assert_eq!(agent.memory, "Retain this.");
}

#[test]
fn pause_resume_and_stop_all_require_distinct_confirmations() {
    let (mut ui, host) = open(data(), false);
    press(&mut ui, "crew-stop");
    confirm(&mut ui);
    assert!(ui.node(WRITE).is_none());
    press(&mut ui, "crew-stop");
    assert!(doc(&ui, "crew-review-text").contains("again"));
    confirm(&mut ui);
    assert!(ui.node(WRITE).is_some());
    press(&mut ui, "crew-stop-all");
    assert_eq!(host.writes.lock().unwrap().len(), 2);
    confirm(&mut ui);
    assert!(matches!(
        host.writes.lock().unwrap().last(),
        Some(ReactiveCommand::StopAll)
    ));
}
#[test]
fn requests_show_full_tool_details_and_changed_fingerprints_block_approval() {
    let mut s = data();
    let mut item:OutboxItem=serde_json::from_value(serde_json::json!({
        "id":"question","agent_id":"ada","run_id":"task","title":"Harvest","message":"Which orchard?","kind":"ask","created_at":1
    })).unwrap();
    s.outbox.push(item.clone());
    item.id = "approval".into();
    item.approval = Some(ApprovalRequest {
        tool: "Synthetic".into(),
        summary: "Summary".into(),
        fingerprint: "first".into(),
        state: ApprovalState::Waiting,
        detail: Some("Entire tool input".into()),
    });
    s.outbox.push(item);
    let (mut ui, host) = open(s, false);
    press(&mut ui, "crew-requests");
    write(&mut ui, WRITE, "East");
    press(&mut ui, "crew-approve");
    confirm(&mut ui);
    assert!(
        matches!(&host.writes.lock().unwrap()[..],[ReactiveCommand::AnswerOutbox{id,message}] if id=="question"&&message=="East")
    );
    press(&mut ui, "crew-next");
    press(&mut ui, "crew-approve");
    assert!(doc(&ui, "crew-review-text").contains("Entire tool input"));
    host.state.lock().unwrap().outbox[1]
        .approval
        .as_mut()
        .unwrap()
        .fingerprint = "different".into();
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert_eq!(host.writes.lock().unwrap().len(), 1);
}

#[test]
fn apple_bruh_access_reviews_a_single_permission_and_preserves_the_draft() {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    let (mut ui, host) = open(state, false);
    write(&mut ui, WRITE, "Draft for Ada");
    assert!(
        ui.input("crew-access", Input::Activate),
        "missing bruh access controls"
    );
    assert!(ui.node(WRITE).is_none());
    press(&mut ui, "crew-ask");
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains("Ada") && text.contains("Ask first"));
    assert_eq!(ui.take_focus(), Some("crew-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("crew-access"));
    press(&mut ui, "crew-conversation");
    assert_eq!(ui.model().dock.crew.draft(), "Draft for Ada");
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn apple_room_composer_completes_a_member_before_review_without_sending() {
    let (mut ui, host) = open(data(), false);
    select(&mut ui, 2);
    write(&mut ui, WRITE, "Please ask @So");
    let Some(node) = ui.node("crew-mentions") else {
        panic!("missing room member suggestions")
    };
    let Control::List { rows, .. } = &node.control else {
        panic!("expected member list")
    };
    assert_eq!(rows.items().len(), 1);
    let key = rows.items()[0].id;
    assert!(ui.input("crew-mentions", Input::Open(key)));
    assert_eq!(ui.model().dock.crew.draft(), "Please ask @Sol ");
    assert_eq!(ui.take_focus(), Some(WRITE));
    press(&mut ui, "crew-send");
    assert!(doc(&ui, "crew-review-text").contains("Hand work to Sol"));
    assert!(host.writes.lock().unwrap().is_empty());
}

fn claude(level: AccessLevel) -> ReactiveSnapshot {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    state.bruhs[0].access.level = level;
    state.bruhs[0].effort = Some("high".into());
    state
}

#[test]
fn access_updates_only_reviewed_fields_and_drops_delivery_on_downgrade() {
    let (mut ui, host) = open(claude(AccessLevel::ReadOnly), false);
    press(&mut ui, "crew-access");
    assert!(!ui.input("crew-computer", Input::Activate));
    assert!(!ui.input("crew-deliver", Input::Activate));
    press(&mut ui, "crew-ask");
    let Control::Button { action, .. } = &ui.node("crew-confirm").unwrap().control else {
        panic!()
    };
    let old = action.clone();
    assert!(ui.dismiss_dialog());
    press(&mut ui, "crew-full");
    ui.dispatch(old);
    assert!(ui.take_requests().is_empty());
    confirm(&mut ui);
    press(&mut ui, "crew-computer");
    assert!(doc(&ui, "crew-review-text").contains("signed-in sites"));
    confirm(&mut ui);
    for key in ["crew-send-as-me", "crew-deliver"] {
        press(&mut ui, key);
        confirm(&mut ui);
    }
    let snapshot = host.snapshot().unwrap();
    assert_eq!(
        snapshot.bruhs[0].access,
        BruhAccess {
            level: AccessLevel::Full,
            send_as_me: true,
            can_deliver: true
        }
    );
    assert!(snapshot.bruhs[0].computer);
    assert_eq!(snapshot.bruhs[1], data().bruhs[1]);
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "crew-read-only");
    assert!(doc(&ui, "crew-review-text").contains("On, inactive"));
    confirm(&mut ui);
    let snapshot = host.snapshot().unwrap();
    assert_eq!(
        snapshot.bruhs[0].access,
        BruhAccess {
            level: AccessLevel::ReadOnly,
            send_as_me: true,
            can_deliver: false
        }
    );
    assert_eq!(host.writes.lock().unwrap().len(), 5);
}

#[test]
fn computer_and_access_follow_owner_provider_protocol_and_trust_checks() {
    let mut state = claude(AccessLevel::Ask);
    state.protocol = COMPUTER_PROTOCOL - 1;
    let (mut ui, _) = open(state, false);
    press(&mut ui, "crew-access");
    assert!(!ui.input("crew-computer", Input::Activate));
    let mut state = claude(AccessLevel::ReadOnly);
    state.agents[0].model = bruhs_models::agent::AgentProvider::Codex
        .default_model()
        .unwrap()
        .into();
    let (mut ui, _) = open(state, false);
    press(&mut ui, "crew-access");
    assert!(!ui.input("crew-ask", Input::Activate));
    assert!(!ui.input("crew-computer", Input::Activate));
    let (mut ui, host) = open(claude(AccessLevel::Ask), true);
    press(&mut ui, "crew-access");
    for key in ["crew-computer", "crew-full", "crew-send-as-me"] {
        assert!(!ui.input(key, Input::Activate));
    }
    assert!(host.writes.lock().unwrap().is_empty());
    for key in ["crew-computer", "crew-full", "crew-send-as-me"] {
        for scenario in 0..4 {
            let (mut ui, host) = open(claude(AccessLevel::Ask), false);
            press(&mut ui, "crew-access");
            press(&mut ui, key);
            match scenario {
                0 => host.untrusted.store(true, Ordering::SeqCst),
                1 => host.state.lock().unwrap().bruhs[0]
                    .vault
                    .push("new-login".into()),
                2 => host.state.lock().unwrap().agents[0].project_path = "/another".into(),
                _ => host.state.lock().unwrap().protocol = 0,
            }
            press(&mut ui, "crew-confirm");
            finish(&mut ui);
            assert!(host.writes.lock().unwrap().is_empty());
            assert!(ui.node("crew-error").is_some());
        }
    }
}

#[test]
fn room_deletion_requires_a_current_idle_room_and_fresh_confirmation() {
    for scenario in 0..4 {
        let (mut ui, host) = open(data(), false);
        select(&mut ui, 2);
        write(&mut ui, WRITE, "Keep my draft");
        press(&mut ui, "crew-edit");
        press(&mut ui, "crew-delete-room");
        let summary = doc(&ui, "crew-review-text");
        assert!(summary.contains("Orchard") && summary.contains("unsent draft"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("crew-delete-room"));
        assert!(host.writes.lock().unwrap().is_empty());
        press(&mut ui, "crew-delete-room");
        match scenario {
            0 => host.state.lock().unwrap().rooms[0].last_seq += 1,
            1 => host.state.lock().unwrap().rooms[0]
                .working
                .push("sol".into()),
            2 => host.state.lock().unwrap().rooms[0].room.lead = None,
            _ => {
                confirm(&mut ui);
                assert_eq!(host.writes.lock().unwrap().len(), 1);
                assert!(host.snapshot().unwrap().rooms.is_empty());
                assert!(ui.model().dock.crew.drafts.is_empty());
                assert!(ui.model().dock.crew.bruh().is_some());
                continue;
            }
        }
        press(&mut ui, "crew-confirm");
        finish(&mut ui);
        assert!(host.writes.lock().unwrap().is_empty());
        assert_eq!(ui.model().dock.crew.draft(), "Keep my draft");
    }
}

#[test]
fn mentions_use_editor_selection_preserve_unicode_and_disambiguate_members() {
    let mut state = data();
    for a in &mut state.agents {
        a.name = "Lee".into();
    }
    for b in &mut state.bruhs {
        b.name = "Lee".into();
    }
    let (mut ui, host) = open(state, false);
    select(&mut ui, 2);
    write(&mut ui, WRITE, "hello @");
    let stale = ui.node("crew-mentions").unwrap().selected.unwrap();
    let text = "🍏 @Leplease reply";
    let pos = "🍏 @Le".len();
    assert!(
        ui.input_with_selection(WRITE, Input::Edit(text.into()), |_| Some((
            text.into(),
            pos..pos
        )))
    );
    ui.input("crew-mentions", Input::Open(stale));
    assert_eq!(ui.model().dock.crew.draft(), text);
    let Control::List { rows, .. } = &ui.node("crew-mentions").unwrap().control else {
        panic!()
    };
    let row = rows.items()[1].id;
    assert!(ui.input("crew-mentions", Input::Open(row)));
    assert_eq!(ui.model().dock.crew.draft(), "🍏 @sol please reply");
    assert_eq!(
        ui.take_editor_focus(),
        Some((WRITE, Some("🍏 @sol ".len())))
    );
    press(&mut ui, "crew-send");
    assert!(doc(&ui, "crew-review-text").contains("Hand work to Lee (@sol)"));
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn dispatch_stop_requires_crew_review_and_rejects_scope_changes() {
    let stop = Shortcut::character('.', false, false);
    let (mut ui, host) = open(data(), false);
    write(&mut ui, WRITE, "Keep this unsent");
    assert!(
        ui.shortcut(stop, Some(WRITE)),
        "Stop All did not open Crew review"
    );
    assert!(doc(&ui, "crew-review-text").contains("Ada"));
    assert!(!ui.shortcut(stop, Some("crew-confirm")));
    assert!(ui.dismiss_dialog());
    assert!(host.writes.lock().unwrap().is_empty());
    assert!(ui.shortcut(stop, Some(WRITE)));
    host.state.lock().unwrap().bruhs[0].name = "Changed".into();
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert!(host.writes.lock().unwrap().is_empty());
    let (mut ui, _) = open(data(), true);
    assert!(!ui.shortcut(stop, Some("crew-refresh")));
}

#[test]
fn dispatch_stop_from_chat_ignores_late_navigation_and_requires_an_explicit_review() {
    let host = Arc::new(Host::default());
    *host.state.lock().unwrap() = data();
    let mut model = Sidebar::fixture();
    model.dock.automations.host = Some(host.clone());
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    write(&mut ui, "draft", "Keep this chat draft");
    let stop = Shortcut::character('.', false, false);
    assert!(ui.shortcut(stop, Some("draft")));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(!ui.complete(stale));
    assert!(ui.node("task-new").is_some());
    assert!(ui.shortcut(Shortcut::character('[', false, false), Some("task-new")));
    assert!(ui.shortcut(stop, Some("draft")));
    finish(&mut ui);
    assert!(doc(&ui, "crew-review-text").contains("Sol"));
    assert_eq!(ui.take_focus(), Some("crew-cancel"));
    assert!(host.writes.lock().unwrap().is_empty());
    finish(&mut ui);
    confirm(&mut ui);
    assert!(matches!(
        host.writes.lock().unwrap().as_slice(),
        [ReactiveCommand::StopAll]
    ));
    assert!(ui.shortcut(Shortcut::character('[', false, false), Some(WRITE)));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Keep this chat draft"
    );
}

#[test]
fn crew_sidebar_names_the_local_wake_and_full_unread_count() {
    let mut state = data();
    let wake = bruhs_models::EpochMs::saturating_from_i64(1_800_000_000_000);
    state.bruhs[0].next_wake_ms = Some(wake);
    state.bruhs[0].unread = 137;
    let (ui, _) = open(state, false);
    let item = &ui.model().dock.crew.rows.items()[0];
    let date = bruhs_ui::calendar::wall_clock_from_instant(
        wake.as_millis(),
        bruhs_ui::calendar::local_offset_minutes_east,
    )
    .unwrap();
    let expected = format!(
        "Wakes {}, {}",
        date.format("%b %-d, %Y"),
        date.format(bruhs_ui::clock_format::pattern())
    );
    assert_eq!(
        item.detail.as_deref(),
        Some(expected.as_str()),
        "Crew omitted the local wake time"
    );
    assert_eq!(item.trailing.as_deref(), Some("137 unread"));
}

#[test]
fn crew_sidebar_fits_a_control_and_gap_per_entry_and_names_unread_counts() {
    let mut state = data();
    state.bruhs[0].unread = 99;
    state.bruhs[1].unread = 100;
    let (ui, _) = open(state, false);
    let rows = &ui.model().dock.crew.rows;
    assert_eq!(
        rows.cell_height_at(0),
        Some(32),
        "Crew rail still uses tall two-line rows"
    );
    assert_eq!(rows.items()[0].trailing.as_deref(), Some("99 unread"));
    assert_eq!(rows.items()[1].trailing.as_deref(), Some("100 unread"));
    assert_eq!(rows.items()[2].label.as_ref(), "Orchard");
}

#[cfg(target_os = "macos")]
#[test]
fn crew_sidebar_shortcut_focuses_the_first_priority_row_then_leaves_an_open_room_alone() {
    let mut state = data();
    state.bruhs[1].status = BruhStatus::NeedsYou;
    let (mut ui, host) = open(state, false);
    assert_eq!(
        ui.take_focus(),
        Some(LIST),
        "Crew shortcut focused the composer instead of the rail"
    );
    assert_eq!(ui.model().dock.crew.bruh().unwrap().agent_id, "sol");
    select(&mut ui, 2);
    write(&mut ui, WRITE, "Leave this unsent");
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some(WRITE)));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert!(ui.take_requests().is_empty());
    assert_eq!(ui.model().dock.crew.room().unwrap().id, "orchard");
    assert_eq!(ui.model().dock.crew.draft(), "Leave this unsent");
    assert!(host.writes.lock().unwrap().is_empty());
    let (mut empty, _) = open(
        ReactiveSnapshot {
            protocol: CREW_PROTOCOL,
            ..Default::default()
        },
        false,
    );
    assert_eq!(empty.take_focus(), Some("crew-new-bruh"));
}

#[cfg(target_os = "macos")]
#[test]
fn crew_resume_all_reviews_only_paused_members_and_rechecks_each_project_before_dispatch() {
    let mut state = data();
    state.bruhs[1].status = BruhStatus::Paused;
    let (mut ui, host) = open(state.clone(), false);
    assert!(
        ui.input("crew-resume-all", Input::Activate),
        "Crew is missing Resume all"
    );
    let detail = doc(&ui, "crew-review-text");
    assert!(detail.contains("Sol") && !detail.contains("Ada"));
    assert!(ui.dismiss_dialog());
    assert!(host.writes.lock().unwrap().is_empty());
    press(&mut ui, "crew-resume-all");
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert!(host.writes.lock().unwrap().is_empty());

    let (mut ui, host) = open(state.clone(), false);
    press(&mut ui, "crew-resume-all");
    host.state.lock().unwrap().bruhs[0].status = BruhStatus::Paused;
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert!(host.writes.lock().unwrap().is_empty());
    let (mut ui, host) = open(state, true);
    assert!(!ui.input("crew-resume-all", Input::Activate));
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_resume_all_issues_one_command_and_keeps_the_unsent_conversation() {
    let mut state = data();
    state.bruhs[1].status = BruhStatus::Paused;
    let (mut ui, host) = open(state, false);
    write(&mut ui, WRITE, "Unsaved draft");
    ui.resize(390., 720.);
    assert!(
        ui.input("crew-resume-all", Input::Activate),
        "Compact Crew is missing Resume all"
    );
    confirm(&mut ui);
    assert!(matches!(
        &host.writes.lock().unwrap()[..],
        [ReactiveCommand::ResumeAll]
    ));
    assert_eq!(ui.model().dock.crew.draft(), "Unsaved draft");
    assert!(!ui.input("crew-resume-all", Input::Activate));
}

#[cfg(target_os = "macos")]
#[test]
fn crew_and_workflows_tabs_share_the_agents_sidebar_and_keep_drafts_when_switching() {
    let (mut ui, host) = open(data(), false);
    write(&mut ui, WRITE, "Do not send");
    assert!(
        ui.input("agents-workflows", Input::Activate),
        "Crew is missing the Workflows tab"
    );
    assert!(ui.node("automation-reload").is_some());
    finish(&mut ui);
    assert!(ui.node("crew-list").is_none());
    ui.resize(390., 720.);
    press(&mut ui, "agents-crew");
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.crew.draft(), "Do not send");
    assert_eq!(ui.take_focus(), Some(LIST));
    press(&mut ui, "agents-workflows");
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "agents-crew");
    assert!(!ui.complete(stale));
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.crew.draft(), "Do not send");
    assert!(host.writes.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_mac_conversation_aligns_the_transcript_and_compact_composer_at_each_width() {
    let mut state = data();
    state.runs.clear();
    state.outbox.clear();
    let (mut ui, _) = open(state, false);
    for width in [1280., 840., 680., 390.] {
        ui.resize(width, 820.);
        let editor = ui.node(WRITE).unwrap().bounds;
        let send = ui.node("crew-send").unwrap().bounds;
        let transcript = ui.node("crew-transcript").unwrap().bounds;
        assert!(
            send.x >= editor.x + editor.width,
            "Send is on a separate line"
        );
        assert_eq!(send.y + send.height, editor.y + editor.height);
        assert_eq!(editor.height, 56.);
        assert_eq!(transcript.x, editor.x);
        assert_eq!(send.x + send.width, transcript.x + transcript.width);
        assert!(transcript.width <= 720. && transcript.height > 50.);
        assert!(ui.node("crew-message-caption").is_none());
        assert!(ui.node("crew-edit").unwrap().bounds.width >= 78.);
        assert!(ui.node("crew-memory").unwrap().bounds.width >= 95.);
        assert_eq!(doc(&ui, "crew-transcript"), "Nothing here yet. Say hi.");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn crew_mac_header_exposes_the_current_face_and_wake_without_repeating_the_name() {
    let mut state = data();
    state.bruhs[0].next_wake_ms = Some(bruhs_models::EpochMs::saturating_from_i64(
        1_800_000_000_000,
    ));
    let (ui, _) = open(state, false);
    let face = ui.node("crew-face").unwrap();
    assert_eq!(face.bounds.width, 48., "Missing full Crew portrait");
    assert_eq!(face.bounds.height, 48.);
    assert!(face.control.name().contains("Ada"));
    assert!(matches!(&face.control, Control::Label { style: Some(s), .. } if s.row_mark.is_some()));
    assert_eq!(
        ui.node("crew-status-line").unwrap().control.name(),
        ui.model().dock.crew.rows.items()[0]
            .detail
            .as_deref()
            .unwrap()
    );
    assert!(ui.node("crew-job-line").unwrap().bounds.width > 200.);
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_explains_disabled_access_without_reading_or_starting_a_browser() {
    let (mut ui, host) = open(data(), false);
    write(&mut ui, WRITE, "Preserve local text");
    assert!(
        ui.input("crew-computer-tab", Input::Activate),
        "Crew has no Computer tab"
    );
    assert!(ui
        .node("crew-computer-status")
        .unwrap()
        .control
        .name()
        .contains("Computer is off"));
    assert!(ui.node("crew-computer-open").is_none());
    assert!(ui.node("crew-computer-take").is_none());
    assert!(ui.take_requests().is_empty());
    assert!(host.writes.lock().unwrap().is_empty());
    press(&mut ui, "crew-computer-access");
    assert!(ui.node("crew-computer").is_some());
    press(&mut ui, "crew-conversation");
    assert_eq!(ui.model().dock.crew.draft(), "Preserve local text");
}

#[cfg(target_os = "macos")]
fn with_browser() -> (Session<Sidebar>, Arc<Host>) {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .expect("Claude default model")
        .into();
    state.bruhs[0].computer = true;
    state.bruhs[0].access.level = AccessLevel::Ask;
    let (mut ui, host) = open(state, false);
    host.browser.lock().unwrap().agent_id = "ada".into();
    press(&mut ui, "crew-computer-tab");
    finish(&mut ui);
    (ui, host)
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_limits_the_controls_and_polls_to_the_current_owner() {
    use bruhs_models::local_tools::ComputerRequest as Request;
    let (mut ui, host) = with_browser();
    let mut sent = Vec::new();
    for (key, command) in [
        ("crew-computer-open", Request::Open),
        ("crew-computer-take", Request::TakeControl),
        ("crew-computer-window", Request::OpenWindow),
        ("crew-computer-return", Request::HandBack),
        ("crew-computer-close", Request::Close),
    ] {
        let mut timers = ui.take_requests();
        assert_eq!(timers.len(), 1);
        let poll = timers.pop().unwrap();
        assert_eq!(
            poll.delay(),
            Some(std::time::Duration::from_millis(COMPUTER_POLL_MS))
        );
        let expired = poll.run().unwrap();
        press(&mut ui, key);
        assert!(!ui.input(key, Input::Activate));
        assert!(!ui.complete(expired));
        finish(&mut ui);
        sent.push(command);
        assert_eq!(*host.commands.lock().unwrap(), sent);
    }
    let timer = ui.take_requests().pop().unwrap();
    press(&mut ui, "crew-conversation");
    assert!(timer.run().is_none());
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_refuses_stale_grants_and_session_changes_before_contacting_the_browser() {
    for index in 0..4 {
        let (mut ui, host) = with_browser();
        ui.take_requests();
        press(&mut ui, "crew-computer-open");
        match index {
            0 => host.state.lock().unwrap().bruhs[0].computer = false,
            1 => host.untrusted.store(true, Ordering::SeqCst),
            2 => host.browser.lock().unwrap().session_id = Some("replaced".into()),
            _ => host.browser.lock().unwrap().agent_id = "sol".into(),
        }
        finish(&mut ui);
        assert!(host.commands.lock().unwrap().is_empty());
        assert!(ui.node("crew-computer-open").is_none());
        assert!(ui.node("crew-computer-refresh").is_some());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_drops_a_late_read_and_never_enables_unsupported_browsers() {
    let (mut ui, host) = with_browser();
    let poll = ui.take_requests().pop().unwrap();
    host.browser.lock().unwrap().unsupported = true;
    assert!(ui.complete(poll.run().unwrap()));
    finish(&mut ui);
    assert!(ui.node("crew-computer-open").is_none());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "crew-computer-refresh");
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    select(&mut ui, 1);
    assert!(!ui.complete(late));
    assert!(ui.node("crew-computer-status").is_none());
    assert!(host.commands.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_never_keeps_a_screen_poll_after_leaving_crew() {
    let (mut ui, _) = with_browser();
    let timer = ui.take_requests().pop().unwrap();
    press(&mut ui, "crew-chat");
    assert!(
        timer.run().is_none(),
        "Crew computer poll survived leaving the workspace"
    );
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct Feed {
    updates: Mutex<std::collections::VecDeque<crate::ScreenUpdate>>,
    inputs: Mutex<Vec<bruhs_models::local_tools::ComputerInput>>,
    acks: std::sync::atomic::AtomicUsize,
}

#[cfg(target_os = "macos")]
impl crate::ComputerFeed for Feed {
    fn next(
        &self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::ScreenUpdate> + Send + '_>> {
        let value = self.updates.lock().unwrap().pop_front();
        Box::pin(async move {
            match value {
                Some(update) => update,
                None => std::future::pending().await,
            }
        })
    }
    fn send(&self, event: bruhs_models::local_tools::ComputerInput) {
        self.inputs.lock().unwrap().push(event);
    }
    fn ack(&self) {
        self.acks.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_live_frames_scale_pointer_input_and_stop_sending_after_handback() {
    use crate::ScreenUpdate;
    use bruhs_models::local_tools::{ComputerInput as Op, Control as Driver, MouseKind};
    use peel::DrawEvent;
    let (mut ui, host) = with_browser();
    ui.take_requests();
    let feed = Arc::new(Feed::default());
    let mut state = host.browser.lock().unwrap().clone();
    state.session_id = Some("synthetic".into());
    state.control = Driver::Owner;
    state.url = Some("https://example.test".into());
    *host.browser.lock().unwrap() = state.clone();
    let mut handback = state;
    handback.control = Driver::Bruh;
    feed.updates.lock().unwrap().extend([
        ScreenUpdate::Frame(Arc::from([1u8, 2])),
        ScreenUpdate::State(handback),
        ScreenUpdate::Closed,
    ]);
    *host.feed.lock().unwrap() = Some(feed.clone());
    press(&mut ui, "crew-computer-refresh");
    finish(&mut ui);
    let requests = ui.take_requests();
    let open = requests.into_iter().find(|r| r.delay().is_none()).unwrap();
    assert!(ui.complete(open.run().unwrap()));
    ui.poll_local(|| {});
    assert_eq!(feed.acks.load(Ordering::SeqCst), 1);
    let area = ui.node("crew-computer-view").unwrap().bounds;
    assert!(area.height > 100.);
    assert!((area.width / area.height - 1.6).abs() < 0.01);
    let click = DrawEvent::Press {
        x: area.width / 2.,
        y: area.height / 2.,
        shift: false,
        pan: false,
        clicks: 1,
    };
    assert!(ui.draw_input("crew-computer-view", click.clone()));
    assert!(ui.draw_input(
        "crew-computer-view",
        DrawEvent::Release {
            x: area.width + 500.,
            y: -50.
        }
    ));
    assert!(!ui.draw_input(
        "crew-computer-view",
        DrawEvent::Key {
            key: "c".into(),
            primary: true,
            shift: false
        }
    ));
    assert!(ui.draw_input(
        "crew-computer-view",
        DrawEvent::Key {
            key: "enter".into(),
            primary: false,
            shift: false
        }
    ));
    press(&mut ui, "crew-computer-refresh");
    let read = ui.take_requests().pop().unwrap().run().unwrap();
    press(&mut ui, "crew-page-back");
    press(&mut ui, "crew-page-reload");
    write(&mut ui, "crew-computer-address", "file:///invalid");
    press(&mut ui, "crew-page-go");
    assert!(ui.node("crew-computer-live-notice").is_some());
    write(
        &mut ui,
        "crew-computer-address",
        "https://example.test/next",
    );
    press(&mut ui, "crew-page-go");
    let sent = feed.inputs.lock().unwrap().clone();
    assert_eq!(sent.len(), 7);
    assert!(matches!(
        sent[0],
        Op::Mouse {
            kind: MouseKind::Down,
            x: 640.,
            y: 400.,
            ..
        }
    ));
    assert!(matches!(sent[1],Op::Mouse{kind:MouseKind::Up,x,y:0.,..} if x == 1280.));
    assert!(matches!(&sent[6],Op::Navigate{url} if url=="https://example.test/next"));
    ui.poll_local(|| {});
    assert!(ui.node("crew-page-go").is_none());
    ui.complete(read);
    assert!(
        ui.node("crew-page-go").is_none(),
        "Late status restored owner access"
    );
    ui.draw_input("crew-computer-view", click);
    assert_eq!(*feed.inputs.lock().unwrap(), sent);
    ui.poll_local(|| {});
    assert!(ui.node("crew-computer-view").is_none());
    assert!(ui.node("crew-computer-live-notice").is_some());
    press(&mut ui, "crew-chat");
    host.feed.lock().unwrap().take();
    assert_eq!(Arc::strong_count(&feed), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_maps_macos_wheel_motion_to_page_scroll_and_clamps_extremes() {
    use crate::ScreenUpdate;
    use bruhs_models::local_tools::{ComputerInput, Control as Driver, MAX_SCROLL_PX};
    let (mut ui, host) = with_browser();
    ui.take_requests();
    let feed = Arc::new(Feed::default());
    {
        let mut state = host.browser.lock().unwrap();
        state.session_id = Some("synthetic".into());
        state.control = Driver::Owner;
    }
    feed.updates
        .lock()
        .unwrap()
        .push_back(ScreenUpdate::Frame(Arc::from([1u8, 2])));
    *host.feed.lock().unwrap() = Some(feed.clone());
    press(&mut ui, "crew-computer-refresh");
    finish(&mut ui);
    finish(&mut ui);
    ui.poll_local(|| {});
    for delta in [8., MAX_SCROLL_PX * 2.] {
        assert!(ui.draw_input(
            "crew-computer-view",
            peel::DrawEvent::Scroll {
                x: 10.,
                y: 10.,
                dx: -4.,
                dy: delta,
                zoom: false
            }
        ));
    }
    let sent = feed.inputs.lock().unwrap().clone();
    assert!(
        matches!(
            sent[0],
            ComputerInput::Wheel {
                dx: 4.,
                dy: -8.,
                ..
            }
        ),
        "Mac wheel scrolled the page in reverse"
    );
    assert!(matches!(sent[1], ComputerInput::Wheel { dx:4.,dy,.. } if dy == -MAX_SCROLL_PX));
}

#[cfg(target_os = "macos")]
#[test]
fn crew_computer_shortcuts_leave_the_live_view_and_read_paste_only_for_the_owner() {
    use crate::ScreenUpdate;
    use bruhs_models::local_tools::{ComputerInput, Control as Driver};
    let (mut ui, host) = with_browser();
    ui.take_requests();
    let feed = Arc::new(Feed::default());
    let mut state = host.browser.lock().unwrap().clone();
    state.session_id = Some("synthetic".into());
    state.control = Driver::Owner;
    *host.browser.lock().unwrap() = state.clone();
    state.control = Driver::Bruh;
    feed.updates.lock().unwrap().extend([
        ScreenUpdate::Frame(Arc::from([1u8, 2])),
        ScreenUpdate::State(state),
    ]);
    *host.feed.lock().unwrap() = Some(feed.clone());
    press(&mut ui, "crew-computer-refresh");
    finish(&mut ui);
    finish(&mut ui);
    ui.poll_local(|| {});
    let reads = Arc::new(std::sync::atomic::AtomicUsize::default());
    let count = reads.clone();
    ui.set_clipboard_reader(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Some("Orchard 🌳".into())
    });
    let view = Some("crew-computer-view");
    assert!(ui.node("crew-computer-view").is_some());
    assert!(ui.node("crew-page-go").is_some());
    assert!(
        ui.paste_command(view, |_| None),
        "Owner paste never reached the live view"
    );
    assert!(
        matches!(&feed.inputs.lock().unwrap()[0], ComputerInput::Text{text} if text == "Orchard 🌳")
    );
    assert!(ui.shortcut(
        peel::Shortcut {
            primary: false,
            alt: false,
            shift: false,
            key: peel::ShortcutKey::Function(6)
        },
        view
    ));
    assert_eq!(ui.take_focus(), Some("crew-computer-address"));
    ui.poll_local(|| {});
    assert!(!ui.paste_command(view, |_| None));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(feed.inputs.lock().unwrap().len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn crew_creation_keeps_the_current_project_private_until_a_folder_is_chosen() {
    let mut model = Sidebar::fixture();
    let thread = model.threads.get_mut(&model.current).unwrap();
    thread.project = Some(model.projects.len());
    model.projects.push(crate::projects::Project {
        name: "Orchard".into(),
        path: PROJECT.into(),
    });
    thread.reply.set_project_path(Some(PROJECT.into()));
    let host = Arc::new(Host::default());
    host.state.lock().unwrap().protocol = CREW_PROTOCOL;
    model.dock.automations.host = Some(host.clone());
    let mut ui = Session::new(model, 1200., 800.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    press(&mut ui, "crew-new-bruh");
    finish(&mut ui);
    assert!(
        ui.model()
            .dock
            .crew
            .form
            .as_ref()
            .unwrap()
            .project
            .is_empty(),
        "New bruh inherited the open project"
    );
    assert!(ui.node("crew-folder").is_some());
    write(&mut ui, "crew-name", "Jun");
    write(&mut ui, "crew-job", "Check orchard notes.");
    write(&mut ui, "crew-folder", PROJECT);
    press(&mut ui, "crew-review");
    assert!(doc(&ui, "crew-review-text").contains(PROJECT));
    assert!(host.writes.lock().unwrap().is_empty());
    confirm(&mut ui);
    assert_eq!(host.snapshot().unwrap().agents[0].project_path, PROJECT);
}

#[cfg(target_os = "macos")]
mod creation;

#[cfg(target_os = "macos")]
#[test]
fn room_members_expose_checks_and_the_lead_can_be_chosen_directly() {
    let (mut ui, host) = open(data(), false);
    press(&mut ui, "crew-new-room");
    assert!(
        ui.input("crew-members", Input::Check(1, true)),
        "Room membership has no checkbox"
    );
    assert!(!ui.input("crew-members", Input::Check(1, true)));
    press(&mut ui, "crew-lead");
    let Control::List { rows, .. } = &ui.node("crew-leads").expect("Lead picker").control else {
        panic!("expected eligible leads")
    };
    assert_eq!(rows.items().len(), 2);
    assert_eq!(&*rows.items()[1].label, "Sol");
    let id = rows.items()[1].id;
    assert!(ui.input("crew-leads", Input::Open(id)));
    assert_eq!(ui.take_focus(), Some("crew-lead"));
    assert!(ui.node("crew-lead").unwrap().control.name().contains("Sol"));
    assert!(ui.input("crew-members", Input::Check(1, false)));
    assert!(ui
        .node("crew-lead")
        .unwrap()
        .control
        .name()
        .contains(NO_LEAD));
    assert!(host.writes.lock().unwrap().is_empty());
}
