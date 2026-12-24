use super::*;
use crate::chat::placement::settings::{self as worktree, Days};
use bruhs_models::coordination::worktree::KeepWhen;
use bruhs_models::logic::run_place::{branch_naming::Mode, WorktreeSubmodules};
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

fn open() -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(Arc::new(Host));
    let mut ui = Session::new(model, 1280., 1400.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(WORKTREES_LINK, Input::Activate));
    for request in ui.take_requests() {
        if let Some(done) = request.run() {
            ui.complete(done);
        }
    }
    ui
}

fn spoken(ui: &Session<Sidebar>, key: &str) -> String {
    let node = ui.node(key).unwrap_or_else(|| panic!("{key} is shown"));
    node.control
        .accessibility_label()
        .unwrap_or_else(|| node.control.name())
        .to_owned()
}

fn field(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!("{key} is a field")
    };
    value.clone()
}

fn shown(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).unwrap().control.name().to_owned()
}

fn settings(ui: &Session<Sidebar>) -> crate::chat::placement::Settings {
    ui.model().dock.code.worktrees.clone()
}

#[test]
fn the_worktrees_page_shows_gpui_defaults_in_order() {
    let ui = open();
    assert_eq!(spoken(&ui, worktree::REMOTE), "Start from remote, off");
    assert_eq!(
        spoken(&ui, worktree::CREATION_ADVANCED),
        "Advanced creation settings, collapsed"
    );
    assert!(ui.node(worktree::SUBMODULES).is_none());
    assert_eq!(
        spoken(&ui, worktree::NAMING),
        "Branch naming, Static prefix"
    );
    assert_eq!(field(&ui, worktree::PREFIX), "bruhs");
    assert!(ui.node(worktree::RESET_PREFIX).is_none());
    assert_eq!(
        spoken(&ui, worktree::DELETED),
        "Clean up after thread deletion, off"
    );
    assert_eq!(
        shown(&ui, "settings-row-cleanup-deleted-detail"),
        "Remove the deleted thread’s unused worktree or scratch folder. Keep the Git branch."
    );
    assert_eq!(
        spoken(&ui, worktree::MERGED),
        "Remove worktrees after their pull request merges, off"
    );
    let [inactive, input, ..] = Days::Inactive.keys();
    assert_eq!(spoken(&ui, inactive), "Cleanup after inactivity, off");
    assert!(ui.node(input).is_none());
    assert_eq!(
        spoken(&ui, worktree::CLEANUP_ADVANCED),
        "Advanced cleanup settings, collapsed"
    );
    let order: Vec<f64> = [
        "settings-worktree-folder-title",
        "settings-row-worktree-remote",
        worktree::CREATION_ADVANCED,
        "settings-worktree-branches",
        "settings-row-branch-naming",
        "settings-row-branch-prefix",
        "settings-worktree-cleanup",
        "settings-row-cleanup-deleted",
        "settings-row-cleanup-merged",
        "settings-row-cleanup-inactive",
        worktree::CLEANUP_ADVANCED,
    ]
    .iter()
    .map(|key| ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds.y)
    .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
}

