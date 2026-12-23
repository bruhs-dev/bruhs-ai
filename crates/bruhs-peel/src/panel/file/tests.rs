use super::*;
use crate::{
    chat::{self, CleanupOutcome, CleanupRequest, CreatedWorktree, WorktreeRequest},
    panel::{Entry, Snapshot},
};
use bruhs_models::{
    logic::{editor, run_place::WorkspaceChoice},
    workspace_trust::WorkspaceTrustStatus,
};
use peel::{Control, Input, Session};
use std::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    task::Poll,
};

#[derive(Default)]
pub(super) struct Host {
    branch_reads: AtomicUsize,
    icon_reads: AtomicUsize,
    release: AtomicBool,
    no_review: AtomicBool,
    pub(super) closed_review: AtomicBool,
    pub(super) deny_project: AtomicBool,
    pub(super) removed: AtomicBool,
    pub(super) verified: AtomicUsize,
    opened: AtomicUsize,
}

pub(super) fn folder(name: &str) -> String {
    std::env::temp_dir().join(name).to_str().unwrap().into()
}

impl WorkspaceTrustHost for Host {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        let path = path.to_str().unwrap().to_owned();
        WorkspaceTrustStatus {
            trusted: path != folder("project") || !self.deny_project.load(Ordering::Relaxed),
            path,
            ..Default::default()
        }
    }

    fn trust(&self, _: &Path) -> Result<WorkspaceTrustStatus, String> {
        unreachable!()
    }

    fn trusted(&self) -> Result<Vec<String>, String> {
        unreachable!()
    }

    fn revoke(&self, _: &str) -> Result<Vec<String>, String> {
        unreachable!()
    }
}

impl WorktreeHost for Host {
    fn repo_placement(&self, _: &Path) -> Option<WorkspaceChoice> {
        Some(WorkspaceChoice::NewWorktree)
    }

    fn current_branch(&self, _: &Path) -> Option<String> {
        Some("main".into())
    }

    fn create(&self, request: &WorktreeRequest) -> Result<CreatedWorktree, String> {
        assert_eq!(request.project, Path::new(&folder("project")));
        Ok(CreatedWorktree {
            path: folder("worktree").into(),
            branch: "feature".into(),
            notice: None,
        })
    }

    fn reuse(&self, project: &Path, worktree: &Path) -> Result<Option<String>, String> {
        assert_eq!(project, Path::new(&folder("project")));
        assert_eq!(worktree, Path::new(&folder("worktree")));
        if self.removed.load(Ordering::Relaxed) {
            return Err("Worktree was removed.".into());
        }
        self.verified.fetch_add(1, Ordering::Relaxed);
        Ok(Some("feature".into()))
    }

    fn capture_cleanup(&self, _: &CleanupRequest) -> Option<serde_json::Value> {
        unreachable!()
    }

    fn cleanup_results(&self) -> Vec<CleanupOutcome> {
        Vec::new()
    }
}

impl chat::GitHost for Host {
    fn summary(&self, root: &Path) -> chat::GitSummary {
        let branch = if root == Path::new(&folder("worktree")) {
            "feature"
        } else if self.release.load(Ordering::Relaxed) {
            "release"
        } else {
            "main"
        };
        chat::GitSummary {
            current: Some(branch.into()),
            branches: vec!["main".into(), "release".into()],
            dirty: 0,
        }
    }

    fn switch_branch(&self, _: &Path, branch: &str) -> Result<(), String> {
        self.release.store(branch == "release", Ordering::Relaxed);
        Ok(())
    }
}

impl Backend for Host {
    fn supports_api(&self) -> bool {
        true
    }
    fn api(
        &self,
        project: &str,
        request: crate::panel::api::Command,
    ) -> Result<crate::panel::api::Reply, String> {
        assert_eq!(project, folder("project"));
        assert!(matches!(request, crate::panel::api::Command::Load));
        Ok(crate::panel::api::Reply::Loaded(
            bruhs_models::api_client::ApiCollectionSnapshot {
                collection: Default::default(),
                revision: None,
            },
            Vec::new(),
        ))
    }
    fn supports_databases(&self) -> bool {
        true
    }
    fn database(
        &self,
        project: &str,
        request: crate::panel::database::Command,
    ) -> Result<crate::panel::database::Reply, String> {
        assert_eq!(project, folder("project"));
        assert!(matches!(request, crate::panel::database::Command::List));
        Ok(crate::panel::database::Reply::Connections(Vec::new()))
    }

