use super::*;
use bruhs_models::{
    agent::Role,
    imports::ImportBatch,
    logic::portable::{PortableMessage, PortablePart},
    workspace_trust::WorkspaceTrustStatus,
    EpochMs,
};
use peel::{Control, Input, Session, Shortcut};
use std::{fs, path::Path};

pub(in crate::chat) struct Host;

pub(in crate::chat) fn install_hosts(model: &mut Sidebar) {
    model.dock.imports.host = Some(Arc::new(Host));
    crate::dock::move_in::tests::install(model);
}

fn record(source: ImportSource) -> ImportCandidate {
    let id = "399cd667-d52a-451f-8a20-6b7868296718";
    let provider = match source {
        ImportSource::ClaudeCode => Some(AgentProvider::Claude),
        ImportSource::Codex => Some(AgentProvider::Codex),
        _ => None,
    };
    ImportCandidate {
        source,
        id: id.into(),
        title: "Garden notes".into(),
        cwd: Some("/fixture/orchard".into()),
        updated_at: EpochMs::now(),
        provider,
        session_id: provider.map(|_| id.into()),
        model: Some("--dangerous".into()),
    }
}

fn history(candidate: &ImportCandidate) -> ImportedThread {
    let text = |role, line: &str| PortableMessage {
        role,
        parts: vec![PortablePart::Text(line.into())],
        started_at_ms: None,
        model: None,
    };
    ImportedThread::new(
        candidate.clone(),
        vec![
            text(Role::User, "What grows here?"),
            text(Role::Assistant, "A plum tree."),
        ],
    )
}

impl super::Host for Host {
    fn list(&self, source: ImportSource, query: &str) -> Result<Vec<ImportCandidate>, String> {
        if query == "error" {
            return Err("Unable to read the fixture.".into());
        }
        Ok(vec![record(source), record(source)])
    }
    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String> {
        Ok(history(candidate))
    }
    fn read(&self, _: Vec<PathBuf>) -> Result<Arc<dyn Batch>, String> {
        Ok(Arc::new(Self))
    }
}
impl Batch for Host {
    fn poll(&self) -> Result<ImportJobState, String> {
        Ok(ImportJobState::Ready {
            batch: Box::new(ImportBatch {
                candidates: vec![record(ImportSource::ChatGpt)],
                memory: vec![bruhs_models::imports::MemorySuggestion {
                    source: ImportSource::ChatGpt,
                    text: "Favourite fruit is a plum.".into(),
                }],
                ..Default::default()
            }),
        })
    }
    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String> {
        Ok(history(candidate))
    }
}

fn window(dir: &Path) -> Session<Sidebar> {
    let path = dir.join("desktop.json");
    let initial = crate::chat::with_setup(
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        |_| unreachable!(),
    )
    .unwrap();
    let mut app = crate::chat::recovery::open_store(initial, dir, &path).unwrap();
    app.dock.library.source = Some(path);
    app.dock.library.writable = true;
    app.dock.imports.host = Some(Arc::new(Host));
    crate::dock::move_in::tests::install(&mut app);
    let mut ui = Session::new(app, 1120., 750.);
    ui.take_requests();
    ui
}

fn settle(ui: &mut Session<Sidebar>) {
    for _ in 0..8 {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            return;
        }
        for job in jobs {
            if let Some(work) = job.run() {
                ui.complete(work);
            }
        }
    }
    panic!("import jobs never settled");
}

fn open(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Import thread".into())));
    assert!(ui.input("command-query", Input::Activate));
}

fn review(ui: &mut Session<Sidebar>) {
    settle(ui);
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("missing conversations")
    };
    assert_eq!(rows.items().len(), 1);
    assert!(ui.input(QUERY, Input::Activate));
    settle(ui);
    let Control::Document { text, .. } = &ui.node("thread-import-preview").unwrap().control else {
        panic!("missing transcript")
    };
    assert!(text.text().contains("A plum tree."));
}

#[test]
fn thread_import_review_back_cancel_and_late_reads_never_write() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(dir.path());
    let active = ui.model().current.clone();
    let path = dir.path().join("desktop.json");
    let before = fs::read(&path).ok();
    open(&mut ui);
    let mut late = None;
    for read in ui.take_requests() {
        if read.key() == Some(READ) {
            late = read.run();
        } else if let Some(ready) = read.run() {
            ui.complete(ready);
        }
    }
    assert!(ui.input("thread-import-cursor", Input::Activate));
    assert!(!ui.complete(late.expect("initial history listing")));
    review(&mut ui);
    assert!(ui.input("thread-import-back", Input::Activate));
    review(&mut ui);
    assert!(ui.dismiss_dialog());
    settle(&mut ui);
    assert_eq!(ui.model().current, active);
    assert!(
        fs::read(path).ok() == before,
        "Review and Cancel wrote the desktop workspace"
    );
}

