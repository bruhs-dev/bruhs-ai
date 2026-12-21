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

#[test]
fn crew_vault_reviews_only_shared_grants_and_preserves_the_bruhs_own_entries() {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    let (mut ui, host) = open(state, false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    let key = "crew-vault";
    let Some(node) = ui.node(key) else {
        panic!("Settings has no Vault grant controls")
    };
    let Control::List { rows, .. } = &node.control else {
        panic!("expected Vault entries")
    };
    assert_eq!(rows.items().len(), 2);
    let own = &rows.items()[0];
    assert!(own.label.contains("Orchard") && own.checked.is_none());
    let shared = &rows.items()[1];
    assert!(shared.label.contains("Deploy"));
    let (owned, grant) = (own.id, shared.id);
    assert!(!ui.input(key, Input::Check(grant, true)));
    press(&mut ui, "crew-profile-full");
    assert!(!ui.input(key, Input::Check(owned, true)));
    assert!(ui.input(key, Input::Check(grant, true)));
    press(&mut ui, "crew-review");
    let review = doc(&ui, "crew-review-text");
    assert!(review.contains("Grant") && review.contains("Deploy"));
    assert!(host.writes.lock().unwrap().is_empty());
    confirm(&mut ui);
    let saved = host.snapshot().unwrap();
    assert_eq!(saved.bruhs[0].vault, ["v1-deploy"]);
    assert!(saved.bruhs[1].vault.is_empty());
    assert_eq!(host.writes.lock().unwrap().len(), 2);
}

pub(super) fn orchard_vault() -> bruhs_models::vault::VaultListing {
    use bruhs_models::vault::{CredentialScope, VaultEntry, VaultKind, VaultListing};
    let entry = |id: &str, name: &str, scope| VaultEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        scope,
        kind: VaultKind::Value,
        state: bruhs_models::secrets::SavedCredentialState::Saved,
        attention: None,
    };
    VaultListing {
        entries: vec![
            entry("v1-deploy", "Deploy", CredentialScope::Global),
            entry(
                "v1-own",
                "Orchard",
                CredentialScope::Bruh {
                    agent_id: "ada".into(),
                },
            ),
            entry(
                "v1-other",
                "Hidden",
                CredentialScope::Bruh {
                    agent_id: "sol".into(),
                },
            ),
        ],
        ..Default::default()
    }
}

pub(super) fn vault_profile() -> (Session<Sidebar>, Arc<Host>) {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    state.bruhs[0].access.level = AccessLevel::Ask;
    let (mut ui, host) = open(state, false);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    (ui, host)
}

#[test]
fn crew_vault_rechecks_the_identity_and_scope_before_changing_grants() {
    use bruhs_models::vault::CredentialScope;
    for case in 0..5 {
        let (mut ui, host) = vault_profile();
        assert!(ui.input("crew-vault", Input::Check(1, true)));
        press(&mut ui, "crew-review");
        match case {
            0 => host.listing.lock().unwrap().as_mut().unwrap().entries[0].name = "Changed".into(),
            1 => {
                host.listing.lock().unwrap().as_mut().unwrap().entries[0].scope =
                    CredentialScope::Bruh {
                        agent_id: "sol".into(),
                    }
            }
            2 => host.state.lock().unwrap().bruhs[0]
                .vault
                .push("changed".into()),
            3 => host.untrusted.store(true, Ordering::SeqCst),
            _ => *host.listing.lock().unwrap() = None,
        }
        press(&mut ui, "crew-confirm");
        finish(&mut ui);
        assert!(host.writes.lock().unwrap().is_empty(), "stale case {case}");
        assert!(ui.model().dock.crew.refresh_needed);
    }
}

#[test]
fn crew_vault_revoke_is_reviewed_and_unavailable_permissions_discard_pending_grants() {
    let (mut ui, host) = vault_profile();
    assert!(ui.input("crew-vault", Input::Check(1, true)));
    press(&mut ui, "crew-profile-read");
    press(&mut ui, "crew-profile-ask");
    press(&mut ui, "crew-review");
    assert!(ui.node("crew-confirm").is_none());
    assert!(ui.input("crew-vault", Input::Open(1)));
    press(&mut ui, "crew-review");
    confirm(&mut ui);
    assert_eq!(host.snapshot().unwrap().bruhs[0].vault, ["v1-deploy"]);
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    assert!(ui.input("crew-vault", Input::Check(1, false)));
    press(&mut ui, "crew-review");
    assert!(doc(&ui, "crew-review-text").contains("Revoke"));
    confirm(&mut ui);
    assert!(host.snapshot().unwrap().bruhs[0].vault.is_empty());
}