    fn project_icon(&self, root: &str) -> Option<Vec<u8>> {
        assert_eq!(root, folder("project"));
        self.icon_reads.fetch_add(1, Ordering::Relaxed);
        Some(include_bytes!("../../../assets/claude@3x.png").to_vec())
    }
    fn branch_pull(&self, root: &str, branch: &str) -> Result<Option<chat::PullRequest>, String> {
        let number = match branch {
            "feature" => {
                assert_eq!(root, folder("worktree"));
                22
            }
            "main" => {
                assert_eq!(root, folder("project"));
                42
            }
            "release" => 7,
            _ => panic!("unexpected branch"),
        };
        self.branch_reads.fetch_add(1, Ordering::Relaxed);
        Ok(
            (!self.no_review.load(Ordering::Relaxed)).then(|| chat::PullRequest {
                number,
                title: format!("Review {branch}"),
                url: format!("https://github.com/example/repo/pull/{number}"),
                state: if self.closed_review.load(Ordering::Relaxed) {
                    "closed"
                } else {
                    "draft"
                }
                .into(),
            }),
        )
    }

    fn view_pull(&self, _: &crate::panel::PullTarget) -> Result<chat::PullRequest, String> {
        panic!("the selected branch's review must be reused")
    }

    fn read(&self, root: &str, request: Read) -> Result<Page, String> {
        Ok(match request {
            Read::Folder(path) => {
                let expected = if self.verified.load(Ordering::Relaxed) == 0 {
                    "project"
                } else {
                    "worktree"
                };
                assert_eq!(root, folder(expected));
                assert!(path.is_empty() || path == "src");
                let directory = path.is_empty();
                let name = if directory { "src" } else { "lib.rs" };
                let path = if directory { "src" } else { "src/lib.rs" };
                Page::Folder(vec![Entry {
                    name: name.into(),
                    path: path.into(),
                    directory,
                }])
            }
            Read::File(path) => Page::Source {
                body: format!("{root}/{path}"),
                note: String::new(),
            },
            Read::Diff { .. } => Page::Diff {
                body: "diff --git a/src/lib.rs b/src/lib.rs\n@@ -7 +7 @@\n-old\n+new\n".into(),
                files: 1,
                truncated: false,
            },
            Read::Upload(_) => unreachable!(),
        })
    }

    fn editors(&self) -> Vec<&'static editor::EditorDefinition> {
        vec![editor::editor_by_id("zed").unwrap()]
    }

    fn open_editor(
        &self,
        root: &str,
        path: &str,
        line: Option<u32>,
        id: &str,
    ) -> Result<&'static str, String> {
        assert_eq!(root, folder("worktree"));
        assert_eq!((path, line, id), ("src/lib.rs", Some(7), "zed"));
        self.opened.fetch_add(1, Ordering::Relaxed);
        Ok("Zed")
    }

    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }

    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }

    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

struct Done;
impl chat::Turn for Done {
    fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<chat::Event> {
        Poll::Ready(chat::Event::Done)
    }
}

pub(super) fn model(host: &Arc<Host>) -> Sidebar {
    let mut app = chat::build(
        "Project".into(),
        Some(folder("project")),
        "codex/test".into(),
        Box::new(|_| Box::new(Done)),
    );
    app.panel.service = Some(host.clone());
    app.dock.devices = Some(host.clone());
    app.trust.host = Some(host.clone());
    app.live.as_mut().unwrap().places.host = Some(host.clone());
    app
}

pub(super) fn job(ui: &mut Session<Sidebar>, key: &str) -> peel::Request<Action> {
    let requests = ui.take_requests();
    let names: Vec<_> = requests.iter().map(|job| job.key()).collect();
    requests
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}, got {names:?}"))
}

pub(super) fn run(ui: &mut Session<Sidebar>, key: &str) {
    let done = job(ui, key).run().unwrap();
    assert!(ui.complete(done));
}

pub(super) fn row(ui: &Session<Sidebar>, key: &str) -> u64 {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!("missing list")
    };
    rows.items()[0].id
}

fn open_file(ui: &mut Session<Sidebar>) -> String {
    for _ in 0..2 {
        let id = row(ui, "panel-files-list");
        assert!(ui.input("panel-files-list", Input::Open(id)));
        run(ui, READ);
    }
    let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
        panic!("missing source")
    };
    text.text()
}

#[test]
fn panel_files_follows_first_send_and_rechecks_the_project_on_refresh() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    let previous = row(&ui, "panel-files-list");
    assert_eq!(
        open_file(&mut ui),
        format!("{}/src/lib.rs", folder("project"))
    );
    assert!(ui.input("draft", Input::Edit("Edit".into())));
    assert!(ui.input("send", Input::Activate));
    run(&mut ui, "worktree-place");
    assert!(ui.node("panel-content").is_none());
    assert!(ui.node("panel-file").is_none());
    run(&mut ui, READ);
    assert!(!ui.input("panel-files-list", Input::Open(previous)));
    assert_eq!(
        open_file(&mut ui),
        format!("{}/src/lib.rs", folder("worktree"))
    );
    assert_eq!(host.verified.load(Ordering::Relaxed), 3);
    host.deny_project.store(true, Ordering::Relaxed);
    assert!(ui.input("panel-refresh", Input::Activate));
    run(&mut ui, READ);
    assert!(ui.node("panel-content").is_none());
    assert!(ui
        .node("panel-error")
        .unwrap()
        .control
        .name()
        .contains("Trust"));
}

