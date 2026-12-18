use super::{
    folder_choice, role_draft, CreateBruhHost, ReactiveAutomations, ReactiveBruhCreated, Scope,
    DEFAULT_AGENT_MODEL, NO_ROLE,
};
use crate::theme;
use bruhs_models::crew::{AccessLevel, BruhAccess, BruhDraft, CREW_PROTOCOL};
use bruhs_models::imports::{
    persona_lines, prefill_from_persona, FileUse, PersonaCandidate, PersonaFile, MEMORY_WAITS,
};
use bruhs_models::logic::portable::ImportSource;
use bruhs_models::reactive::{ReactiveChange, ReactiveCommand};
use bruhs_models::roles::ResolvedRole;
use gpui::{AppContext as _, Entity, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn role(id: &str, model: Option<&str>) -> ResolvedRole {
    ResolvedRole {
        id: id.into(),
        name: format!("Role {id}"),
        use_for: String::new(),
        model: model.map(str::to_string),
        effort: Some("high".into()),
        access: None,
        instructions: format!("Do {id} work."),
    }
}

#[test]
fn a_blank_folder_lets_the_server_make_one() {
    assert_eq!(folder_choice("  "), None);
    assert_eq!(folder_choice(""), None);
    assert_eq!(
        folder_choice("  /Users/me/work \n"),
        Some("/Users/me/work".into())
    );
}

#[test]
fn a_role_copies_its_job_model_and_effort_or_the_default_model() {
    let roles = [role("a", Some("gpt-5.1-codex")), role("b", None)];
    assert_eq!(
        role_draft(&roles, "a"),
        Some(BruhDraft {
            name: "Role a".into(),
            instructions: "Do a work.".into(),
            model: "gpt-5.1-codex".into(),
            effort: Some("high".into()),
        })
    );
    assert_eq!(
        role_draft(&roles, "b").map(|draft| draft.model),
        Some(DEFAULT_AGENT_MODEL.to_string())
    );
    assert_eq!(role_draft(&roles, NO_ROLE), None);
}

fn open_panel(
    cx: &mut gpui::TestAppContext,
) -> (
    Entity<ReactiveAutomations>,
    &mut VisualTestContext,
    Rc<RefCell<Vec<ReactiveBruhCreated>>>,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        let host = cx.new(|_| CreateBruhHost(panel));
        bruhs_ui::Root::new(host, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    let created = Rc::new(RefCell::new(Vec::new()));
    let seen = created.clone();
    cx.update(|_, cx| {
        cx.subscribe(&panel, move |_, event: &ReactiveBruhCreated, _| {
            seen.borrow_mut().push(event.clone());
        })
        .detach();
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.show_crew_for_test(Vec::new(), CREW_PROTOCOL, cx);
        panel.open_create_bruh(vec![role("a", Some("gpt-5.1-codex"))], window, cx);
    });
    (panel, cx, created)
}

fn created_id(panel: &ReactiveAutomations) -> String {
    match panel.sent_for_test().last() {
        Some(ReactiveCommand::CreateBruh { agent, .. }) => agent.id.clone(),
        other => panic!("expected CreateBruh, got {other:?}"),
    }
}

#[gpui::test]
fn enter_in_the_name_creates_and_the_answer_opens_the_bruh(cx: &mut gpui::TestAppContext) {
    let (panel, cx, created) = open_panel(cx);
    panel.update_in(cx, |panel, window, cx| {
        let name = panel.create.as_ref().unwrap().name.clone();
        name.update(cx, |input, cx| input.set_value("Ada", window, cx));
        // What the field emits for Enter. (The test platform would then
        // type the newline into a one-line field, which a real one never
        // receives.)
        name.update(cx, |_, cx| {
            cx.emit(bruhs_ui::input::InputEvent::PressEnter {
                secondary: false,
                shift: false,
            });
        });
    });
    cx.run_until_parked();
    let id = panel.update(cx, |panel, _| {
        assert_eq!(panel.sent_for_test().len(), 1, "one CreateBruh");
        created_id(panel)
    });
    panel.update(cx, |panel, cx| panel.created_bruh(id.clone(), cx));
    cx.run_until_parked();
    assert_eq!(
        created.borrow().as_slice(),
        [ReactiveBruhCreated { agent_id: id }]
    );
    panel.update(cx, |panel, _| assert!(!panel.create_bruh_open()));
}

#[gpui::test]
fn a_nameless_bruh_is_never_sent(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    panel.update(cx, |panel, cx| {
        panel.submit_create_bruh(cx);
        assert!(panel.sent_for_test().is_empty());
        assert_eq!(
            panel.create.as_ref().unwrap().invalid.as_deref(),
            Some("Give the bruh a name.")
        );
    });
}

#[gpui::test]
fn cancel_while_pending_never_opens_the_bruh_later(cx: &mut gpui::TestAppContext) {
    let (panel, cx, created) = open_panel(cx);
    panel.update_in(cx, |panel, window, cx| {
        let name = panel.create.as_ref().unwrap().name.clone();
        name.update(cx, |input, cx| input.set_value("Ada", window, cx));
        panel.submit_create_bruh(cx);
        assert!(panel.create_bruh_disabled(), "one bruh at a time");
        let id = created_id(panel);
        panel.close_create_bruh(cx);
        panel.created_bruh(id, cx);
    });
    cx.run_until_parked();
    assert!(created.borrow().is_empty());
}

#[gpui::test]
fn a_role_fills_name_job_model_and_effort(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.choose_role("a", window, cx);
        let create = panel.create.as_ref().unwrap();
        assert_eq!(create.name.read(cx).value().as_ref(), "Role a");
        assert_eq!(create.job.read(cx).value().as_ref(), "Do a work.");
        assert_eq!(create.model, "gpt-5.1-codex");
        assert_eq!(create.effort.as_deref(), Some("high"));
        panel.choose_role(NO_ROLE, window, cx);
        let create = panel.create.as_ref().unwrap();
        assert_eq!(create.model, DEFAULT_AGENT_MODEL);
        assert_eq!(create.effort, None);
    });
}