#[test]
fn creation_switches_and_submodules_change_the_settings() {
    let mut ui = open();
    assert!(ui.input(worktree::REMOTE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(worktree::REMOTE));
    assert!(settings(&ui).prefs.start_from_remote);
    assert_eq!(spoken(&ui, worktree::REMOTE), "Start from remote, on");
    assert!(ui.input(worktree::CREATION_ADVANCED, Input::Activate));
    assert_eq!(
        spoken(&ui, worktree::CREATION_ADVANCED),
        "Advanced creation settings, expanded"
    );
    assert_eq!(spoken(&ui, worktree::SUBMODULES), "Submodules, None");
    assert!(ui.input(worktree::SUBMODULES, Input::Activate));
    assert_eq!(ui.take_focus(), Some(worktree::OPTIONS));
    assert!(ui.dismiss_dialog(), "Escape closes the list, not Settings");
    assert_eq!(ui.take_focus(), Some(worktree::SUBMODULES));
    assert!(ui.node(worktree::OPTIONS).is_none());
    assert!(ui.input(worktree::SUBMODULES, Input::Activate));
    assert!(ui.input(worktree::OPTIONS, Input::Open(1)));
    assert_eq!(ui.take_focus(), Some(worktree::SUBMODULES));
    assert_eq!(settings(&ui).prefs.submodules, WorktreeSubmodules::TopLevel);
    assert_eq!(
        spoken(&ui, worktree::SUBMODULES),
        "Submodules, Top level only"
    );
}

#[test]
fn branch_naming_modes_show_their_fields_and_reset_to_the_built_in() {
    let mut ui = open();
    assert!(ui.input(worktree::PREFIX, Input::Edit("  team/  ".into())));
    assert_eq!(
        settings(&ui).naming.prefix,
        "bruhs",
        "edits wait for commit"
    );
    assert!(ui.input(worktree::PREFIX, Input::Activate));
    assert_eq!(settings(&ui).naming.prefix, "team/");
    assert_eq!(field(&ui, worktree::PREFIX), "team/");
    assert_eq!(
        spoken(&ui, worktree::RESET_PREFIX),
        "Restore the built-in branch prefix"
    );
    assert!(ui.input(worktree::RESET_PREFIX, Input::Activate));
    assert_eq!(settings(&ui).naming.prefix, "bruhs");
    assert_eq!(ui.take_focus(), Some(worktree::PREFIX));
    assert!(ui.node(worktree::RESET_PREFIX).is_none());

    assert!(ui.input(worktree::NAMING, Input::Activate));
    assert!(ui.input(worktree::OPTIONS, Input::Open(1)));
    assert_eq!(settings(&ui).naming.mode, Mode::Semantic);
    assert_eq!(
        shown(&ui, "settings-row-branch-naming-detail"),
        "The model chooses a prefix such as feat/, fix/ or refactor/."
    );
    assert!(ui.node(worktree::PREFIX).is_none());
    assert_eq!(
        spoken(&ui, worktree::RESET_MODE),
        "Restore the built-in branch naming mode"
    );

    assert!(ui.input(worktree::NAMING, Input::Activate));
    assert!(ui.input(worktree::OPTIONS, Input::Open(2)));
    assert_eq!(settings(&ui).naming.mode, Mode::Custom);
    assert!(ui.input(worktree::RULES, Input::Edit(" key first ".into())));
    let timer = ui
        .take_requests()
        .into_iter()
        .find(|request| request.key() == Some("settings-branch-instructions-timer"))
        .expect("rules save after a pause");
    assert!(ui.complete(timer.run().unwrap()));
    assert_eq!(settings(&ui).naming.instructions, "key first");
    assert!(ui.input(worktree::RESET_RULES, Input::Activate));
    assert_eq!(settings(&ui).naming.instructions, "");

    assert!(ui.input(worktree::RESET_MODE, Input::Activate));
    assert_eq!(settings(&ui).naming.mode, Mode::Static);
    assert_eq!(ui.take_focus(), Some(worktree::NAMING));
}

#[test]
fn cleanup_days_follow_the_desktop_stepper_rules() {
    let mut ui = open();
    let [inactive, input, decrease, increase] = Days::Inactive.keys();
    assert!(ui.input(inactive, Input::Activate));
    assert_eq!(ui.take_focus(), Some(input));
    assert_eq!(field(&ui, input), "8");
    assert_eq!(spoken(&ui, input), "Cleanup after inactivity in days");
    assert_eq!(
        settings(&ui).retention.inactive_days,
        None,
        "the value saves when confirmed"
    );
    assert!(ui.input(input, Input::Activate));
    assert_eq!(settings(&ui).retention.inactive_days, Some(8));
    assert_eq!(spoken(&ui, inactive), "Cleanup after inactivity, on");
    assert_eq!(spoken(&ui, decrease), "Decrease Cleanup after inactivity");
    assert!(ui.input(increase, Input::Activate));
    assert_eq!(settings(&ui).retention.inactive_days, Some(9));
    assert!(ui.input(input, Input::Edit("0".into())));
    assert!(ui.input(input, Input::Activate));
    assert_eq!(
        settings(&ui).retention.inactive_days,
        Some(1),
        "inactivity is at least a day"
    );
    assert!(ui.input(input, Input::Edit("99999".into())));
    assert!(ui.input(input, Input::Activate));
    assert_eq!(settings(&ui).retention.inactive_days, Some(3650));
    assert!(ui.input(inactive, Input::Activate));
    assert_eq!(settings(&ui).retention.inactive_days, None);
    assert!(ui.node(input).is_none());

    assert!(ui.input(worktree::CLEANUP_ADVANCED, Input::Activate));
    let [settled, settled_input, settled_down, _] = Days::Settled.keys();
    assert!(ui.input(settled, Input::Activate));
    assert!(ui.input(settled_input, Input::Edit("0".into())));
    assert!(ui.input(settled_input, Input::Activate));
    assert_eq!(settings(&ui).retention.settled_days, Some(0));
    assert!(ui.input(settled_down, Input::Activate));
    assert_eq!(
        settings(&ui).retention.settled_days,
        Some(0),
        "never below 0"
    );
}

#[test]
fn cleanup_switches_and_kept_files_change_the_settings() {
    let mut ui = open();
    assert!(ui.input(worktree::DELETED, Input::Activate));
    assert!(settings(&ui).cleanup_deleted);
    assert!(ui.input(worktree::MERGED, Input::Activate));
    assert!(settings(&ui).retention.merged);
    assert!(ui.input(worktree::CLEANUP_ADVANCED, Input::Activate));
    assert!(ui.input(worktree::UNCHANGED, Input::Activate));
    assert!(settings(&ui).retention.unchanged);
    let keep = KeepWhen::default();
    assert_eq!(
        shown(&ui, "settings-row-worktree-keep-when-detail"),
        format!(
            "{} Scratch folders are kept if they contain anything besides a top-level node_modules folder.",
            keep.description()
        )
    );
    let tracked = KeepWhen::CHOICES
        .iter()
        .position(|(value, _, _)| *value == KeepWhen::TrackedChanges)
        .unwrap();
    assert!(ui.input(worktree::KEEP_WHEN, Input::Activate));
    assert!(ui.input(
        worktree::OPTIONS,
        Input::Open(u64::try_from(tracked).unwrap())
    ));
    assert_eq!(settings(&ui).keep_when, KeepWhen::TrackedChanges);
    assert!(shown(&ui, "settings-row-worktree-keep-when-detail")
        .ends_with("Scratch folders can be removed with their files."));
}

#[cfg(target_os = "macos")]
#[test]
fn the_worktree_folder_dims_its_icon_while_it_loads() {
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(Arc::new(Host));
    let mut loading = Session::new(model, 1280., 1400.);
    assert!(loading.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(loading.input(WORKTREES_LINK, Input::Activate));
    let folder = |ui: &Session<Sidebar>| {
        let Control::Button {
            style: Some(style), ..
        } = &ui
            .node("settings-browse-worktree-location")
            .unwrap()
            .control
        else {
            panic!("the folder is a styled button")
        };
        assert!(style.preserve_svg_color, "the icon takes the text color");
        style.accessory.expect("a folder icon").0
    };
    assert_ne!(folder(&loading), folder(&open()));
}

#[cfg(target_os = "macos")]
#[test]
fn a_little_narrow_worktrees_page_shows_the_whole_folder_title() {
    let mut ui = open();
    for (width, height) in [(1280., 20.), (920., 40.)] {
        ui.resize(width, 2400.);
        let title = ui.node("settings-worktree-folder-title").unwrap().bounds;
        assert_eq!(title.height, height, "the title is cut at {width}");
        let folder = ui.node(view::CHOOSE_FOLDER).unwrap().bounds;
        assert!(title.x + title.width <= folder.x, "{title:?} {folder:?}");
    }
}
