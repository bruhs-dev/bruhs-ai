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
