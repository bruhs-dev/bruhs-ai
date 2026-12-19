use super::*;
use crate::chat::placement::branches::{self, GitHost, GitSummary};

#[derive(Default)]
struct Git {
    switched: Mutex<Vec<(PathBuf, String)>>,
    reads: Mutex<Vec<PathBuf>>,
}

impl GitHost for Arc<Git> {
    fn summary(&self, dir: &Path) -> GitSummary {
        self.reads.lock().unwrap().push(dir.into());
        let current = self
            .switched
            .lock()
            .unwrap()
            .last()
            .map_or("main", |(_, branch)| branch.as_str())
            .to_owned();
        GitSummary {
            current: Some(current),
            branches: vec!["main".into(), "release".into()],
            dirty: 2,
        }
    }

    fn switch_branch(&self, dir: &Path, branch: &str) -> Result<(), String> {
        self.switched
            .lock()
            .unwrap()
            .push((dir.into(), branch.into()));
        Ok(())
    }
}

fn with_git(
    previous: Option<RememberedWorktree>,
) -> (Session<Sidebar>, Log, Arc<Mutex<Calls>>, Arc<Git>) {
    let (mut model, log, calls) = model(None, Ok(()));
    let git = Arc::new(Git::default());
    let live = model.live.as_mut().unwrap();
    live.places.git.host = Some(Arc::new(git.clone()));
    live.places.previous = previous;
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "git-summary");
    (ui, log, calls, git)
}

fn branch_name(ui: &Session<Sidebar>) -> String {
    ui.node(strip::BRANCH)
        .unwrap()
        .control
        .accessibility_label()
        .unwrap_or_default()
        .to_owned()
}

fn menu_rows(ui: &Session<Sidebar>) -> Vec<String> {
    let Control::List { rows, .. } = &ui.node(branches::MENU).unwrap().control else {
        panic!("branch menu")
    };
    rows.items()
        .iter()
        .map(|item| item.label.to_string())
        .collect()
}

#[test]
fn the_branch_chip_shows_the_checkout_and_its_dirty_files() {
    let (ui, _, _, git) = with_git(None);
    assert_eq!(branch_name(&ui), "Switch branch (⌘⇧G), main");
    assert_eq!(ui.node("composer-dirty").unwrap().control.name(), "2 files");
    assert_eq!(git.reads.lock().unwrap().last().unwrap(), Path::new(ROOT));
}

#[test]
fn picking_a_branch_switches_the_checkout_and_reads_it_again() {
    let (mut ui, _, _, git) = with_git(None);
    assert!(ui.input(strip::BRANCH, Input::Activate));
    assert_eq!(ui.take_focus(), Some(branches::MENU));
    run(&mut ui, "git-summary");
    assert_eq!(menu_rows(&ui), ["main", "release"]);
    assert!(ui.input(branches::MENU, Input::Open(1)));
    assert!(ui.node(branches::MENU).is_none(), "picking closes the menu");
    assert_eq!(ui.take_focus(), Some(strip::BRANCH));
    run(&mut ui, "git-switch");
    assert_eq!(
        *git.switched.lock().unwrap(),
        vec![(PathBuf::from(ROOT), "release".to_owned())]
    );
    run(&mut ui, "git-summary");
    assert_eq!(branch_name(&ui), "Switch branch (⌘⇧G), release");
}

#[test]
fn a_branch_picked_during_a_switch_runs_after_it() {
    let (mut ui, _, _, git) = with_git(None);
    assert!(ui.input(strip::BRANCH, Input::Activate));
    assert!(ui.input(branches::MENU, Input::Open(1)));
    assert!(ui.input(strip::BRANCH, Input::Activate));
    assert!(ui.input(branches::MENU, Input::Open(1)));
    assert!(ui.input(strip::BRANCH, Input::Activate));
    assert!(ui.input(branches::MENU, Input::Open(0)));
    run(&mut ui, "git-switch");
    run(&mut ui, "git-switch");
    let switched: Vec<_> = git
        .switched
        .lock()
        .unwrap()
        .iter()
        .map(|(_, branch)| branch.clone())
        .collect();
    assert_eq!(switched, ["release", "main"], "the latest pick wins");
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.key() != Some("git-switch")));
}

