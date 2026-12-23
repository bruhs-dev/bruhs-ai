use super::*;
use crate::chat::{RuntimeCheck, RuntimeHost};
use crate::dock::settings::roles as role;
use peel::Shortcut;

struct Runtimes;

impl RuntimeHost for Runtimes {
    fn disabled(
        &self,
    ) -> std::io::Result<std::collections::HashSet<bruhs_models::agent::AgentProvider>> {
        Ok(Default::default())
    }

    fn set_enabled(&self, _: bruhs_models::agent::AgentProvider, _: bool) -> std::io::Result<()> {
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        Vec::new()
    }
}

fn providers(book: RoleBook) -> Session<Sidebar> {
    let (mut model, _log) = test_model(None);
    model.dock.runtimes.host = Some(Arc::new(Runtimes));
    model.live.as_mut().unwrap().roles.book = book;
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-providers", Input::Activate));
    ui
}

fn book(ui: &Session<Sidebar>) -> RoleBook {
    ui.model().live.as_ref().unwrap().roles.book.clone()
}

fn spoken(ui: &Session<Sidebar>, key: &str) -> String {
    let node = ui.node(key).unwrap_or_else(|| panic!("{key} is shown"));
    node.control
        .accessibility_label()
        .unwrap_or_else(|| node.control.name())
        .to_owned()
}

fn value(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!("{key} is a field")
    };
    value.clone()
}

