use super::*;
use bruhs_models::{
    crew::{create_command, BruhLook, CREW_PROTOCOL},
    reactive::{ProposalStatus, ReactiveCommand, ReactiveProposal, ReactiveSnapshot},
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Mutex,
};

#[derive(Default)]
struct Fixture {
    calls: Mutex<Vec<ReactiveCommand>>,
    crew: Mutex<ReactiveSnapshot>,
    scans: AtomicUsize,
    fail_proposal: AtomicBool,
    lost_creation_reply: AtomicBool,
}
impl MoveInHost for Fixture {
    fn scan(&self, source: ImportSource, path: Option<&str>) -> Result<AgentScan, String> {
        self.scans.fetch_add(1, Ordering::Relaxed);
        if path == Some("missing") {
            return Err("Folder missing".into());
        }
        let folder = path.unwrap_or("fixture").to_owned();
        let persona = PersonaCandidate {
            source,
            id: "first".into(),
            name: "Hazel".into(),
            folder: folder.clone(),
            instructions: "Be \u{202e}brief.".into(),
            memory: "Tea\u{200b} please.".into(),
            files: vec![PersonaFile {
                name: "SOUL.md".into(),
                use_: FileUse::Instructions,
            }],
            dropped_identity: Vec::new(),
            clipped: false,
            left_out_logs: 0,
        };
        Ok(AgentScan {
            personas: vec![
                persona.clone(),
                PersonaCandidate {
                    id: "second".into(),
                    name: "Fern".into(),
                    ..persona
                },
            ],
            looked_in: vec![folder],
        })
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        let mut state = self.crew.lock().unwrap().clone();
        state.protocol = CREW_PROTOCOL;
        Ok(state)
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        self.calls.lock().unwrap().push(command.clone());
        let mut state = self.crew.lock().unwrap();
        match command {
            ReactiveCommand::CreateBruh {
                mut agent,
                look,
                access,
                ..
            } => {
                assert!(agent.project_path.is_empty() && agent.memory.is_empty());
                assert_eq!(access, Default::default());
                agent.project_path = format!("/fixture/bruhs/{}/work", agent.id);
                state.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":agent.id,"name":agent.name,"look":look,"access":access,"status":"asleep"})).unwrap());
                state.agents.push(agent);
                if self.lost_creation_reply.swap(false, Ordering::Relaxed) {
                    return Err("Lost creation reply.".into());
                }
            }
            ReactiveCommand::Propose { change } => {
                if self.fail_proposal.load(Ordering::Relaxed) {
                    return Err("No reply".into());
                }
                state.proposals.push(ReactiveProposal {
                    id: "proposal-1".into(),
                    change,
                    status: ProposalStatus::Pending,
                    created_at: EpochMs::now(),
                });
            }
            _ => panic!("unexpected command"),
        }
        state.protocol = CREW_PROTOCOL;
        Ok(state.clone())
    }
}
pub(crate) fn install(app: &mut Sidebar) {
    app.dock.move_in.host = Some(Arc::new(Fixture::default()));
}

fn workspace(welcome: bool) -> (bruhs_os::temp::TempDir, Session<Sidebar>, Arc<Fixture>) {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut app = crate::chat::build(
        "Orchard".into(),
        None,
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    let host = Arc::new(Fixture::default());
    app.dock.library.source = Some(root.path().join("desktop.json"));
    app.dock.library.writable = true;
    app.install_imports(None, Some((host.clone(), welcome)));
    let mut ui = Session::new(app, 680., 510.);
    ui.take_requests();
    (root, ui, host)
}
fn drain(ui: &mut Session<Sidebar>) {
    for _ in 0..8 {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            return;
        }
        for job in jobs {
            if let Some(ready) = job.run() {
                ui.complete(ready);
            }
        }
    }
    panic!("move in work did not settle");
}
fn click(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
    drain(ui);
}