fn persona(memory: &str) -> PersonaCandidate {
    PersonaCandidate {
        id: "p1".into(),
        source: ImportSource::OpenClaw,
        folder: "/home/example/clawd".into(),
        name: "Pinch".into(),
        instructions: "## SOUL.md\n\nBe kind.".into(),
        memory: memory.into(),
        files: vec![PersonaFile {
            name: "SOUL.md".into(),
            use_: FileUse::Instructions,
        }],
        clipped: false,
        dropped_identity: Vec::new(),
        left_out_logs: 0,
    }
}

/// Open the dialog from `persona`, as **Make this bruh** does.
fn open_from(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
    persona: &PersonaCandidate,
) {
    panel.update_in(cx, |panel, window, cx| {
        panel.open_create_bruh_from_import(
            vec![role("a", Some("gpt-5.1-codex"))],
            prefill_from_persona(persona),
            window,
            cx,
        );
    });
    cx.run_until_parked();
}

fn drawn(cx: &mut VisualTestContext, selector: String) -> bool {
    cx.debug_bounds(Box::leak(selector.into_boxed_str()))
        .is_some()
}

#[gpui::test]
fn a_persona_prefills_the_create_dialog(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    let persona = persona("## Memory: USER.md\n\nLikes tea.");
    open_from(&panel, cx, &persona);
    panel.update(cx, |panel, cx| {
        let create = panel.create.as_ref().unwrap();
        assert_eq!(create.name.read(cx).value().as_ref(), "Pinch");
        assert_eq!(create.job.read(cx).value().as_ref(), persona.instructions);
        assert_eq!(create.model, DEFAULT_AGENT_MODEL);
        assert_eq!(create.effort, None);
        assert_eq!(create.role, NO_ROLE, "the role picker stays at None");
    });
    let lines = persona_lines(&persona);
    assert!(lines.iter().any(|line| line == MEMORY_WAITS), "{lines:?}");
    for line in &lines {
        assert!(
            drawn(cx, format!("desktop-create-bruh-line:{line}")),
            "{line}"
        );
    }
    // A blank opening shows no persona lines.
    panel.update_in(cx, |panel, window, cx| {
        panel.open_create_bruh(Vec::new(), window, cx);
    });
    cx.run_until_parked();
    assert!(!drawn(cx, "desktop-create-bruh-prefill".into()));
}

fn submit_as(panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext) -> String {
    panel.update(cx, |panel, cx| {
        panel.submit_create_bruh(cx);
        created_id(panel)
    })
}