fn choose(ui: &mut Session<Sidebar>, pick: &str, label: &str) {
    assert!(ui.input(pick, Input::Activate));
    assert_eq!(ui.take_focus(), Some(role::OPTIONS));
    let Control::List { rows, .. } = &ui.node(role::OPTIONS).unwrap().control else {
        panic!("expected the role options")
    };
    let id = rows
        .items()
        .iter()
        .find(|item| &*item.label == label)
        .unwrap_or_else(|| panic!("{label} is offered"))
        .id;
    assert!(ui.input(role::OPTIONS, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(pick));
    assert!(ui.node(role::OPTIONS).is_none());
}

fn labels(ui: &mut Session<Sidebar>, pick: &str) -> Vec<String> {
    assert!(ui.input(pick, Input::Activate));
    let Control::List { rows, .. } = &ui.node(role::OPTIONS).unwrap().control else {
        panic!("expected the role options")
    };
    let labels = rows
        .items()
        .iter()
        .map(|item| item.label.to_string())
        .collect();
    assert!(ui.dismiss_dialog(), "Escape closes the list, not Settings");
    assert_eq!(ui.take_focus(), Some(pick));
    labels
}

#[test]
fn providers_lists_roles_after_the_runtimes_and_new_role_opens_its_name() {
    let mut ui = providers(RoleBook::default());
    assert_eq!(
        ui.node("settings-row-roles").unwrap().control.name(),
        "Roles"
    );
    assert!(ui.node(role::ROLE).is_none(), "no role to choose yet");
    let refresh = ui.node("providers-refresh").map(|node| node.bounds);
    let roles = ui.node("settings-row-roles").unwrap().bounds;
    if let Some(refresh) = refresh {
        assert!(roles.y > refresh.y);
    }
    assert!(ui.input(role::NEW, Input::Activate));
    assert_eq!(ui.take_focus(), Some(role::NAME));
    let saved = book(&ui);
    assert_eq!(saved.roles.len(), 1);
    assert_eq!(saved.roles[0].name, "New role");
    assert_eq!(value(&ui, role::NAME), "New role");
    assert_eq!(spoken(&ui, role::ROLE), "Role to edit, New role");
    assert_eq!(spoken(&ui, role::MODEL), "Role model, The sender's model");
    assert_eq!(spoken(&ui, role::EFFORT), "Role effort, Your default");
    assert_eq!(spoken(&ui, role::ACCESS), "Role access, Your access mode");
    assert_eq!(
        spoken(&ui, role::PROJECT),
        "Project that overrides this role, No project"
    );
    assert!(ui.node(role::PROJECT_MODEL).is_none());
    let name = ui.node(role::NAME).unwrap().bounds;
    let delete = ui.node(role::DELETE).unwrap().bounds;
    assert!(delete.y > name.y);
    let label = ui.node("settings-role-access-label").unwrap().bounds;
    let access = ui.node(role::ACCESS).unwrap().bounds;
    assert!(label.width >= 240., "the access label is not cut short");
    assert!(label.x + label.width <= access.x);
    for key in [role::MODEL, role::EFFORT] {
        let bounds = ui.node(key).unwrap().bounds;
        assert_eq!((bounds.x, bounds.width), (access.x, access.width), "{key}");
    }
    for key in [role::NAME, role::USE_FOR] {
        let bounds = ui.node(key).unwrap().bounds;
        let edge = bounds.x + bounds.width - (access.x + access.width);
        assert!(edge.abs() <= 1., "{key} ends with the menus");
        assert_eq!(bounds.width, 320., "{key}");
    }
}

#[test]
fn role_fields_write_the_book_and_keep_what_is_typed() {
    let mut ui = providers(RoleBook {
        roles: vec![writer(), reviewer()],
        by_project: Default::default(),
    });
    assert_eq!(spoken(&ui, role::ROLE), "Role to edit, Choose a role");
    assert_eq!(
        labels(&mut ui, role::ROLE),
        ["Choose a role", "Writer", "Reviewer"]
    );
    choose(&mut ui, role::ROLE, "Reviewer");
    assert_eq!(value(&ui, role::NAME), "Reviewer");
    assert!(ui.input(role::NAME, Input::Edit("Critic ".into())));
    assert_eq!(
        value(&ui, role::NAME),
        "Critic ",
        "the field keeps the space"
    );
    assert_eq!(book(&ui).roles[1].name, "Critic");
    assert!(ui.input(role::USE_FOR, Input::Edit("Reviews diffs".into())));
    assert!(ui.input(role::INSTRUCTIONS, Input::Edit("Be blunt.".into())));
    choose(&mut ui, role::MODEL, "Claude Opus 4.8");
    choose(&mut ui, role::EFFORT, "max");
    choose(&mut ui, role::ACCESS, "Plan");
    let critic = book(&ui).roles[1].clone();
    assert_eq!(critic.use_for, "Reviews diffs");
    assert_eq!(critic.instructions, "Be blunt.");
    assert!(critic.model.is_some());
    assert_eq!(critic.effort.as_deref(), Some("max"));
    assert_eq!(critic.access, Some(PermissionMode::Plan));
    assert_eq!(spoken(&ui, role::ACCESS), "Role access, Plan");
    assert_eq!(
        labels(&mut ui, role::ACCESS),
        ["Your access mode", "Plan", "Default", "Accept edits"]
    );
    choose(&mut ui, role::ACCESS, "Your access mode");
    assert_eq!(book(&ui).roles[1].access, None);
    choose(&mut ui, role::ROLE, "Writer");
    assert_eq!(
        value(&ui, role::NAME),
        "Writer",
        "drafts stay with their role"
    );
}

#[test]
fn a_project_override_changes_only_that_project_and_delete_drops_it() {
    let (mut model, _log) = test_model(None);
    model.dock.runtimes.host = Some(Arc::new(Runtimes));
    model.live.as_mut().unwrap().roles.book = RoleBook {
        roles: vec![writer()],
        by_project: Default::default(),
    };
    let mut ui = Session::new(model, 1280., 900.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    send(&mut ui, "Hello");
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-providers", Input::Activate));
    choose(&mut ui, role::ROLE, "Writer");
    assert_eq!(labels(&mut ui, role::PROJECT), ["No project", "Example"]);
    choose(&mut ui, role::PROJECT, "Example");
    assert_eq!(
        spoken(&ui, role::PROJECT_MODEL),
        "Role model in this project, Same as the role"
    );
    choose(&mut ui, role::PROJECT_EFFORT, "low");
    assert!(ui.input(
        role::PROJECT_INSTRUCTIONS,
        Input::Edit("Site voice.".into())
    ));
    let saved = book(&ui);
    let change = saved.override_for("Example", "role-writer").unwrap();
    assert_eq!(change.effort.as_deref(), Some("low"));
    assert_eq!(change.instructions.as_deref(), Some("Site voice."));
    assert_eq!(saved.roles[0].effort.as_deref(), Some("high"));
    choose(&mut ui, role::PROJECT_EFFORT, "Same as the role");
    assert!(ui.input(role::PROJECT_INSTRUCTIONS, Input::Edit(String::new())));
    assert!(book(&ui).by_project.is_empty());
    choose(&mut ui, role::PROJECT, "No project");
    assert!(ui.node(role::PROJECT_MODEL).is_none());
    assert!(ui.input(role::DELETE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(role::NEW));
    assert!(book(&ui).roles.is_empty());
    assert!(ui.node(role::NAME).is_none() && ui.node(role::ROLE).is_none());
}

#[test]
fn new_role_stops_at_the_limit() {
    let roles = (0..bruhs_models::roles::MAX_ROLES)
        .map(|index| Role {
            id: format!("role-{index}"),
            name: format!("Role {index}"),
            ..Role::default()
        })
        .collect();
    let mut ui = providers(RoleBook {
        roles,
        by_project: Default::default(),
    });
    assert!(matches!(
        ui.node(role::NEW).unwrap().control,
        Control::Button { enabled: false, .. }
    ));
    ui.dispatch(role::change(role::Change::New));
    assert_eq!(book(&ui).roles.len(), bruhs_models::roles::MAX_ROLES);
}

#[test]
fn settings_search_finds_roles_and_opens_the_editor_on_providers() {
    let (mut model, _log) = test_model(None);
    model.dock.runtimes.host = Some(Arc::new(Runtimes));
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-search", Input::Edit("role presets".into())));
    let Control::List { rows, .. } = &ui.node("settings-results").unwrap().control else {
        panic!("expected search results")
    };
    let id = rows
        .items()
        .iter()
        .find(|item| &*item.label == "Roles")
        .expect("Roles is found")
        .id;
    assert!(ui.input("settings-results", Input::Open(id)));
    assert_eq!(ui.node("dock-title").unwrap().control.name(), "Providers");
    assert_eq!(ui.take_focus(), Some(role::NEW));
}

#[cfg(target_os = "macos")]
#[test]
fn compact_roles_put_new_role_below_the_title_with_its_whole_label() {
    let mut ui = providers(RoleBook::default());
    ui.resize(650., 820.);
    let title = ui.node("settings-row-roles").unwrap().bounds;
    let new = ui.node(role::NEW).unwrap().bounds;
    assert!(new.y >= title.y + title.height);
    assert!(new.x + new.width <= 650.);
    let needed = bruhs_ui::controls::Controls::small_width("New role", false);
    assert!(new.width >= f64::from(needed));
}