fn diff(host: &Arc<Host>) -> Session<Sidebar> {
    let mut app = model(host);
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .place_on(folder("worktree"), Some("feature".into()));
    let mut ui = Session::new(app, 1280., 740.);
    ui.dispatch(Action::Panel(Event::Open(Tool::Diff)));
    run(&mut ui, READ);
    ui
}

fn choose_editor(ui: &mut Session<Sidebar>) {
    assert!(ui.input("panel-open-editor", Input::Activate));
    run(ui, "panel-editor");
    let id = row(ui, "panel-editor-choices");
    assert!(ui.input("panel-editor-choices", Input::Open(id)));
}

#[test]
fn panel_editor_opens_the_file_under_a_multi_file_diff_header() {
    let host = Arc::new(Host::default());
    let mut ui = diff(&host);
    let body = concat!(
        "diff --git a/🍊.md b/🍊.md\n@@ -1 +1 @@\n-old\n+🍊 src/lib.rs\n",
        "diff --git a/src/lib.rs b/src/lib.rs\n@@ -7 +7 @@\n-old\n+new\n",
    );
    ui.dispatch(Action::Panel(Event::Patch(Arc::new(
        crate::panel::review::Patch::working(&folder("worktree"), body.into(), 2, false),
    ))));
    let header = |ui: &Session<Sidebar>| {
        let Control::Document { text, actions, .. } = &ui.node("panel-content").unwrap().control
        else {
            panic!("expected a diff")
        };
        assert_eq!(actions.len(), 2, "each diff header needs an editor action");
        let units: Vec<_> = text.text().encode_utf16().collect();
        for (action, path) in actions.iter().zip(["🍊.md", "src/lib.rs"]) {
            assert_eq!(action.name, format!("Open {path} in editor"));
            assert!(text
                .runs()
                .iter()
                .any(|run| run.utf16 == action.utf16 && run.style.underline));
            assert_eq!(
                String::from_utf16(&units[action.utf16.clone()]).unwrap(),
                path
            );
        }
        assert!(String::from_utf16(&units[..actions[1].utf16.start])
            .unwrap()
            .ends_with("\nM  "));
        actions[1].id()
    };
    let stale = header(&ui);
    let first = row(&ui, "panel-review");
    assert!(ui.input("panel-review", Input::ContextMenu(first, "raw")));
    assert!(!ui.input("panel-content", Input::Open(stale)));
    ui.resize(767., 740.);
    let target = header(&ui);
    assert!(ui.input("panel-content", Input::Open(target)));
    run(&mut ui, "panel-editor");
    let id = row(&ui, "panel-editor-choices");
    assert!(ui.input("panel-editor-choices", Input::Open(id)));
    run(&mut ui, "panel-editor");
    assert_eq!(host.opened.load(Ordering::Relaxed), 1);
    assert_eq!(header(&ui), target);
    assert!(ui.input("panel-code", Input::Activate));
    assert!(!ui.input("panel-content", Input::Open(target)));
    assert!(ui.input("panel-all", Input::Activate));
    assert!(ui.input("panel-fold", Input::Activate));
    let folded = header(&ui);
    assert!(ui.input("panel-content", Input::Open(folded)));
    run(&mut ui, "panel-editor");
    assert_eq!(host.opened.load(Ordering::Relaxed), 2);
    assert_eq!(header(&ui), folded);
    assert_eq!(ui.node("panel-fold").unwrap().control.name(), "Expand all");
}

#[test]
fn panel_editor_checks_the_worktree_for_both_picked_and_remembered_editors() {
    let host = Arc::new(Host::default());
    let mut ui = diff(&host);
    choose_editor(&mut ui);
    run(&mut ui, "panel-editor");
    assert_eq!(host.opened.load(Ordering::Relaxed), 1);
    assert_eq!(ui.model().panel.editor_id.as_deref(), Some("zed"));
    assert!(ui.input("panel-open-editor", Input::Activate));
    host.removed.store(true, Ordering::Relaxed);
    run(&mut ui, "panel-editor");
    assert!(ui
        .node("panel-editor-status")
        .unwrap()
        .control
        .name()
        .contains("removed"));
    assert_eq!(host.opened.load(Ordering::Relaxed), 1);
}

