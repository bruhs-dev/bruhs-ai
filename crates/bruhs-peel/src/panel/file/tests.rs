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
struct Host {
    deny_project: AtomicBool,
    removed: AtomicBool,
    verified: AtomicUsize,
    opened: AtomicUsize,
}

fn folder(name: &str) -> String {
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

impl Backend for Host {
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

fn model(host: &Arc<Host>) -> Sidebar {
    let mut app = chat::build(
        "Project".into(),
        Some(folder("project")),
        "codex/test".into(),
        Box::new(|_| Box::new(Done)),
    );
    app.panel.service = Some(host.clone());
    app.trust.host = Some(host.clone());
    app.live.as_mut().unwrap().places.host = Some(host.clone());
    app
}

fn job(ui: &mut Session<Sidebar>, key: &str) -> peel::Request<Action> {
    ui.take_requests()
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn run(ui: &mut Session<Sidebar>, key: &str) {
    let done = job(ui, key).run().unwrap();
    assert!(ui.complete(done));
}

fn row(ui: &Session<Sidebar>, key: &str) -> u64 {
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