#[test]
fn thread_import_export_preserves_draft_and_identity_on_quit_and_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(dir.path());
    let prior = ui.model().current.clone();
    assert!(ui.input("draft", Input::Edit("still here".into())));
    open(&mut ui);
    assert!(ui.input("thread-import-exports", Input::Activate));
    assert!(ui.input("thread-import-files", Input::Activate));
    let selected = ui
        .take_file_prompt()
        .unwrap()
        .finish(Ok(vec![dir.path().join("sample.zip")]))
        .unwrap();
    assert!(ui.complete(selected));
    review(&mut ui);
    assert!(ui.input("thread-import-save", Input::Activate));
    let id = ui.model().current.clone();
    assert!(ui.node(QUERY).is_some());
    assert!(ui.node(LIST).is_none());
    assert_ne!(prior, id);
    assert_eq!(ui.model().threads[&prior].draft, "still here");
    drop(ui);
    let disk: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("desktop.json")).unwrap()).unwrap();
    let thread = disk["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .unwrap();
    assert_eq!(thread["messages"][1]["content"], "A plum tree.");
    assert!(thread["import_context"]
        .as_str()
        .unwrap()
        .contains("What grows here?"));
    assert_eq!(
        thread["import_key"],
        import_key(ImportSource::ChatGpt, &record(ImportSource::ChatGpt).id)
    );
    assert!(thread["session_id"].is_null());
    let mut restored = window(dir.path());
    assert_eq!(restored.model().threads[&id].title, "Garden notes");
    assert_eq!(restored.model().threads[&prior].draft, "still here");
    open(&mut restored);
    assert!(restored.input("thread-import-exports", Input::Activate));
    assert!(restored.input("thread-import-files", Input::Activate));
    let selected = restored
        .take_file_prompt()
        .unwrap()
        .finish(Ok(vec![dir.path().join("sample.zip")]))
        .unwrap();
    assert!(restored.complete(selected));
    settle(&mut restored);
    assert!(restored.node(LIST).is_none());
}

struct Trust;
impl crate::chat::WorkspaceTrustHost for Trust {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        assert_eq!(path, Path::new("/fixture/orchard"));
        WorkspaceTrustStatus {
            trusted: true,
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

#[test]
fn thread_import_resume_requires_trusted_project_and_stable_local_identity() {
    let source = record(ImportSource::Codex);
    let trust = Some(Arc::new(Trust) as Arc<dyn crate::chat::WorkspaceTrustHost>);
    let load = |c: &ImportCandidate, project, trust| {
        Review::new(1, c, history(c), project, trust).unwrap()
    };
    assert!(load(&source, None, trust.clone()).project.is_none());
    assert!(load(&source, source.cwd.clone(), None)
        .thread
        .context
        .is_some());
    let allowed = load(&source, source.cwd.clone(), trust.clone());
    assert_eq!(allowed.project, source.cwd);
    assert!(allowed.thread.context.is_none());
    let mut foreign = source.clone();
    foreign.source = ImportSource::Grok;
    assert!(load(&foreign, source.cwd.clone(), trust.clone())
        .project
        .is_none());
    assert!(Review::new(1, &source, history(&foreign), source.cwd.clone(), trust).is_err());
}

#[test]
fn thread_import_list_failure_retries_and_restores_keyboard_navigation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(dir.path());
    open(&mut ui);
    assert!(ui.input(QUERY, Input::Edit("error".into())));
    settle(&mut ui);
    assert!(ui.node(LIST).is_none());
    assert!(ui.node("thread-import-refresh").is_some());
    assert!(ui.input(QUERY, Input::Edit("garden".into())));
    review(&mut ui);
}

#[test]
fn thread_import_matching_trusted_session_locks_the_existing_project_and_model_provider() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut app = crate::chat::with_setup(
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        |_| unreachable!(),
    )
    .unwrap();
    app.dock.imports.host = Some(Arc::new(Host));
    app.dock.library.source = Some(root.path().join("desktop.json"));
    app.dock.library.writable = true;
    app.trust.host = Some(Arc::new(Trust));
    app.projects.push(crate::projects::Project {
        name: "Orchard".into(),
        path: "/fixture/orchard".into(),
    });
    let mut ui = Session::new(app, 1120., 750.);
    ui.take_requests();
    open(&mut ui);
    review(&mut ui);
    assert!(ui.input("thread-import-save", Input::Activate));
    let app = ui.model();
    let thread = &app.threads[&app.current];
    let state = &app.live.as_ref().unwrap().conversations[&thread.key];
    assert_eq!(state.session, record(ImportSource::ClaudeCode).session_id);
    assert_eq!(state.session_provider, Some(AgentProvider::Claude));
    assert_eq!(thread.reply.project_path(), "/fixture/orchard");
    assert!(thread.reply.place().locked);
    assert_eq!(
        AgentProvider::for_model(&thread.model.id),
        AgentProvider::Claude
    );
    assert_ne!(thread.model.id, "--dangerous");
    assert!(state.inherited.is_none());
}

#[test]
fn thread_import_is_hidden_in_a_read_only_window() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let owner = window(dir.path());
    let reader = window(dir.path());
    assert!(owner.model().can_import_thread());
    assert!(!reader.model().can_import_thread());
}

#[test]
fn move_in_export_memory_opens_an_unsaved_answer_without_importing_the_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(dir.path());
    let before = ui.model().current.clone();
    open(&mut ui);
    assert!(ui.input("thread-import-exports", Input::Activate));
    assert!(ui.input("thread-import-files", Input::Activate));
    let selected = ui
        .take_file_prompt()
        .unwrap()
        .finish(Ok(vec![dir.path().join("test.zip")]))
        .unwrap();
    assert!(ui.complete(selected));
    settle(&mut ui);
    assert!(ui.input("thread-import-memory", Input::Activate));
    settle(&mut ui);
    let Control::Editor { value, .. } = &ui.node("move-in-answer").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Favourite fruit is a plum.");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.model().current, before);
    drop(ui);
    assert!(!dir.path().join("desktop.json").exists());
}