#[test]
fn move_in_first_launch_does_not_scan_until_chosen_and_recovers_after_an_invalid_folder() {
    let (root, mut ui, host) = workspace(true);
    assert_eq!(ui.take_focus(), Some("welcome-close"));
    assert_eq!(host.scans.load(Ordering::Relaxed), 0);
    click(&mut ui, "welcome-move-in");
    let Control::Document { text, .. } = &ui.node("move-in-preview").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Be brief."));
    assert!(ui.input(FOLDER_FIELD, Input::Edit("missing".into())));
    click(&mut ui, FOLDER_FIELD);
    assert!(ui.node("move-in-preview").is_none());
    assert!(ui
        .node("move-in-status")
        .unwrap()
        .control
        .name()
        .contains("Folder missing"));
    assert!(ui.input("move-in-choose", Input::Activate));
    let picked = ui
        .take_file_prompt()
        .unwrap()
        .finish(Ok(vec![root.path().to_owned()]))
        .unwrap();
    assert!(ui.complete(picked));
    drain(&mut ui);
    click(&mut ui, "move-in-next");
    click(&mut ui, "move-in-make");
    let form = ui.model().dock.move_in.form.as_ref().unwrap();
    assert_eq!(form.creation.as_ref().unwrap().1.draft.name, "Fern");
    click(&mut ui, "move-in-close");
    assert!(host.calls.lock().unwrap().is_empty());
    assert!(!root.path().join("desktop.json").exists());
}
#[test]
fn move_in_creates_a_read_only_bruh_then_proposes_memory_separately() {
    let (_root, mut ui, host) = workspace(true);
    click(&mut ui, "welcome-move-in");
    click(&mut ui, "move-in-hermes");
    click(&mut ui, "move-in-make");
    assert!(host.calls.lock().unwrap().is_empty());
    assert!(ui.input("move-in-name", Input::Edit(String::new())));
    click(&mut ui, "move-in-create");
    assert!(host.calls.lock().unwrap().is_empty());
    assert!(ui.input("move-in-name", Input::Edit("Fern".into())));
    assert!(ui.input("move-in-job", Input::Edit("Keep the daily log.".into())));
    assert!(ui.input("move-in-create", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("move-in-busy").is_some());
    drain(&mut ui);
    assert!(ui.node("move-in-result").is_some());
    let crew = host.snapshot().unwrap();
    assert_eq!(crew.agents.len(), 1);
    let agent = &crew.agents[0];
    assert_eq!(agent.name, "Fern");
    assert_eq!(agent.instructions, "Keep the daily log.");
    assert!(agent.memory.is_empty());
    assert_eq!(
        pending_memory_proposals(&crew, &agent.id)[0].memory,
        "Tea please."
    );
    assert_eq!(host.calls.lock().unwrap().len(), 2);
}
#[test]
fn move_in_prompt_preserves_existing_memory_and_refuses_a_stale_recipient() {
    let (_root, mut ui, host) = workspace(true);
    let draft = BruhDraft {
        name: "Fern".into(),
        instructions: "Keep notes".into(),
        model: DEFAULT_AGENT_MODEL.into(),
        effort: None,
    };
    host.change(create_command(
        "known".into(),
        &draft,
        BruhLook::default(),
        None,
    ))
    .unwrap();
    click(&mut ui, "welcome-move-in");
    click(&mut ui, "move-in-prompt");
    assert!(ui.input(ANSWER, Input::Edit("Favourite colour is green.".into())));
    click(&mut ui, "move-in-openclaw");
    click(&mut ui, "move-in-prompt");
    host.crew.lock().unwrap().agents[0].memory = "Fresh notes".into();
    click(&mut ui, "move-in-propose");
    assert!(host.snapshot().unwrap().proposals.is_empty());
    click(&mut ui, "move-in-refresh");
    assert!(ui.shortcut(
        Shortcut {
            key: peel::ShortcutKey::Enter,
            primary: true,
            shift: false,
            alt: false
        },
        Some(ANSWER)
    ));
    drain(&mut ui);
    let crew = host.snapshot().unwrap();
    let proposed = pending_memory_proposals(&crew, "known")[0].memory;
    assert!(proposed.starts_with("Fresh notes\n\n## Pasted answer, "));
    assert!(proposed.ends_with("Favourite colour is green."));
    assert_eq!(crew.agents[0].memory, "Fresh notes");
}

#[test]
fn move_in_uncertain_proposal_keeps_text_without_recreating_the_bruh() {
    let (_root, mut ui, host) = workspace(true);
    host.fail_proposal.store(true, Ordering::Relaxed);
    click(&mut ui, "welcome-move-in");
    click(&mut ui, "move-in-make");
    click(&mut ui, "move-in-create");
    assert!(ui.node("move-in-unsaved").is_some());
    assert!(ui.node("move-in-create").is_none());
    assert_eq!(host.snapshot().unwrap().agents.len(), 1);
    assert_eq!(host.calls.lock().unwrap().len(), 2);
}

#[test]
fn move_in_existing_workspace_skips_welcome_and_stale_folder_results() {
    let (_root, mut ui, host) = workspace(false);
    assert!(ui.node("welcome-title").is_none());
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Move in".into())));
    assert!(ui.input("command-query", Input::Activate));
    let old = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(READ))
        .unwrap()
        .run()
        .unwrap();
    click(&mut ui, "move-in-hermes");
    assert!(!ui.complete(old));
    let candidate = ui
        .model()
        .dock
        .move_in
        .form
        .as_ref()
        .unwrap()
        .selected()
        .unwrap();
    assert_eq!(candidate.source, ImportSource::Hermes);
    assert!(host.calls.lock().unwrap().is_empty());
}

