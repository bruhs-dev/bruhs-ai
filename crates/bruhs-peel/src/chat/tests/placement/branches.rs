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
        let (initial, dirty) = if dir == Path::new(TREE) {
            ("bruhs/fix-login", 1)
        } else {
            ("main", 2)
        };
        let current = self
            .switched
            .lock()
            .unwrap()
            .iter()
            .rfind(|(path, _)| path == dir)
            .map_or(initial, |(_, branch)| branch.as_str())
            .to_owned();
        GitSummary {
            current: Some(current),
            branches: vec![initial.into(), "release".into()],
            dirty,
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
fn compact_branch_chip_keeps_the_dirty_count_readable_and_actionable() {
    let (mut ui, _, _, git) = with_git(None);
    let wide = ui.node("composer-dirty").unwrap().bounds;
    ui.resize(320., 740.);
    let badge = ui.node("composer-dirty").unwrap();
    assert!(
        badge.bounds.width == wide.width && badge.bounds.height >= 18.,
        "compact branch chip clipped the checkout dirty-file count"
    );
    assert_eq!(
        badge.control.accessibility_label(),
        Some("2 files changed on main, Switch branch (⌘⇧G)")
    );
    assert_eq!(badge.control.expanded(), Some(false));
    assert_eq!(git.reads.lock().unwrap().len(), 1);
    assert!(ui.input("composer-dirty", Input::Activate));
    assert_eq!(ui.take_focus(), Some(branches::MENU));
    assert_eq!(menu_rows(&ui), ["main", "release"]);
    assert_eq!(
        ui.node(strip::BRANCH).unwrap().control.expanded(),
        Some(true)
    );
    assert_eq!(
        ui.node("composer-dirty").unwrap().control.expanded(),
        Some(true)
    );
    assert!(ui.input(branches::MENU, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(strip::BRANCH));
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
    assert!(ui.node("composer-dirty").is_none());
    run(&mut ui, "git-summary");
    assert_eq!(git.reads.lock().unwrap().last().unwrap(), Path::new(TREE));
    assert_eq!(ui.node("composer-dirty").unwrap().control.name(), "1 file");
    assert_eq!(branch_name(&ui), "Switch branch (⌘⇧G), bruhs/fix-login");
}

#[test]
fn a_worktree_count_requires_a_current_branch_in_its_own_summary() {
    let (mut ui, _, _, _) = with_git(None);
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    run(&mut ui, "git-summary");
    let loaded = |dir: &str, current: Option<&str>, dirty| {
        Action::Placement(crate::chat::placement::Event::Branch(
            branches::Event::Loaded(
                dir.into(),
                GitSummary {
                    current: current.map(str::to_owned),
                    dirty,
                    ..GitSummary::default()
                },
            ),
        ))
    };
    ui.dispatch(loaded(ROOT, Some("main"), 9));
    assert_eq!(ui.node("composer-dirty").unwrap().control.name(), "1 file");
    ui.dispatch(loaded(TREE, None, 4));
    assert!(ui.node("composer-dirty").is_none());
    ui.dispatch(loaded(TREE, Some("bruhs/fix-login"), 0));
    assert!(ui.node("composer-dirty").is_none());
}

#[test]
fn a_previous_worktree_names_its_branch_without_a_switcher() {
    let (mut ui, _, _, _) = with_git(Some(RememberedWorktree {
        path: "/worktrees/app/old".into(),
        branch: "bruhs/old".into(),
        label: "App".into(),
    }));
    choose(&mut ui, WorkspaceChoice::PreviousWorktree);
    assert!(ui.node("composer-dirty").is_none());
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

#[test]
fn the_badge_reserves_space_for_the_full_tracked_title_and_menu_arrow() {
    let (mut ui, _, _, _) = with_git(None);
    for width in [1280., 320.] {
        ui.resize(width, 740.);
        let badge = ui.node("composer-dirty").unwrap();
        let title = badge.control.name();
        assert_eq!(title, "2 files");
        let text = (f64::from(u32::try_from(title.len()).unwrap()) * 12. * 1283. / 2000.).ceil();
        let padding_and_arrow = 6. + 4. + 12. + 6.;
        assert!(
            badge.bounds.width >= text + padding_and_arrow,
            "the tracked count no longer fits between the inset and chevron"
        );
    }
}

#[test]
fn the_branch_shortcut_remains_available_with_hidden_context() {
    let (mut model, _, _) = model(None, Ok(()));
    let live = model.live.as_mut().unwrap();
    live.places.git.host = Some(Arc::new(Arc::new(Git::default())));
    let root = bruhs_models::logic::desktop_store::Object::parse(
        r#"{"fonts":{"hide_context_after_start":true}}"#,
    )
    .unwrap();
    crate::chat::placement::saved::load(&root, &mut live.places, &mut model.dock.code.worktrees);
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "git-summary");
    assert!(ui.node(strip::BRANCH).is_some());
    send(&mut ui, "start");
    assert!(ui.node(strip::BRANCH).is_none());
    assert!(ui.shortcut(peel::Shortcut::character('g', true, false), Some("draft")));
    assert_eq!(ui.take_focus(), Some(branches::MENU));
    assert!(ui.input(branches::MENU, Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node(strip::BRANCH).is_none());
}

#[test]
fn the_active_checkout_requests_its_review_without_waiting_for_a_link() {
    let (mut model, _, _) = model(None, Ok(()));
    model.live.as_mut().unwrap().places.git.host = Some(Arc::new(Arc::new(Git::default())));
    model.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "git-summary");
    let pending = ui.take_requests();
    assert_eq!(
        pending
            .iter()
            .filter(|job| job.key() == Some("branch-review"))
            .count(),
        1,
        "the checkout summary never requested its branch review"
    );
}

#[test]
fn thread_details_checkout_switches_the_branch_and_preserves_the_draft() {
    let (mut ui, _, _, git) = with_git(None);
    assert!(ui.input("draft", Input::Edit("keep".into())));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(
        ui.node("detail-branch").is_some(),
        "thread details omitted the active checkout branch"
    );
    assert_eq!(ui.node("detail-branch").unwrap().control.name(), "main");
    assert!(ui.input("detail-branch", Input::Activate));
    assert_eq!(ui.take_focus(), Some("detail-branches"));
    assert!(ui.input("detail-branches", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("detail-branch"));
    assert!(git.switched.lock().unwrap().is_empty());
    assert!(ui.input("detail-branch", Input::Activate));
    run(&mut ui, "git-summary");
    assert!(ui.input("detail-branches", Input::Open(1)));
    assert_eq!(ui.take_focus(), Some("detail-branch"));
    run(&mut ui, "git-switch");
    run(&mut ui, "git-summary");
    assert_eq!(
        *git.switched.lock().unwrap(),
        vec![(PathBuf::from(ROOT), "release".to_owned())]
    );
    assert_eq!(ui.node("detail-branch").unwrap().control.name(), "release");
    assert!(ui.input("detail-branch", Input::Cancel));
    assert_eq!(draft(&ui), "keep");
}

#[test]
fn thread_details_checkout_tracks_the_worktree_and_opens_its_own_changes() {
    let (mut model, _, _) = model(None, Ok(()));
    model.live.as_mut().unwrap().places.git.host = Some(Arc::new(Arc::new(Git::default())));
    model.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "git-summary");
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-environment")
            .unwrap()
            .control
            .accessibility_label(),
        Some("App, Local checkout")
    );
    assert_eq!(
        ui.node("detail-changes")
            .unwrap()
            .control
            .accessibility_label(),
        Some("2 changed files")
    );
    assert!(ui.input("detail-environment", Input::Activate));
    assert_eq!(ui.take_focus(), Some(strip::MENU));
    assert!(ui.input(strip::MENU, Input::Cancel));
    choose(&mut ui, WorkspaceChoice::NewWorktree);
    send(&mut ui, "fix the login");
    run(&mut ui, "worktree-place");
    run(&mut ui, "git-summary");
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-environment")
            .unwrap()
            .control
            .accessibility_label(),
        Some("bruhs-1, Worktree")
    );
    assert_eq!(
        ui.node("detail-branch").unwrap().control.name(),
        "bruhs/fix-login"
    );
    assert_eq!(
        ui.node("detail-changes")
            .unwrap()
            .control
            .accessibility_label(),
        Some("1 changed file")
    );
    assert!(ui.input("detail-changes", Input::Activate));
    assert_eq!(ui.take_focus(), Some("panel-close"));
    assert!(ui.node("detail-branch").is_none());
    assert_eq!(
        ui.node("panel-scope").unwrap().control.name(),
        "Uncommitted"
    );
}

