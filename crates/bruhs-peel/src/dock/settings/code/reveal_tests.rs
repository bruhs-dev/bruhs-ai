use super::*;
use crate::chat::placement::settings as worktree;
use crate::chat::{RuntimeCheck, RuntimeHost};
use bruhs_models::agent::AgentProvider;
use peel::{Control, Input, Session, Shortcut};

struct Host;

impl CodeHost for Host {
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

struct Runtimes;

impl RuntimeHost for Runtimes {
    fn disabled(&self) -> std::io::Result<std::collections::HashSet<AgentProvider>> {
        Ok(Default::default())
    }

    fn set_enabled(&self, _: AgentProvider, _: bool) -> std::io::Result<()> {
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        Vec::new()
    }
}

fn window() -> Session<Sidebar> {
    window_with(Sidebar::fixture())
}

fn window_with(mut model: Sidebar) -> Session<Sidebar> {
    model.dock.code.host = Some(Arc::new(Host));
    model.dock.runtimes.host = Some(Arc::new(Runtimes));
    let mut ui = Session::new(model, 1280., 1400.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui
}

fn hits(ui: &mut Session<Sidebar>, query: &str) -> Vec<(u64, String)> {
    assert!(ui.input("settings-search", Input::Edit(query.into())));
    let Some(node) = ui.node("settings-results") else {
        return Vec::new();
    };
    let Control::List { rows, .. } = &node.control else {
        panic!("expected search results")
    };
    rows.items()
        .iter()
        .map(|item| (item.id, item.label.to_string()))
        .collect()
}

fn open(ui: &mut Session<Sidebar>, query: &str, title: &str) {
    let found = hits(ui, query);
    let id = found
        .iter()
        .find(|(_, label)| label == title)
        .unwrap_or_else(|| panic!("{title} in {found:?}"))
        .0;
    assert!(ui.input("settings-results", Input::Open(id)));
    for request in ui.take_requests() {
        if request.delay().is_none() {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

#[test]
fn searching_an_advanced_worktree_row_opens_its_section_and_focuses_it() {
    let mut ui = window();
    open(&mut ui, "submodules", "Submodules");
    assert_eq!(ui.node("dock-title").unwrap().control.name(), "Worktrees");
    assert_eq!(ui.take_focus(), Some(worktree::SUBMODULES));
    assert!(
        ui.node(worktree::KEEP_WHEN).is_none(),
        "cleanup stays folded"
    );
    let mut ui = window();
    open(
        &mut ui,
        "unique commits",
        "Remove worktrees with no unique commits",
    );
    assert_eq!(ui.take_focus(), Some(worktree::UNCHANGED));
    assert!(ui.node(worktree::KEEP_WHEN).is_some());
    assert!(
        ui.node(worktree::SUBMODULES).is_none(),
        "creation stays folded"
    );
    let mut ui = window();
    open(&mut ui, "prevent cleanup", "Files that prevent cleanup");
    assert_eq!(ui.take_focus(), Some(worktree::KEEP_WHEN));
    let mut ui = window();
    open(&mut ui, "settles", "Cleanup after a thread settles");
    assert_eq!(ui.take_focus(), Some("settings-cleanup-settled"));
}

#[test]
fn searching_advanced_source_and_provider_rows_expands_them() {
    let mut ui = window();
    open(
        &mut ui,
        "pull request templates",
        "Use the repository template for pull request drafts",
    );
    assert_eq!(
        ui.node("dock-title").unwrap().control.name(),
        "Source control"
    );
    assert_eq!(ui.take_focus(), Some(TEMPLATES));
    assert!(ui.node(TEMPLATES).is_some());
    let mut ui = window();
    open(
        &mut ui,
        "health check interval",
        "Provider health check interval (seconds)",
    );
    assert_eq!(ui.node("dock-title").unwrap().control.name(), "Providers");
    assert_eq!(ui.take_focus(), Some("provider-health-interval"));
    assert!(ui.node("provider-health-interval").is_some());
}

#[test]
fn roles_are_found_only_where_the_role_editor_can_show() {
    let mut ui = window();
    assert!(
        hits(&mut ui, "role presets")
            .iter()
            .all(|(_, label)| label != "Roles"),
        "a window without live threads has no role book"
    );
}

#[test]
fn searching_a_cleanup_row_from_an_inheriting_project_scope_shows_the_environment_rules() {
    let mut model = Sidebar::fixture();
    model.dock.code.worktree_page.scope = "/work/app".into();
    let mut ui = window_with(model);
    open(
        &mut ui,
        "unique commits",
        "Remove worktrees with no unique commits",
    );
    assert_eq!(ui.take_focus(), Some(worktree::UNCHANGED));
    assert!(ui.node(worktree::UNCHANGED).is_some());
    assert!(ui.model().dock.code.worktree_page.scope.is_empty());
    let mut model = Sidebar::fixture();
    model.dock.code.worktree_page.scope = "/work/app".into();
    let mut ui = window_with(model);
    open(&mut ui, "submodules", "Submodules");
    assert_eq!(ui.take_focus(), Some(worktree::SUBMODULES));
    assert_eq!(ui.model().dock.code.worktree_page.scope, "/work/app");
}