#[test]
fn escape_and_the_shortcut_close_the_branch_menu() {
    let (mut ui, _, _, _) = with_git(None);
    let shortcut = peel::Shortcut::character('g', true, false);
    assert!(ui.shortcut(shortcut, Some("draft")));
    assert!(ui.node(branches::MENU).is_some(), "⌘⇧G opens the menu");
    assert!(ui.input(branches::MENU, Input::Cancel));
    assert!(ui.node(branches::MENU).is_none());
    assert_eq!(ui.take_focus(), Some(strip::BRANCH));
    assert!(ui.shortcut(shortcut, Some("draft")));
    assert!(ui.shortcut(shortcut, Some(branches::MENU)));
    assert!(ui.node(branches::MENU).is_none(), "⌘⇧G toggles it closed");
}

#[test]
fn a_new_worktree_starts_from_the_chosen_base_branch() {
    let (mut ui, log, calls, git) = with_git(None);
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    assert_eq!(branch_name(&ui), "Base branch (⌘⇧G), main");
    assert!(
        ui.node("composer-dirty").is_none(),
        "dirty files belong to the checkout, not the new worktree"
    );
    assert!(ui.input(strip::BRANCH, Input::Activate));
    run(&mut ui, "git-summary");
    assert!(ui.input(branches::MENU, Input::Open(1)));
    assert_eq!(branch_name(&ui), "Base branch (⌘⇧G), release");
    assert!(
        git.switched.lock().unwrap().is_empty(),
        "the checkout stays"
    );
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    assert_eq!(calls.lock().unwrap().created[0].base, "release");
    assert_eq!(
        log.borrow()[0].borrow().request.project_path.as_deref(),
        Some(TREE)
    );
    run(&mut ui, "git-summary");
    assert_eq!(git.reads.lock().unwrap().last().unwrap(), Path::new(TREE));
}

#[test]
fn a_previous_worktree_names_its_branch_without_a_switcher() {
    let (mut ui, _, _, _) = with_git(Some(RememberedWorktree {
        path: "/worktrees/app/old".into(),
        branch: "bruhs/old".into(),
        label: "App".into(),
    }));
    choose(&mut ui, WorkspaceChoice::PreviousWorktree);
    let node = ui.node(strip::BRANCH).unwrap();
    assert!(matches!(node.control, Control::Label { .. }));
    assert_eq!(node.control.name(), "bruhs/old");
    ui.shortcut(peel::Shortcut::character('g', true, false), Some("draft"));
    assert!(ui.node(branches::MENU).is_none());
}

#[test]
fn placement_disclosures_report_which_menu_is_open() {
    let (mut ui, _, _, _) = with_git(None);
    let check = |ui: &Session<Sidebar>, open: Option<peel::Key>| {
        for key in [strip::BRANCH, strip::CHIP] {
            let control = &ui.node(key).expect("menu chip").control;
            assert_eq!(control.expanded(), Some(open == Some(key)), "{key}");
            assert_eq!(control.toggled(), None);
        }
    };
    check(&ui, None);
    let revision = ui.node(strip::BRANCH).unwrap().presentation_revision;
    assert!(ui.input(strip::BRANCH, Input::Activate));
    check(&ui, Some(strip::BRANCH));
    assert_ne!(
        ui.node(strip::BRANCH).unwrap().presentation_revision,
        revision
    );
    assert!(ui.input(strip::CHIP, Input::Activate));
    check(&ui, Some(strip::CHIP));
    assert!(ui.input(strip::CHIP, Input::Activate));
    check(&ui, None);
}