#[test]
fn thread_details_checkout_preserves_an_explicit_previous_worktree() {
    let (mut ui, _, _, _) = with_git(Some(RememberedWorktree {
        path: "/worktrees/app/old".into(),
        branch: "bruhs/old".into(),
        label: "App".into(),
    }));
    choose(&mut ui, WorkspaceChoice::PreviousWorktree);
    assert!(ui.input("details-toggle", Input::Activate));
    let node = ui.node("detail-branch").unwrap();
    assert_eq!(node.control.name(), "bruhs/old");
    assert!(matches!(node.control, Control::Label { .. }));
}

#[test]
fn thread_details_checkout_respects_saved_visibility_and_read_only_branches() {
    let (mut model, _, _) = model(None, Ok(()));
    model.live.as_mut().unwrap().places.git.host = Some(Arc::new(Arc::new(Git::default())));
    model.panel.service = Some(Arc::new(crate::panel::tests::TestPanel));
    model.appearance = crate::appearance::Desktop::from_saved(&serde_json::json!({
        "thread_details": {"environment":false, "git_actions":false, "changes":false}
    }));
    let mut ui = Session::new(model, 1280., 740.);
    run(&mut ui, "git-summary");
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.node("detail-environment").is_none());
    assert!(ui.node("detail-changes").is_none());
    assert!(matches!(
        ui.node("detail-branch").unwrap().control,
        Control::Label { .. }
    ));
}

#[test]
fn thread_details_checkout_keeps_the_inline_branch_identity_during_refresh() {
    let (mut ui, _, _, git) = with_git(None);
    ui.resize(1720., 920.);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.input("detail-branch", Input::Activate));
    assert!(ui.dialog_bounds().is_some());
    ui.dispatch(Action::Placement(crate::chat::placement::Event::Branch(
        branches::Event::Loaded(
            ROOT.into(),
            GitSummary {
                current: Some("main".into()),
                branches: vec!["main".into(), "different".into()],
                dirty: 0,
            },
        ),
    )));
    assert!(ui.input("detail-branches", Input::Open(1)));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("detail-branch"));
    assert!(!ui
        .take_requests()
        .iter()
        .any(|job| job.key() == Some("git-switch")));
    assert!(git.switched.lock().unwrap().is_empty());
    assert!(ui.node("draft").is_some());
}