#[test]
fn move_in_welcome_can_be_reopened_from_about_without_changing_the_current_thread() {
    let mut app = Sidebar::fixture();
    app.dock.about = Some(settings::About {
        version: "1.2.3",
        load: || unreachable!(),
        open: Arc::new(|_| unreachable!()),
    });
    let current = app.current.clone();
    let mut ui = Session::new(app, 1140., 740.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-about", Input::Activate));
    assert!(ui.input("about-open-welcome", Input::Activate));
    assert!(ui.node("welcome-title").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("about-open-welcome"));
    assert!(ui.node("about-version").is_some());
    assert_eq!(ui.model().current, current);
}

#[test]
fn move_in_retries_after_a_lost_reply_without_creating_a_second_bruh() {
    let (_root, mut ui, host) = workspace(true);
    host.lost_creation_reply.store(true, Ordering::Relaxed);
    click(&mut ui, "welcome-move-in");
    click(&mut ui, "move-in-make");
    click(&mut ui, "move-in-create");
    assert!(ui.node("move-in-status").is_some());
    assert_eq!(host.calls.lock().unwrap().len(), 1);
    click(&mut ui, "move-in-refresh");
    click(&mut ui, "move-in-create");
    assert!(ui.node("move-in-result").is_some());
    assert_eq!(host.calls.lock().unwrap().len(), 2);
    let crew = host.snapshot().unwrap();
    assert_eq!(crew.agents.len(), 1);
    assert!(crew.agents[0].memory.is_empty());
    assert_eq!(pending_memory_proposals(&crew, &crew.agents[0].id).len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn move_in_welcome_keeps_setup_actions_reachable_at_short_heights() {
    let mut app = crate::chat::build(
        "Orchard".into(),
        Some("/fixture/Orchard".into()),
        "codex/fixture".into(),
        Box::new(|_| unreachable!()),
    );
    let root = bruhs_os::temp::tempdir().unwrap();
    app.dock.library.source = Some(root.path().join("desktop.json"));
    app.dock.library.writable = true;
    app.dock.phone.available = true;
    app.install_imports(None, Some((Arc::new(Fixture::default()), true)));
    let mut ui = Session::with_scroll_areas(app, 430., 240.);
    assert!(ui.node("welcome-close").is_some());
    assert!(
        ui.scroll_areas()
            .iter()
            .any(|area| area.key == "welcome-actions"),
        "short welcome window has no scrollable setup actions"
    );
    for key in [
        "welcome-open-project",
        "welcome-open-phone",
        "welcome-move-in",
        "welcome-close",
    ] {
        let node = ui.node(key).expect(key);
        assert!(node.bounds.height >= 28., "{key}");
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[cfg(target_os = "macos")]
#[test]
fn move_in_chooses_named_personas_and_rejects_delayed_choices_after_another_scan() {
    let (_root, mut ui, host) = workspace(true);
    click(&mut ui, "welcome-move-in");
    let list = "move-in-personas";
    let node = ui
        .node(list)
        .expect("Move in needs a direct list of detected personas");
    let Control::List { rows, activate, .. } = &node.control else {
        panic!("missing persona list")
    };
    assert_eq!(rows.items().len(), 2);
    let hazel = &rows.items()[0];
    let fern = &rows.items()[1];
    assert_eq!(hazel.label.as_ref(), "Hazel");
    assert_eq!(fern.label.as_ref(), "Fern");
    assert!(fern.detail.as_deref().is_some_and(|path| !path.is_empty()));
    assert_eq!(node.selected, Some(hazel.id));
    let delayed = activate(fern.id);
    let fern_id = fern.id;
    assert!(ui.input(list, Input::Down));
    assert!(ui.input(list, Input::Activate));
    let preview = |ui: &Session<Sidebar>| {
        let Control::Document { text, .. } = &ui.node("move-in-preview").expect("preview").control
        else {
            panic!("expected review")
        };
        text.text()
    };
    assert!(preview(&ui).starts_with("Fern\n"));
    assert_eq!(ui.node(list).unwrap().selected, Some(fern_id));
    click(&mut ui, "move-in-hermes");
    assert!(preview(&ui).starts_with("Hazel\n"));
    ui.dispatch(delayed.clone());
    assert!(preview(&ui).starts_with("Hazel\n"));
    click(&mut ui, "move-in-openclaw");
    assert!(preview(&ui).starts_with("Fern\n"));
    assert_eq!(ui.node(list).unwrap().selected, Some(fern_id));
    click(&mut ui, "move-in-look");
    assert!(!ui.input(list, Input::Open(fern_id)));
    ui.dispatch(delayed);
    assert!(preview(&ui).starts_with("Hazel\n"));
    click(&mut ui, "move-in-next");
    assert!(preview(&ui).starts_with("Fern\n"));
    assert!(ui.input(list, Input::Up));
    assert!(ui.input(list, Input::Activate));
    click(&mut ui, "move-in-make");
    let form = ui.model().dock.move_in.form.as_ref().unwrap();
    assert_eq!(form.creation.as_ref().unwrap().1.draft.name, "Hazel");
    assert!(host.calls.lock().unwrap().is_empty());
}