#[test]
fn panel_editor_switch_invalidates_queued_launch_and_late_preference() {
    for started in [false, true] {
        let host = Arc::new(Host::default());
        let mut ui = diff(&host);
        choose_editor(&mut ui);
        let pending = job(&mut ui, "panel-editor");
        let switch = || Action::NewThread {
            inherit_project: true,
        };
        if !started {
            ui.dispatch(switch());
        }
        let result = pending.run().unwrap();
        if started {
            ui.dispatch(switch());
        }
        assert!(ui.complete(result));
        assert_eq!(host.verified.load(Ordering::Relaxed), usize::from(started));
        assert_eq!(host.opened.load(Ordering::Relaxed), usize::from(started));
        assert!(ui.model().panel.editor_id.is_none());
        assert!(ui.node("panel-editor-status").is_none());
    }
}

fn review_window(host: &Arc<Host>, worktree: bool, manual: bool) -> Session<Sidebar> {
    let mut app = model(host);
    app.live.as_mut().unwrap().places.git.host = Some(host.clone());
    app.panel.manual_panels = manual;
    let reply = &mut app.threads.get_mut(&app.current).unwrap().reply;
    if worktree {
        reply.place_on(folder("worktree"), Some("feature".into()));
    }
    reply.place_mut().lock();
    reply.begin("Review".into(), vec![]);
    reply.apply(chat::Event::Text(
        "[check](https://github.com/example/repo/pull/42/)".into(),
    ));
    reply.finish(false, None);
    let mut ui = Session::new(app, 1280., 740.);
    run(&mut ui, "git-summary");
    ui
}

fn open_review_link(ui: &mut Session<Sidebar>) {
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("missing document")
    };
    let id = actions
        .iter()
        .find(|a| a.name.starts_with("Open https://github.com"))
        .unwrap()
        .id();
    assert!(ui.input("reply", Input::Open(id)));
}

#[test]
fn branch_review_is_reused_for_links_without_stealing_focus_or_reopening_after_close() {
    let host = Arc::new(Host::default());
    let mut ui = review_window(&host, false, false);
    ui.take_focus();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    run(&mut ui, "branch-review");
    assert_eq!(
        ui.node("pull-heading").unwrap().control.name(),
        "#42 Review main"
    );
    assert_eq!(ui.node("pull-state").unwrap().control.name(), "Draft");
    assert_eq!(ui.take_focus(), None);
    assert!(ui.input("panel-close", Input::Activate));
    assert!(ui.input("composer-branch", Input::Activate));
    run(&mut ui, "git-summary");
    assert!(ui
        .take_requests()
        .iter()
        .all(|job| job.key() != Some("branch-review")));
    assert!(ui.input("branch-menu", Input::Cancel));
    assert!(ui.node("panel-pull").is_none());
    open_review_link(&mut ui);
    assert_eq!(
        ui.node("pull-heading").unwrap().control.name(),
        "#42 Review main"
    );
    assert!(ui
        .take_requests()
        .iter()
        .all(|job| job.key() != Some("reply-pull")));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep this");
    assert_eq!(host.branch_reads.load(Ordering::Relaxed), 1);
}

#[test]
fn branch_review_remains_accessible_in_details_with_automatic_panels_disabled() {
    let host = Arc::new(Host::default());
    let mut ui = review_window(&host, true, true);
    run(&mut ui, "branch-review");
    assert_eq!(host.verified.load(Ordering::Relaxed), 1);
    assert!(ui.node("panel-pull").is_none());
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-pull").unwrap().control.name(),
        "#22 Review feature"
    );
    assert!(ui.input("detail-pull", Input::Activate));
    assert_eq!(
        ui.node("pull-heading").unwrap().control.name(),
        "#22 Review feature"
    );
    assert!(ui.node("detail-pull").is_none());
    assert_eq!(ui.take_focus(), Some("panel-close"));
}

#[test]
fn branch_review_checks_trust_and_worktree_registration_before_calling_the_host() {
    for worktree in [false, true] {
        let host = Arc::new(Host::default());
        let mut ui = review_window(&host, worktree, false);
        if worktree {
            host.removed.store(true, Ordering::Relaxed);
        } else {
            host.deny_project.store(true, Ordering::Relaxed);
        }
        run(&mut ui, "branch-review");
        assert_eq!(host.branch_reads.load(Ordering::Relaxed), 0);
        assert!(ui.model().panel.detail_pull().is_none());
    }
}

#[test]
fn branch_review_never_replaces_an_explicit_link_or_crosses_a_thread_switch() {
    let host = Arc::new(Host::default());
    let mut ui = review_window(&host, true, false);
    let late = job(&mut ui, "branch-review").run().unwrap();
    open_review_link(&mut ui);
    assert!(ui.complete(late));
    assert_eq!(
        ui.node("pull-heading").unwrap().control.name(),
        "#42 Loading pull request…"
    );
    let mut ui = review_window(&host, false, false);
    let late = job(&mut ui, "branch-review").run().unwrap();
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.complete(late);
    assert!(ui.node("panel-pull").is_none());
    assert!(ui.model().panel.detail_pull().is_none());
}