#[test]
fn crew_vault_retries_without_leaking_errors_and_rejects_ambiguous_entries() {
    let mut state = data();
    state.agents[0].model = bruhs_models::agent::AgentProvider::Claude
        .default_model()
        .unwrap()
        .into();
    state.bruhs[0].access.level = AccessLevel::Ask;
    let (mut ui, host) = open(state, false);
    *host.listing.lock().unwrap() = None;
    press(&mut ui, "crew-edit");
    finish(&mut ui);
    assert!(ui.node("crew-vault").is_none());
    *host.listing.lock().unwrap() = Some(orchard_vault());
    host.listing.lock().unwrap().as_mut().unwrap().entries[1].id = "v1-deploy".into();
    press(&mut ui, "crew-vault-retry");
    finish(&mut ui);
    assert!(ui.node("crew-vault").is_none());
    *host.listing.lock().unwrap() = Some(orchard_vault());
    press(&mut ui, "crew-vault-retry");
    finish(&mut ui);
    assert!(ui.input("crew-vault", Input::Check(1, true)));
    assert!(host.writes.lock().unwrap().is_empty());
}

pub(super) fn finish_grants(ui: &mut Session<Sidebar>, jobs: &mut Vec<peel::Request<Action>>) {
    if jobs.len() > 1 && jobs.iter().any(|job| job.key() == Some(MODELS)) {
        for key in [create::vault::READ_VAULT, create::plugins::READ_APPS] {
            if let Some(i) = jobs.iter().position(|job| job.key() == Some(key)) {
                assert!(ui.complete(jobs.remove(i).run().unwrap()));
            }
        }
    }
}

#[test]
fn crew_plugins_switch_only_shared_accounts_immediately_without_committing_profile_edits() {
    let (mut ui, host) = vault_profile();
    let key = "crew-plugins";
    let Some(node) = ui.node(key) else {
        panic!("Crew Settings has no plugin and mailbox controls")
    };
    let Control::List { rows, .. } = &node.control else {
        panic!("expected plugin rows")
    };
    assert_eq!(rows.items().len(), 3);
    assert!(rows.items()[0].label.contains("GitHub"));
    assert!(rows.items()[0].checked.is_none());
    assert!(rows.items()[1].label.contains("Figma"));
    assert_eq!(rows.items()[1].checked, Some(false));
    assert!(rows.items()[2].label.contains("garden@example.test"));
    let (own, account, mailbox) = (rows.items()[0].id, rows.items()[1].id, rows.items()[2].id);
    write(&mut ui, "crew-name", "Jun");
    assert!(!ui.input(key, Input::Check(own, true)));
    assert!(ui.input(key, Input::Check(account, true)));
    assert!(!ui.input(key, Input::Check(mailbox, true)));
    finish(&mut ui);
    let state = host.snapshot().unwrap();
    assert_eq!(state.bruhs[0].apps, ["v1-figma"]);
    assert!(state.bruhs[0].mail.is_empty());
    assert_eq!(state.bruhs[0].name, "Ada");
    assert_eq!(host.writes.lock().unwrap().len(), 1);
    assert!(ui.input(key, Input::Open(mailbox)));
    finish(&mut ui);
    assert_eq!(host.snapshot().unwrap().bruhs[0].mail, ["mailbox-v1-gmail"]);
    press(&mut ui, "crew-review");
    assert!(doc(&ui, "crew-review-text").contains("Jun"));
    confirm(&mut ui);
    let saved = host.snapshot().unwrap();
    assert_eq!(saved.bruhs[0].name, "Jun");
    assert_eq!(saved.bruhs[0].apps, ["v1-figma"]);
    assert_eq!(saved.bruhs[0].mail, ["mailbox-v1-gmail"]);
    assert_eq!(host.writes.lock().unwrap().len(), 3);
}

#[test]
fn crew_plugins_switch_invalidates_a_pending_computer_review() {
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
    fresh.bruhs[0].apps.push("v1-figma".into());
    let host = Host::default();
    *host.state.lock().unwrap() = fresh.clone();
    let command = ReactiveCommand::SetComputer {
        agent_id: "ada".into(),
        on: true,
    };
    let result = service::finish_settings(&host, &before, &fresh, &expected, command);
    assert!(
        host.writes.lock().unwrap().is_empty(),
        "Computer enabled after the reviewed plugin set changed"
    );
    assert!(result.err().unwrap().contains("Earlier changes"));
}