fn propose(id: &str, memory: &str) -> ReactiveCommand {
    ReactiveCommand::Propose {
        change: ReactiveChange::SetMemory {
            agent_id: id.into(),
            memory: memory.into(),
        },
    }
}

#[gpui::test]
fn create_sends_memory_only_as_a_proposal(cx: &mut gpui::TestAppContext) {
    let (panel, cx, created) = open_panel(cx);
    open_from(&panel, cx, &persona("Likes tea."));
    let id = submit_as(&panel, cx);
    panel.update(cx, |panel, _| {
        // The bruh is made exactly as any other: Read only, memory
        // empty, and with no folder the server makes a private one.
        match panel.sent_for_test() {
            [ReactiveCommand::CreateBruh { agent, access, .. }] => {
                assert_eq!(agent.memory, "");
                assert_eq!(agent.project_path, "");
                assert_eq!(access.level, AccessLevel::ReadOnly);
                assert_eq!(*access, BruhAccess::default());
            }
            other => panic!("{other:?}"),
        }
    });
    // The fake service answers the create, with a command on its way:
    // the proposal waits for it, scoped to the new bruh, never dropped.
    panel.update(cx, |panel, cx| {
        panel.set_busy_for_test(true);
        panel.created_bruh(id.clone(), cx);
        let waiting: Vec<_> = panel.queued.iter().cloned().collect();
        assert_eq!(
            waiting,
            [(propose(&id, "Likes tea."), Scope::Agent(id.clone()))]
        );
        panel.answer_queue_for_test(cx);
        let proposals = panel
            .sent_for_test()
            .iter()
            .filter(|command| matches!(command, ReactiveCommand::Propose { .. }))
            .count();
        assert_eq!(proposals, 1, "exactly one proposal");
        assert_eq!(
            panel.sent_for_test().last(),
            Some(&propose(&id, "Likes tea."))
        );
        // Once only.
        panel.created_bruh(id.clone(), cx);
        assert_eq!(panel.sent_for_test().len(), 2);
    });
    cx.run_until_parked();
    assert_eq!(created.borrow().len(), 1, "the new bruh opens");
}

#[gpui::test]
fn a_persona_without_memory_proposes_nothing(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    open_from(&panel, cx, &persona("  "));
    let id = submit_as(&panel, cx);
    panel.update(cx, |panel, cx| {
        panel.created_bruh(id, cx);
        assert_eq!(panel.sent_for_test().len(), 1, "only the create");
    });
}

#[gpui::test]
fn escape_during_create_still_sends_the_proposal(cx: &mut gpui::TestAppContext) {
    let (panel, cx, created) = open_panel(cx);
    open_from(&panel, cx, &persona("Likes tea."));
    let id = submit_as(&panel, cx);
    panel.update(cx, |panel, cx| {
        panel.close_create_bruh(cx);
        assert!(!panel.create_bruh_open());
        panel.created_bruh(id.clone(), cx);
        assert_eq!(
            panel.sent_for_test().last(),
            Some(&propose(&id, "Likes tea."))
        );
    });
    cx.run_until_parked();
    assert!(created.borrow().is_empty(), "a closed dialog opens nothing");
}

#[gpui::test]
fn a_refused_create_sends_no_proposal(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    open_from(&panel, cx, &persona("Likes tea."));
    let id = submit_as(&panel, cx);
    panel.update(cx, |panel, cx| {
        panel.command_failed(Scope::CreateBruh, "No.".into());
        assert!(panel.create_bruh_open(), "the dialog stays with its reason");
        // Even if that id turned up later, nothing follows.
        panel.created_bruh(id, cx);
        assert_eq!(panel.sent_for_test().len(), 1);
    });
}

#[gpui::test]
fn an_older_service_keeps_create_off(cx: &mut gpui::TestAppContext) {
    let (panel, cx, _) = open_panel(cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.show_crew_for_test(Vec::new(), 0, cx);
        let name = panel.create.as_ref().unwrap().name.clone();
        name.update(cx, |input, cx| input.set_value("Ada", window, cx));
        assert!(panel.create_bruh_disabled());
        panel.submit_create_bruh(cx);
        assert!(panel.sent_for_test().is_empty());
    });
}