#[test]
fn branch_review_closing_one_review_does_not_suppress_a_different_branch() {
    let host = Arc::new(Host::default());
    let mut ui = review_window(&host, false, false);
    run(&mut ui, "branch-review");
    assert!(ui.input("panel-close", Input::Activate));
    assert!(ui.input("composer-branch", Input::Activate));
    run(&mut ui, "git-summary");
    assert!(ui.input("branch-menu", Input::Open(1)));
    run(&mut ui, "git-switch");
    run(&mut ui, "git-summary");
    run(&mut ui, "branch-review");
    assert_eq!(
        ui.node("pull-heading")
            .expect("new branch review")
            .control
            .name(),
        "#7 Review release"
    );
}

#[test]
fn branch_review_refresh_does_not_reopen_the_same_review_after_a_completed_turn() {
    let host = Arc::new(Host::default());
    let mut ui = review_window(&host, false, false);
    run(&mut ui, "branch-review");
    assert!(ui.input("panel-close", Input::Activate));
    assert!(ui.input("draft", Input::Edit("Keep working".into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    run(&mut ui, "git-summary");
    run(&mut ui, "branch-review");
    assert_eq!(host.branch_reads.load(Ordering::Relaxed), 2);
    assert!(ui.node("panel-pull").is_none());
    assert!(ui.model().panel.detail_pull().is_some());
}

#[test]
fn branch_review_takes_priority_over_a_large_turn_diff_and_falls_back_when_absent() {
    struct Edited(bool);
    impl chat::Turn for Edited {
        fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<chat::Event> {
            if self.0 {
                return Poll::Ready(chat::Event::Done);
            }
            self.0 = true;
            Poll::Ready(chat::Event::Tool(
                bruhs_models::logic::transcript::ToolCall {
                    id: "write".into(),
                    tool: "Write".into(),
                    input: serde_json::json!({"file_path":"src/new.rs","content":"line\n".repeat(50)}),
                    text_offset: None,
                    output: Some("Written".into()),
                    is_error: false,
                },
            ))
        }
    }

    for absent in [true, false] {
        let host = Arc::new(Host::default());
        host.no_review.store(true, Ordering::Relaxed);
        let mut app = chat::build(
            "Project".into(),
            Some(folder("project")),
            "codex/test".into(),
            Box::new(|_| Box::new(Edited(false))),
        );
        app.panel.service = Some(host.clone());
        app.trust.host = Some(host.clone());
        app.live.as_mut().unwrap().places.git.host = Some(host.clone());
        let mut ui = Session::new(app, 1280., 740.);
        run(&mut ui, "git-summary");
        run(&mut ui, "branch-review");
        assert!(ui.input("draft", Input::Edit("Write a file".into())));
        assert!(ui.input("send", Input::Activate));
        ui.poll_local(|| {});
        ui.poll_local(|| {});
        host.no_review.store(absent, Ordering::Relaxed);
        run(&mut ui, "git-summary");
        assert!(ui.node("panel-diff").is_none());
        run(&mut ui, "branch-review");
        assert_eq!(ui.node("panel-pull").is_some(), !absent);
        assert_eq!(ui.node("panel-diff").is_some(), absent);
        if absent {
            run(&mut ui, READ);
            assert!(ui.node("panel-content").is_some());
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn sidebar_project_artwork_checks_trust_before_reading_and_preserves_selection() {
    for trusted in [false, true] {
        let host = Arc::new(Host::default());
        host.deny_project.store(!trusted, Ordering::Relaxed);
        let mut ui = Session::new(model(&host), 1280., 740.);
        let current = ui.model().current.clone();
        run(&mut ui, "sidebar-project-icons");
        assert_eq!(ui.model().current, current);
        assert_eq!(
            host.icon_reads.load(Ordering::Relaxed),
            usize::from(trusted)
        );
        let mark = ui.model().project_marks.folder(&folder("project")).unwrap();
        assert_eq!(mark.thumbnail().is_some(), trusted);
        assert!(ui
            .take_requests()
            .iter()
            .all(|task| task.key() != Some("sidebar-project-icons")));
    }
}

#[test]
fn thread_details_editor_offers_the_installed_editor_without_an_empty_dropdown() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    if let Some(scan) = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some("folder-editors"))
    {
        assert!(ui.complete(scan.run().unwrap()));
    }
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(
        ui.node("detail-open-editor").is_some(),
        "thread details omitted the installed folder editor"
    );
    assert!(ui.node("detail-editor-picker").is_none());
    assert_eq!(
        ui.node("detail-open-editor").unwrap().control.name(),
        "Open…"
    );
    assert!(ui.input("detail-open-editor", Input::Activate));
    assert_eq!(ui.take_focus(), Some("detail-editors"));
    let choices = &ui.node("detail-editors").unwrap().control;
    let Control::List { rows, .. } = choices else {
        panic!("missing editor choices")
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(&*rows.items()[0].label, "Zed");
    assert!(ui.input("detail-editors", Input::Cancel));
    assert!(ui.node("detail-editors").is_none());
    assert!(ui.model().panel.editor_id.is_none());
    assert_eq!(host.opened.load(Ordering::Relaxed), 0);
}

#[test]
fn thread_details_scripts_open_the_project_editor_without_running_a_command() {
    let mut app = model(&Arc::new(Host::default()));
    app.terminal.launch = Some(Box::new(|_| panic!("editing a script launched a shell")));
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("keep this prompt".into())));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(
        ui.node("detail-add-script").is_some(),
        "thread details omitted Add project script"
    );
    assert!(ui.node("detail-script-picker").is_none());
    assert!(ui.input("detail-add-script", Input::Activate));
    assert_eq!(ui.take_focus(), Some("script-name"));
    assert!(ui.input("script-name", Input::Edit("Check".into())));
    assert!(ui.input("script-command", Input::Edit("pwd".into())));
    assert!(ui.input("script-save", Input::Activate));
    assert!(ui.input("script-close", Input::Activate));
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("detail-run-script").unwrap().control.name(),
        "Run Check"
    );
    assert!(ui.input("detail-run-script", Input::Cancel));
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!("missing draft")
    };
    assert_eq!(value, "keep this prompt");
}

#[test]
fn panel_turn_diff_saved_palette_matches_the_theme_without_changing_source() {
    for (scheme, alternate, added, removed) in [
        ("light", false, 0x245521, 0x8f2930),
        ("dark", false, 0x7fcc6e, 0xf8a09c),
        ("dark", true, 0xa1cbff, 0xf29e58),
        (
            "light",
            true,
            0x214d7c,
            bruhs_ui::tokens::ThemeFamily::Bruhs
                .palette(bruhs_ui::tokens::ThemeMode::Light)
                .accent[2],
        ),
    ] {
        let state = serde_json::json!({
            "threads":[{"id":"t", "title":"Review", "project_name":"Example", "messages":[]}],
            "appearance":{"scheme": scheme},
            "diff_preferences":{"blue_orange": alternate, "hide_whitespace": true}
        });
        let mut app = crate::snapshot::decode(
            &serde_json::to_vec(&state).unwrap(),
            bruhs_models::EpochMs::now(),
        )
        .unwrap();
        let _theme = app.appearance.enter();
        let source = "diff --git a/a b/a\n@@ -1 +1 @@\n-old\n+new 🍊\n";
        app.panel
            .patch_loaded(Arc::new(crate::panel::review::Patch::working(
                "/repo",
                source.into(),
                1,
                false,
            )));
        let text = app.panel.document.as_ref().unwrap();
        assert_eq!(text.text(), "-old\n+new 🍊\n");
        for (word, color) in [("new", added), ("old", removed)] {
            let offset = text.text().find(word).unwrap();
            let ink = text
                .runs()
                .into_iter()
                .find(|run| run.bytes.contains(&offset))
                .unwrap()
                .style
                .foreground;
            assert_eq!(
                ink,
                Some(peel::Rgb::from_hex(color)),
                "diff ink must follow the saved theme and palette"
            );
        }
        assert!(app.panel.hide_whitespace);
    }
}

#[test]
fn panel_turn_diff_light_file_name_survives_deferred_cell_layout() {
    struct Cell(peel::Rows);
    impl peel::App for Cell {
        type Action = ();
        fn view(&self) -> peel::View<()> {
            self.0
                .cell(
                    0,
                    crate::appearance::theme_for(bruhs_ui::tokens::ThemeMode::Light),
                )
                .unwrap()
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let light = crate::appearance::Desktop::from_saved(&serde_json::json!({"scheme":"light"}));
    let mut panel = Panel::default();
    {
        let _theme = light.enter();
        let source = "diff --git a/src/demo.rs b/src/demo.rs\n@@ -1 +1 @@\n-old\n+new\n";
        panel.patch_loaded(Arc::new(crate::panel::review::Patch::working(
            "/repo",
            source.into(),
            1,
            false,
        )));
    }
    let _other = crate::appearance::Desktop::default().enter();
    let cell = Session::new(Cell(panel.rows), 570., 30.);
    for (key, color) in [
        ("panel-file-name", 0x211b16),
        ("panel-file-dir", 0x69594b),
        ("panel-file-badge", 0x7f5707),
        ("panel-file-added", 0x286924),
        ("panel-file-removed", 0xa03138),
    ] {
        let Control::Label {
            style: Some(style), ..
        } = &cell.node(key).expect("file label").control
        else {
            panic!("label style")
        };
        assert_eq!(
            style.text.foreground,
            Some(peel::Rgb::from_hex(color)),
            "deferred file ink must follow the owning window for {key}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_turn_diff_scope_reserves_both_insets_and_the_chevron() {
    let mut ui = diff(&Arc::new(Host::default()));
    let source = "diff --git a/demo.rs b/demo.rs\n@@ -1 +1 @@\n-old\n+new\n";
    ui.dispatch(Action::Panel(Event::Patch(Arc::new(
        crate::panel::review::Patch::working(&folder("worktree"), source.into(), 1, false),
    ))));
    let scope = ui.node("panel-scope").unwrap();
    assert_eq!(scope.control.name(), "Uncommitted, 1 file");
    let label =
        (f64::from(u16::try_from(scope.control.name().chars().count()).unwrap()) * 7.7).round();
    assert!(
        scope.bounds.width >= label + 9. + 9. + 12. + 4.,
        "diff scope truncates the working-tree label at {} points",
        scope.bounds.width
    );
    assert!(ui.input("panel-scope", Input::Activate));
    assert!(ui.node("panel-scopes").is_some());
}

#[test]
fn panel_turn_diff_respects_saved_word_wrap_and_keeps_independent_defaults() {
    for (saved, unwrapped, snippets) in [
        (serde_json::json!(false), true, false),
        (serde_json::json!(true), false, true),
        (serde_json::Value::Null, false, false),
        (serde_json::json!("off"), false, false),
    ] {
        let state = serde_json::json!({
            "threads":[{"id":"t", "title":"Review", "project_name":"Example", "messages":[]}],
            "fonts":{"wrap": saved}
        });
        let app = crate::snapshot::decode(
            &serde_json::to_vec(&state).unwrap(),
            bruhs_models::EpochMs::now(),
        )
        .unwrap();
        let _theme = app.appearance.enter();
        assert_eq!(
            app.panel.unwrapped, unwrapped,
            "diff ignored saved wrap {saved}"
        );
        assert_eq!(
            crate::appearance::transcript().layout.unwrap().code.wrap,
            snippets
        );
    }
}

#[test]
fn apple_database_project_mode_switches_without_losing_folder_or_chat_draft() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Orchard report".into())));
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    let src = row(&ui, "panel-files-list");
    assert!(ui.input("panel-files-list", Input::Open(src)));
    run(&mut ui, READ);
    assert!(
        ui.input("databases-mode", Input::Activate),
        "missing Databases project mode"
    );
    run(&mut ui, "database-read");
    assert!(ui.node("database-empty").is_some());
    assert!(ui.node("panel-files-list").is_none());
    assert!(ui.input("files-mode", Input::Activate));
    run(&mut ui, READ);
    assert_eq!(ui.model().panel.directory, "src");
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Orchard report"
    );
    assert!(ui.node("panel-files-list").is_some());
}

use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::{DeviceCommand, DeviceInventory, GrantRequest, LocalToolsSnapshot},
};
impl chat::devices::Host for Host {
    fn linked_sources(&self) -> Arc<[chat::devices::links::Source]> {
        Arc::from([chat::devices::links::Source {
            id: bruhs_models::Uuid::from_u128(22),
            title: "Lab".into(),
            address: "https://orchard.invalid".into(),
        }])
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        Ok(LocalToolsSnapshot::default())
    }
    fn set_grant(&self, _: GrantRequest, _: Option<&str>) -> Result<(), String> {
        unreachable!()
    }
    fn inventory(&self, _: &str) -> Result<DeviceInventory, String> {
        unreachable!()
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        unreachable!()
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        Ok(SimlockPoolSnapshot::default())
    }
    fn remote(&self, _: chat::devices::Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}

#[cfg(target_os = "macos")]
#[test]
fn panel_files_marks_folders_and_files_and_rechecks_a_removed_checkout() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 1280., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Edit".into())));
    assert!(ui.input("send", Input::Activate));
    run(&mut ui, "worktree-place");
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    for (name, icon) in [
        ("src", crate::icons::FOLDER),
        ("lib.rs", crate::icons::FILE),
    ] {
        let Control::List { rows, .. } = &ui.node("panel-files-list").unwrap().control else {
            panic!("missing list")
        };
        let item = &rows.items()[0];
        assert_eq!(item.label.as_ref(), name);
        assert_eq!(
            rows.cell_height(),
            Some(32),
            "Mac Files lacks the project browser row"
        );
        assert_eq!(
            item.detail_icon.map(|mark| mark.bytes),
            Some(crate::appearance::icon(icon, "").bytes)
        );
        let id = item.id;
        if name == "lib.rs" {
            host.removed.store(true, Ordering::Relaxed);
        }
        assert!(ui.input("panel-files-list", Input::Open(id)));
        run(&mut ui, READ);
        assert!(!ui.input("panel-files-list", Input::Open(id)));
    }
    assert!(ui.node("panel-content").is_none());
    assert!(ui
        .node("panel-error")
        .unwrap()
        .control
        .name()
        .contains("removed"));
}

#[cfg(target_os = "macos")]
#[test]
fn panel_files_wraps_project_errors_at_a_narrow_width() {
    let host = Arc::new(Host::default());
    let mut ui = Session::new(model(&host), 820., 740.);
    run(&mut ui, "worktree-repo-defaults");
    assert!(ui.input("draft", Input::Edit("Edit".into())));
    assert!(ui.input("send", Input::Activate));
    run(&mut ui, "worktree-place");
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    run(&mut ui, READ);
    assert!(ui.node("panel-files-list").is_some());
    host.deny_project.store(true, Ordering::Relaxed);
    assert!(ui.input("panel-refresh", Input::Activate));
    run(&mut ui, READ);
    let node = ui.node("panel-error").expect("trust message");
    let Control::Label { style, .. } = &node.control else {
        panic!("expected error label")
    };
    assert!(
        style.as_ref().is_some_and(|s| s.wrap_label),
        "The file browser clipped the recovery instruction"
    );
    assert!(node.control.name().contains("Trust"));
}

#[cfg(target_os = "macos")]
#[test]
fn panel_file_links_name_the_requested_lines_and_flag_a_partial_range() {
    let mut app = model(&Arc::new(Host::default()));
    app.panel.root = app.threads[&app.current].project;
    app.panel.checkout = app.threads[&app.current].reply.project_path().into();
    app.panel.file = Some(OpenFile::Project("src/lib.rs".into(), Some((2, 8))));
    let mut ui = Session::new(app, 1280., 760.);
    ui.dispatch(Action::Panel(Event::Open(Tool::File)));
    ui.dispatch(Action::Panel(Event::Loaded(Arc::new(Ok(Page::Source {
        body: "🍊\r\nline\nend".into(),
        note: "This preview shows the first 256 KiB.".into(),
    })))));
    assert!(
        ui.node("panel-path")
            .expect("file label")
            .control
            .name()
            .contains("src/lib.rs:2–8"),
        "The file header lost the linked line range"
    );
    let note = ui
        .node("panel-note")
        .expect("linked file note")
        .control
        .name();
    assert!(
        note.contains("outside") && note.contains("256 KiB"),
        "Partial line links must disclose missing lines"
    );
    let Control::Document {
        style: Some(style),
        text,
        ..
    } = &ui.node("panel-content").expect("source").control
    else {
        panic!("file document")
    };
    assert_eq!(text.text(), "🍊\r\nline\nend");
    assert_eq!(style.search_match, Some(3..11));
}

#[cfg(target_os = "macos")]
#[test]
fn panel_file_reader_keeps_both_html_notices_visible_in_the_narrow_panel() {
    let mut app = model(&Arc::new(Host::default()));
    app.panel.root = app.threads[&app.current].project;
    app.panel.checkout = app.threads[&app.current].reply.project_path().into();
    app.panel.file = Some(OpenFile::Project("src/notes.html".into(), None));
    let mut ui = Session::new(app, 768., 740.);
    ui.dispatch(Action::Panel(Event::Open(Tool::File)));
    let message =
        "Scripts and neighboring files are not loaded. This preview shows the first 256 KiB.";
    ui.dispatch(Action::Panel(Event::Loaded(Arc::new(Ok(Page::Source {
        body: "<script>ignored()</script>".into(),
        note: message.into(),
    })))));
    let note = ui.node("panel-note").expect("HTML preview notice");
    let Control::Label { style, .. } = &note.control else {
        panic!("notice")
    };
    assert!(
        style.as_ref().is_some_and(|s| s.wrap_label) && note.bounds.height > 32.,
        "The compact file reader clips the truncation and safety notices"
    );
    assert_eq!(note.control.name(), message);
    assert!(ui.node("panel-content").expect("source").bounds.height > 128.);
}

#[test]
fn review_filters_report_the_selected_one() {
    let host = Arc::new(Host::default());
    let mut ui = diff(&host);
    ui.dispatch(Action::Panel(Event::Patch(Arc::new(
        crate::panel::review::Patch::working(
            &folder("worktree"),
            "diff --git a/src/lib.rs b/src/lib.rs\n@@ -7 +7 @@\n-old\n+new\n".into(),
            1,
            false,
        ),
    ))));
    let filters = ["panel-all", "panel-code", "panel-tests", "panel-docs"];
    for width in [1280., 767.] {
        ui.resize(width, 740.);
        for key in ["panel-code", "panel-all"] {
            assert!(ui.input(key, Input::Activate));
            let on: Vec<_> = filters
                .into_iter()
                .filter(|key| {
                    ui.node(key)
                        .is_some_and(|node| node.control.toggled() == Some(true))
                })
                .collect();
            assert_eq!(on, [key], "selected review filter");
        }
    }
}
