use super::*;
use crate::chat::placement::settings as worktree;
use crate::chat::placement::ProjectDefaults;
use crate::chat::CodeHost;
use bruhs_models::coordination::worktree::CleanupMode;
use bruhs_models::delivery::{DeliveryPreferences, SetDeliveryPreference};
use bruhs_models::logic::run_place::{branch_naming::Mode, WorktreeSubmodules};
use peel::{Control, Shortcut};

struct Code;

impl CodeHost for Code {
    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        Err("unused".into())
    }

    fn set_delivery(&self, _: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        Err("unused".into())
    }

    fn worktree_folder(&self) -> Result<PathBuf, String> {
        Ok("/data/worktrees".into())
    }

    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String> {
        Ok(folder.into())
    }

    fn background_paused(&self) -> bool {
        false
    }

    fn fetch_checkout(&self, _: &Path) -> Result<bool, String> {
        Ok(false)
    }

    fn fast_forward_checkout(&self, _: &Path) -> Result<bool, String> {
        Ok(false)
    }
}

fn worktrees() -> Session<Sidebar> {
    let (mut model, _log, _calls) = model(None, Ok(()));
    model.dock.code.host = Some(Arc::new(Code));
    let mut ui = Session::new(model, 1280., 1600.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-worktrees", Input::Activate));
    for request in ui.take_requests() {
        if request.delay().is_none() {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    ui
}

fn pick(ui: &mut Session<Sidebar>, key: &str, label: &str) {
    assert!(ui.input(key, Input::Activate));
    assert_eq!(ui.take_focus(), Some(worktree::OPTIONS));
    let Control::List { rows, .. } = &ui.node(worktree::OPTIONS).unwrap().control else {
        panic!("expected worktree options")
    };
    let id = rows
        .items()
        .iter()
        .find(|item| &*item.label == label)
        .unwrap_or_else(|| panic!("{label} is offered"))
        .id;
    assert!(ui.input(worktree::OPTIONS, Input::Open(id)));
    assert_eq!(ui.take_focus(), Some(key));
}

fn spoken(ui: &Session<Sidebar>, key: &str) -> String {
    let node = ui.node(key).unwrap_or_else(|| panic!("{key} is shown"));
    node.control
        .accessibility_label()
        .unwrap_or_else(|| node.control.name())
        .to_owned()
}

fn project(ui: &Session<Sidebar>) -> ProjectDefaults {
    ui.model()
        .live
        .as_ref()
        .unwrap()
        .places
        .projects
        .get(ROOT)
        .cloned()
        .unwrap_or_default()
}

fn environment(ui: &Session<Sidebar>) -> crate::chat::placement::Settings {
    ui.model().dock.code.worktrees.clone()
}

#[test]
fn apply_settings_to_a_project_hides_the_folder_and_overrides_only_that_project() {
    let mut ui = worktrees();
    assert_eq!(
        spoken(&ui, worktree::SCOPE),
        "Apply settings to, This environment"
    );
    assert!(ui.node("settings-browse-worktree-location").is_some());
    assert!(ui.node(worktree::CLEANUP_MODE).is_none());
    pick(&mut ui, worktree::SCOPE, "App");
    assert_eq!(spoken(&ui, worktree::SCOPE), "Apply settings to, App");
    assert!(ui.node("settings-browse-worktree-location").is_none());
    assert!(ui.node(worktree::RESET_REMOTE).is_none());
    assert!(ui.input(worktree::REMOTE, Input::Activate));
    assert_eq!(project(&ui).start_from_remote, Some(true));
    assert!(!environment(&ui).prefs.start_from_remote);
    assert_eq!(
        spoken(&ui, worktree::RESET_REMOTE),
        "Reset Start from remote"
    );
    assert!(ui.input(worktree::RESET_REMOTE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(worktree::REMOTE));
    assert_eq!(project(&ui).start_from_remote, None);
    pick(&mut ui, worktree::NAMING, "Thread ID");
    assert_eq!(project(&ui).branch_mode, Some(Mode::ThreadId));
    assert_ne!(environment(&ui).naming.mode, Mode::ThreadId);
    assert_eq!(
        spoken(&ui, worktree::RESET_MODE),
        "Use the environment’s branch naming mode"
    );
    assert!(ui.input(worktree::CREATION_ADVANCED, Input::Activate));
    pick(&mut ui, worktree::SUBMODULES, "Top level only");
    assert_eq!(project(&ui).submodules, Some(WorktreeSubmodules::TopLevel));
    assert_eq!(
        spoken(&ui, worktree::RESET_SUBMODULES),
        "Reset Submodules to the inherited value"
    );
    assert_ne!(
        environment(&ui).prefs.submodules,
        WorktreeSubmodules::TopLevel
    );
    pick(&mut ui, worktree::SCOPE, "This environment");
    assert!(ui.node("settings-browse-worktree-location").is_some());
    assert_ne!(
        spoken(&ui, worktree::SUBMODULES),
        "Submodules, Top level only"
    );
}

#[test]
fn project_cleanup_rules_inherit_turn_off_or_copy_the_environment_rules() {
    let mut ui = worktrees();
    assert!(ui.input(worktree::DELETED, Input::Activate));
    assert!(environment(&ui).cleanup_deleted);
    pick(&mut ui, worktree::SCOPE, "App");
    assert_eq!(
        spoken(&ui, worktree::CLEANUP_MODE),
        "Project cleanup rules, Inherit"
    );
    assert!(ui.node(worktree::DELETED).is_none(), "inherited rules hide");
    assert_eq!(
        ui.node("settings-row-worktree-cleanup-mode-detail")
            .unwrap()
            .control
            .name(),
        "Changes to the environment’s cleanup rules also apply here."
    );
    pick(&mut ui, worktree::CLEANUP_MODE, "Off");
    assert_eq!(project(&ui).cleanup_mode, Some(CleanupMode::Off));
    assert_eq!(project(&ui).cleanup_deleted_worktrees, None);
    pick(&mut ui, worktree::CLEANUP_MODE, "Custom");
    let custom = project(&ui);
    assert_eq!(custom.cleanup_mode, Some(CleanupMode::Custom));
    assert_eq!(custom.cleanup_deleted_worktrees, Some(false));
    assert!(custom.worktree_retention.is_some());
    assert!(ui.input(worktree::DELETED, Input::Activate));
    assert_eq!(project(&ui).cleanup_deleted_worktrees, Some(true));
    assert!(ui.input(worktree::MERGED, Input::Activate));
    assert_eq!(
        project(&ui).worktree_retention.map(|r| r.merged),
        Some(true)
    );
    assert!(!environment(&ui).retention.merged);
    pick(&mut ui, worktree::CLEANUP_MODE, "Inherit");
    let inherited = project(&ui);
    assert_eq!(inherited.cleanup_mode, None);
    assert_eq!(inherited.worktree_retention, None);
    assert_eq!(inherited.cleanup_deleted_worktrees, None);
}

#[test]
fn project_worktree_overrides_reach_the_desktop_project_defaults() {
    let mut ui = worktrees();
    pick(&mut ui, worktree::SCOPE, "App");
    assert!(ui.input(worktree::REMOTE, Input::Activate));
    pick(&mut ui, worktree::CLEANUP_MODE, "Off");
    let saved = crate::chat::placement::Saved::capture(ui.model());
    let mut root = serde_json::Map::new();
    saved.write_root(&mut root);
    let defaults = &root["project_defaults"][ROOT];
    assert_eq!(defaults["start_from_remote"], true);
    assert_eq!(defaults["cleanup_mode"], "off");
    assert_eq!(defaults["submodules"], serde_json::Value::Null);
    assert_eq!(defaults["branch_mode"], serde_json::Value::Null);
}

#[test]
fn changing_the_scope_saves_typed_branch_rules_to_the_scope_they_were_typed_for() {
    let mut ui = worktrees();
    pick(&mut ui, worktree::SCOPE, "App");
    pick(&mut ui, worktree::NAMING, "Custom instructions");
    assert!(ui.input(worktree::RULES, Input::Edit(" ticket first ".into())));
    pick(&mut ui, worktree::SCOPE, "This environment");
    assert_eq!(
        project(&ui).branch_instructions.as_deref(),
        Some("ticket first")
    );
    assert_eq!(environment(&ui).naming.instructions, "");
    for request in ui.take_requests() {
        if let Some(done) = request.run() {
            ui.complete(done);
        }
    }
    assert_eq!(environment(&ui).naming.instructions, "");
}
