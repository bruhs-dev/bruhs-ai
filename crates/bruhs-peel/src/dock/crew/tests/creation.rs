use super::*;
use bruhs_models::roles::Role;

fn new_form() -> (Session<Sidebar>, Arc<Host>) {
    let mut model = crate::chat::build(
        "Orchard".into(),
        Some(PROJECT.into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    let host = Arc::new(Host::default());
    host.state.lock().unwrap().protocol = CREW_PROTOCOL;
    model.dock.automations.host = Some(host.clone());
    let preset = service::models(host.as_ref(), "new", "").unwrap().remove(0);
    model.live.as_mut().unwrap().roles.book.roles.push(Role {
        id: "scout".into(),
        name: "Scout".into(),
        instructions: "Review the orchard notes.".into(),
        model: Some(preset),
        effort: Some("high".into()),
        access: Some(bruhs_models::agent::PermissionMode::Plan),
        ..Role::default()
    });
    let mut ui = Session::with_scroll_areas(model, 680., 420.);
    ui.take_requests();
    assert!(ui.shortcut(Shortcut::character('b', true, false), Some("draft")));
    finish(&mut ui);
    press(&mut ui, "crew-new-bruh");
    finish(&mut ui);
    (ui, host)
}

#[test]
fn crew_creation_role_and_face_are_reviewed_before_saving_without_role_permissions() {
    let (mut ui, host) = new_form();
    press(&mut ui, "crew-role");
    assert_eq!(ui.take_focus(), Some("crew-role-list"));
    assert!(ui.input("crew-role-list", Input::Open(1)));
    assert_eq!(ui.take_focus(), Some("crew-role"));
    assert!(ui.node("crew-role-list").is_none());
    press(&mut ui, "crew-look-right");
    press(&mut ui, "crew-color-2");
    press(&mut ui, "crew-mouth-3");
    press(&mut ui, "crew-review");
    assert!(host.writes.lock().unwrap().is_empty());
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains("Scout") && text.contains("Review the orchard notes."));
    assert!(text.contains("Effort · high") && text.contains("Private folder"));
    confirm(&mut ui);
    let commands = host.writes.lock().unwrap().clone();
    let [ReactiveCommand::CreateBruh {
        agent,
        effort,
        look,
        access,
    }] = commands.as_slice()
    else {
        panic!("expected one creation")
    };
    assert!(agent.project_path.is_empty());
    assert_eq!(effort.as_deref(), Some("high"));
    assert_eq!(access, &BruhAccess::default());
    assert_eq!(look.look, Look::Right);
    assert_eq!(look.face, BruhColor::ALL[2]);
    assert_eq!(look.mouth, MouthColor::ALL[3]);
}

#[test]
fn crew_creation_none_preserves_job_and_drops_role_effort_and_rechecks_folder_trust() {
    let (mut ui, host) = new_form();
    press(&mut ui, "crew-role");
    assert!(ui.input("crew-role-list", Input::Open(1)));
    write(&mut ui, "crew-job", "Retain my edits.");
    press(&mut ui, "crew-role");
    assert!(ui.input("crew-role-list", Input::Open(0)));
    write(&mut ui, "crew-folder", "relative");
    press(&mut ui, "crew-review");
    assert!(ui.node("crew-dialog-error").is_some());
    write(&mut ui, "crew-folder", PROJECT);
    press(&mut ui, "crew-review");
    let text = doc(&ui, "crew-review-text");
    assert!(
        text.contains("Scout") && text.contains("Retain my edits.") && !text.contains("Effort")
    );
    host.untrusted.store(true, Ordering::SeqCst);
    press(&mut ui, "crew-confirm");
    finish(&mut ui);
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn crew_settings_review_saves_identity_effort_and_face_without_changing_access() {
    let (mut ui, host) = open(data(), false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    assert!(
        ui.node("crew-color-2").is_some(),
        "Settings has no face editor"
    );
    assert!(ui.node("crew-folder").is_none() && ui.node("crew-role").is_none());
    write(&mut ui, "crew-name", "Adaline");
    press(&mut ui, "crew-color-2");
    press(&mut ui, "crew-effort");
    assert!(ui.input("crew-effort-list", Input::Open(3)));
    press(&mut ui, "crew-review");
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains("Adaline") && text.contains("high"));
    assert!(text.contains(BruhColor::ALL[2].label()));
    assert!(host.writes.lock().unwrap().is_empty());
    press(&mut ui, "crew-cancel");
    press(&mut ui, "crew-review");
    confirm(&mut ui);
    let snapshot = host.snapshot().unwrap();
    assert_eq!(snapshot.agents[0].name, "Adaline");
    assert_eq!(snapshot.agents[0].memory, "Keep this.");
    assert_eq!(snapshot.bruhs[0].look.face, BruhColor::ALL[2]);
    assert_eq!(snapshot.bruhs[0].effort.as_deref(), Some("high"));
    assert_eq!(snapshot.bruhs[0].access, data().bruhs[0].access);
    assert!(matches!(
        host.writes.lock().unwrap().as_slice(),
        [
            ReactiveCommand::Apply {
                change: ReactiveChange::SaveAgent { .. }
            },
            ReactiveCommand::SetBruh { .. }
        ]
    ));
}

#[test]
fn crew_settings_look_only_writes_once_and_rejects_stale_reviews() {
    for stale in [false, true] {
        let (mut ui, host) = open(data(), false);
        press(&mut ui, "crew-edit");
        finish(&mut ui);
        press(&mut ui, "crew-look-right");
        press(&mut ui, "crew-review");
        if stale {
            host.state.lock().unwrap().bruhs[0].access.level = AccessLevel::Ask;
        }
        press(&mut ui, "crew-confirm");
        finish(&mut ui);
        let snapshot = host.snapshot().unwrap();
        if stale {
            assert!(host.writes.lock().unwrap().is_empty());
            assert_eq!(snapshot.bruhs[0].access.level, AccessLevel::Ask);
            assert!(ui.model().dock.crew.refresh_needed);
        } else {
            assert!(matches!(
                host.writes.lock().unwrap().as_slice(),
                [ReactiveCommand::SetBruh { .. }]
            ));
            assert_eq!(snapshot.bruhs[0].look.look, Look::Right);
            assert_eq!(snapshot.bruhs[0].access, data().bruhs[0].access);
        }
        assert_eq!(snapshot.agents, data().agents);
    }
}

#[test]
fn crew_settings_rechecks_the_review_after_identity_saved_before_overwriting_a_face() {
    let before = data();
    let mut saved = before.clone();
    saved.agents[0].name = "Adaline".to_owned();
    saved.bruhs[0].name = "Adaline".to_owned();
    let mut next = current_settings(&before, "ada").unwrap();
    next.look.look = Look::Right;
    let command = settings_commands(&before.agents[0], &before.bruhs[0], &next).remove(0);
    for after_response in [false, true] {
        let host = Host::default();
        let mut changed = saved.clone();
        changed.bruhs[0].look.look = Look::Left;
        *host.state.lock().unwrap() = changed.clone();
        let fresh = if after_response { &saved } else { &changed };
        let result = service::finish_settings(
            &host,
            &before,
            fresh,
            &current_settings(&saved, "ada").unwrap(),
            command.clone(),
        );
        assert!(result.err().unwrap().contains("identity was saved"));
        assert!(host.writes.lock().unwrap().is_empty());
        assert_eq!(host.snapshot().unwrap().bruhs[0].look.look, Look::Left);
    }
}

#[test]
fn crew_model_menu_uses_the_selected_row_and_clears_effort_only_on_model_change() {
    let mut state = data();
    state.bruhs[0].effort = Some("high".to_string());
    let (mut ui, host) = open(state, false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    let form = ui.model().dock.crew.form.as_ref().unwrap();
    let same = form.choices.iter().position(|v| v == &form.model).unwrap();
    let next = (same + 1) % form.choices.len();
    let other = form.choices[next].clone();
    press(&mut ui, "crew-model");
    assert!(
        ui.node("crew-model-list").is_some(),
        "Model button advanced without showing choices"
    );
    assert!(ui.input("crew-model-list", Input::Open(same as u64)));
    assert_eq!(
        ui.model()
            .dock
            .crew
            .form
            .as_ref()
            .unwrap()
            .profile
            .as_ref()
            .unwrap()
            .effort
            .as_deref(),
        Some("high")
    );
    press(&mut ui, "crew-model");
    assert!(ui.input("crew-model-list", Input::Open(next as u64)));
    press(&mut ui, "crew-review");
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains(&other) && text.contains("Effort · Default"));
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn crew_welcome_actions_respect_room_requirements_and_reopen_the_private_draft_form() {
    for readonly in [false, true] {
        let (mut ui, host) = open(
            ReactiveSnapshot {
                protocol: CREW_PROTOCOL,
                ..Default::default()
            },
            readonly,
        );
        let action = ui
            .node("crew-welcome-bruh")
            .expect("Crew has no main New bruh action");
        assert!(action.bounds.width >= 85. && action.bounds.height >= 30.);
        assert!(ui.node("crew-welcome-room").is_some());
        assert!(!ui.input("crew-welcome-room", Input::Activate));
        assert_eq!(ui.input("crew-welcome-bruh", Input::Activate), !readonly);
        assert_eq!(ui.node("crew-folder").is_some(), !readonly);
        if !readonly {
            finish(&mut ui);
            press(&mut ui, "crew-cancel");
            assert_eq!(ui.take_focus(), Some("crew-new-bruh"));
            press(&mut ui, "crew-new-bruh");
            assert!(ui.node("crew-folder").is_some());
        }
        assert!(host.writes.lock().unwrap().is_empty());
    }
}

#[test]
fn crew_settings_remain_in_the_bruh_page_and_review_access_with_the_identity() {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    let (mut ui, host) = open(state, false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    assert!(
        ui.dialog_bounds().is_none(),
        "Settings replaced the Crew page with a modal"
    );
    assert!(ui.node("crew-name-heading").is_some());
    assert!(ui.node("crew-edit").is_some());
    assert!(ui.node("crew-write").is_none());
    assert!(!ui.input("crew-profile-deliver", Input::Activate));
    write(&mut ui, "crew-name", "Jun");
    press(&mut ui, "crew-profile-full");
    press(&mut ui, "crew-profile-deliver");
    press(&mut ui, "crew-profile-computer");
    press(&mut ui, "crew-review");
    assert!(ui.dialog_bounds().is_some());
    let text = doc(&ui, "crew-review-text");
    assert!(text.contains("Jun") && text.contains("Full access"));
    assert!(text.contains("Computer") && text.contains("Deliver"));
    assert!(host.writes.lock().unwrap().is_empty());
    confirm(&mut ui);
    let saved = host.snapshot().unwrap();
    assert_eq!(saved.agents[0].name, "Jun");
    assert!(saved.bruhs[0].access.can_deliver && saved.bruhs[0].computer);
    assert_eq!(saved.bruhs[0].access.level, AccessLevel::Full);
    assert_eq!(host.writes.lock().unwrap().len(), 3);
}

#[test]
fn crew_profile_escape_closes_the_menu_then_protects_changes_across_navigation() {
    let (mut ui, host) = open(data(), false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    press(&mut ui, "crew-effort");
    assert!(ui.input("crew-effort-list", Input::Cancel));
    assert!(ui.node("crew-effort-list").is_none());
    assert!(ui.node("crew-name").is_some());
    write(&mut ui, "crew-name", "A draft");
    press(&mut ui, "crew-chat");
    assert!(ui.node("crew-discard").is_some());
    press(&mut ui, "crew-cancel");
    assert_eq!(
        ui.model().dock.crew.form.as_ref().unwrap().fields.name,
        "A draft"
    );
    press(&mut ui, "crew-memory");
    press(&mut ui, "crew-discard");
    assert!(ui.model().dock.crew.form.is_none());
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn crew_computer_requires_the_reviewed_grants_when_saving_the_identity() {
    let mut before = data();
    before.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    before.bruhs[0].access.level = AccessLevel::Ask;
    let mut fresh = before.clone();
    fresh.agents[0].name = "Jun".to_owned();
    fresh.bruhs[0].name = "Jun".to_owned();
    let expected = current_settings(&fresh, "ada").unwrap();
    assert_eq!(expected.access.level, AccessLevel::Ask);
    fresh.bruhs[0].access.level = AccessLevel::Full;
    let host = Host::default();
    *host.state.lock().unwrap() = fresh.clone();
    let command = ReactiveCommand::SetComputer {
        agent_id: "ada".into(),
        on: true,
    };
    let result = service::finish_settings(&host, &before, &fresh, &expected, command);
    assert!(
        host.writes.lock().unwrap().is_empty(),
        "Computer enabled with higher access than reviewed"
    );
    assert!(result.err().unwrap().contains("Earlier changes"));
}
