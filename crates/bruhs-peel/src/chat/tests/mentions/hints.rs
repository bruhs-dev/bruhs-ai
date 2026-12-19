use super::*;
use crate::chat::{ComposerHints, PullRequest, PullRequests, Skill};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Default)]
struct Hints {
    pulls: Mutex<Vec<(PathBuf, String)>>,
    skills: Mutex<Vec<(String, Option<PathBuf>, String)>>,
}

impl ComposerHints for Arc<Hints> {
    fn pull_requests(&self, project: &Path, query: &str) -> PullRequests {
        self.pulls
            .lock()
            .unwrap()
            .push((project.into(), query.into()));
        PullRequests {
            pulls: vec![PullRequest {
                number: 42,
                title: "Fix the login".into(),
                url: "https://example.test/pull/42".into(),
                state: "open".into(),
            }],
            error: None,
        }
    }

    fn skills(&self, model: &str, project: Option<&Path>, query: &str) -> Vec<Skill> {
        self.skills.lock().unwrap().push((
            model.into(),
            project.map(Path::to_path_buf),
            query.into(),
        ));
        vec![Skill {
            name: "review".into(),
            description: "Review the diff".into(),
        }]
    }
}

fn hinted(root: Option<&Path>) -> (Session<Sidebar>, Log, Arc<Hints>) {
    let (mut app, log) = test_model(None);
    let hints = Arc::new(Hints::default());
    app.live.as_mut().unwrap().hints.host = Some(Arc::new(hints.clone()));
    if let Some(root) = root {
        let root = root.to_string_lossy().into_owned();
        app.projects[0].path = root.clone();
        app.threads
            .get_mut(&app.current)
            .unwrap()
            .reply
            .set_project_path(Some(root));
    }
    (Session::new(app, 1280., 740.), log, hints)
}

fn type_at_end(ui: &mut Session<Sidebar>, text: &str) {
    assert!(
        ui.input_with_selection("draft", Input::Edit(text.into()), |_| Some((
            text.to_owned(),
            text.len()..text.len()
        )))
    );
}

fn search(ui: &mut Session<Sidebar>) {
    let timer = request(ui);
    assert_eq!(timer.delay(), Some(std::time::Duration::from_millis(40)));
    assert!(ui.complete(timer.run().unwrap()));
    complete(ui);
}

fn label_text(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).unwrap().control.name().to_owned()
}

#[test]
fn hash_lists_pull_requests_and_inserts_a_chip() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, log, hints) = hinted(Some(dir.path()));
    type_at_end(&mut ui, "see #4");
    search(&mut ui);
    assert_eq!(label_text(&ui, "draft-hints-title"), "Pull requests");
    assert_eq!(
        label_text(&ui, "draft-hints-keys"),
        "Enter to select  Esc to close"
    );
    let Control::List { rows, .. } = &ui.node("draft-hints").unwrap().control else {
        panic!("pull request list")
    };
    assert_eq!(rows.items()[0].label.as_ref(), "#42 Fix the login");
    assert_eq!(
        *hints.pulls.lock().unwrap(),
        vec![(dir.path().to_path_buf(), "4".to_owned())]
    );
    assert_eq!(ui.node("send").unwrap().control.name(), "Insert");
    assert!(ui.input("draft", Input::Activate));
    assert!(ui.node("draft-hints").is_none());
    let model = ui.model();
    let thread = &model.threads[&model.current];
    assert_eq!(thread.chips.len(), 1);
    assert!(matches!(
        &thread.chips[0].kind,
        bruhs_models::logic::context_chip::ChipKind::PullRequest { number: 42, .. }
    ));
    assert!(log.borrow().is_empty(), "Enter picks the row, not sends");
}

#[test]
fn hash_without_a_project_folder_explains_and_heading_hashes_stay_text() {
    let (mut ui, _, hints) = hinted(None);
    type_at_end(&mut ui, "#");
    assert_eq!(
        label_text(&ui, "draft-hints-status"),
        "Open a project to attach a pull request."
    );
    assert!(ui.take_requests().is_empty(), "nothing to search");
    type_at_end(&mut ui, "# Heading");
    assert!(ui.node("draft-hints-status").is_none());
    type_at_end(&mut ui, "a#b");
    assert!(ui.node("draft-hints-status").is_none());
    assert!(hints.pulls.lock().unwrap().is_empty());
}

#[test]
fn dollar_lists_skills_and_inserts_the_skill_name() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, _, hints) = hinted(Some(dir.path()));
    type_at_end(&mut ui, "costs $5");
    assert!(ui.take_requests().is_empty(), "dollar amounts stay literal");
    type_at_end(&mut ui, "use $rev");
    search(&mut ui);
    assert_eq!(label_text(&ui, "draft-hints-title"), "Skills");
    assert_eq!(
        *hints.skills.lock().unwrap(),
        vec![(
            "codex/test".to_owned(),
            Some(dir.path().to_path_buf()),
            "rev".to_owned()
        )]
    );
    let Control::List { rows, .. } = &ui.node("draft-hints").unwrap().control else {
        panic!("skill list")
    };
    let id = rows.items()[0].id;
    assert!(ui.input("draft-hints", Input::Open(id)));
    assert_eq!(draft(&ui), "use $review ");
    assert_eq!(
        ui.take_editor_focus(),
        Some(("draft", Some("use $review ".len())))
    );
}

#[test]
fn escape_closes_the_hint_menu_and_keeps_the_text() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, _, _) = hinted(Some(dir.path()));
    type_at_end(&mut ui, "$re");
    search(&mut ui);
    assert!(ui.input("draft", Input::Cancel));
    assert!(ui.node("draft-hints").is_none());
    assert_eq!(draft(&ui), "$re");
}
