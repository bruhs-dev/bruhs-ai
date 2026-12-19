use super::view::{
    ADD_PROJECT, ADVANCED, AUTO_PULL, CHOOSE_FOLDER, CREDITS, DELIVERY, GUIDES, INSTRUCTIONS,
    MERGE, OPTIONS, START_FOLDER, STYLE, TEMPLATES,
};
use super::*;
use crate::chat::{RuntimeCheck, RuntimeHost};
use bruhs_models::agent::AgentProvider;
use bruhs_models::delivery::{DeliveryOverrides, GuideModel, WriterModel};
use peel::{App, Control, Input, Request, Session, Shortcut};
use std::{collections::HashSet, sync::Mutex};

#[derive(Default)]
struct Host {
    prefs: Mutex<Option<DeliveryPreferences>>,
    changes: Mutex<Vec<DeliveryPreferenceChange>>,
    reads: Mutex<usize>,
    fail: Mutex<bool>,
    folder: Mutex<PathBuf>,
    chosen: Mutex<Vec<PathBuf>>,
    refreshed: Mutex<Vec<PathBuf>>,
}

fn delivery() -> DeliveryPreferences {
    DeliveryPreferences {
        review_guides_enabled: false,
        review_guide_model: GuideModel::Writer,
        review_guide_instructions: String::new(),
        writer_model: WriterModel::TextGeneration,
        writing_style: WritingStyle::Repository,
        writer_instructions: String::new(),
        merge_method: MergeMethod::Squash,
        follow_templates: true,
        remove_agent_credits: false,
        overrides: DeliveryOverrides::default(),
    }
}

impl Host {
    fn plain() -> Self {
        let host = Self::default();
        *host.prefs.lock().unwrap() = Some(delivery());
        *host.folder.lock().unwrap() = PathBuf::from("/data/worktrees");
        host
    }

    fn new() -> Arc<Self> {
        Arc::new(Self::plain())
    }

    fn changes(&self) -> Vec<String> {
        self.changes
            .lock()
            .unwrap()
            .iter()
            .map(|change| format!("{change:?}"))
            .collect()
    }
}

impl CodeHost for Host {
    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        *self.reads.lock().unwrap() += 1;
        if *self.fail.lock().unwrap() {
            return Err("Local server unavailable.".to_owned());
        }
        Ok(self.prefs.lock().unwrap().clone().unwrap())
    }

    fn set_delivery(&self, edit: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        assert_eq!(edit.path, None, "Settings edits the global preferences");
        if *self.fail.lock().unwrap() {
            return Err("Local server unavailable.".to_owned());
        }
        let mut prefs = self.prefs.lock().unwrap().clone().unwrap();
        match &edit.change {
            DeliveryPreferenceChange::RemoveAgentCredits(Some(on)) => {
                prefs.remove_agent_credits = *on;
            }
            DeliveryPreferenceChange::ReviewGuidesEnabled(Some(on)) => {
                prefs.review_guides_enabled = *on;
            }
            DeliveryPreferenceChange::FollowTemplates(Some(on)) => prefs.follow_templates = *on,
            DeliveryPreferenceChange::MergeMethod(Some(method)) => prefs.merge_method = *method,
            DeliveryPreferenceChange::WritingStyle(Some(style)) => prefs.writing_style = *style,
            DeliveryPreferenceChange::WriterInstructions(Some(text)) => {
                prefs.writer_instructions.clone_from(text);
            }
            other => panic!("unexpected change {other:?}"),
        }
        *self.prefs.lock().unwrap() = Some(prefs.clone());
        self.changes.lock().unwrap().push(edit.change);
        Ok(prefs)
    }

    fn worktree_folder(&self) -> Result<PathBuf, String> {
        Ok(self.folder.lock().unwrap().clone())
    }

    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String> {
        self.chosen.lock().unwrap().push(folder.to_owned());
        folder.clone_into(&mut self.folder.lock().unwrap());
        Ok(folder.to_owned())
    }

    fn refresh_checkout(&self, project: &Path) -> Result<bool, String> {
        self.refreshed.lock().unwrap().push(project.to_owned());
        Ok(true)
    }
}

struct Runtimes;

impl RuntimeHost for Runtimes {
    fn disabled(&self) -> std::io::Result<HashSet<AgentProvider>> {
        Ok(HashSet::new())
    }

    fn set_enabled(&self, _: AgentProvider, _: bool) -> std::io::Result<()> {
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        Vec::new()
    }
}

fn window(host: Option<&Arc<Host>>) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.code.host = host.map(|host| host.clone() as Arc<dyn CodeHost>);
    Session::new(model, 1280., 900.)
}

fn settings(ui: &mut Session<Sidebar>) {
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
}

fn open(host: &Arc<Host>, link: Key) -> Session<Sidebar> {
    let mut ui = window(Some(host));
    settings(&mut ui);
    assert!(ui.input(link, Input::Activate));
    ui
}

fn run(ui: &mut Session<Sidebar>) -> Vec<Request<Action>> {
    let mut timers = Vec::new();
    loop {
        let requests = ui.take_requests();
        if requests.iter().all(|request| request.delay().is_some()) {
            timers.extend(requests);
            return timers;
        }
        for request in requests {
            if request.delay().is_some() {
                timers.push(request);
            } else if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

fn spoken(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key)
        .unwrap_or_else(|| panic!("{key} is shown"))
        .control
        .accessibility_label()
        .unwrap_or_else(|| ui.node(key).unwrap().control.name())
        .to_owned()
}

fn enabled(ui: &Session<Sidebar>, key: &str) -> bool {
    matches!(
        ui.node(key).unwrap().control,
        Control::Button { enabled: true, .. }
    )
}

fn field(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!("{key} is a field")
    };
    value.clone()
}

fn label(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).unwrap().control.name().to_owned()
}

#[test]
fn code_pages_sit_in_their_own_group_between_agents_and_connections() {
    let mut plain = window(None);
    settings(&mut plain);
    assert!(
        plain.node(PROJECTS_LINK).is_some(),
        "Projects needs no host"
    );
    assert!(plain.node(SOURCE_LINK).is_none() && plain.node(WORKTREES_LINK).is_none());
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(Host::new() as Arc<dyn CodeHost>);
    model.dock.runtimes.host = Some(Arc::new(Runtimes));
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    let y = |key| ui.node(key).unwrap().bounds.y;
    let order = [
        "settings-providers",
        "settings-code",
        PROJECTS_LINK,
        SOURCE_LINK,
        WORKTREES_LINK,
        "settings-connections",
        "settings-inbox",
    ];
    for pair in order.windows(2) {
        assert!(y(pair[0]) < y(pair[1]), "{} above {}", pair[0], pair[1]);
    }
    assert_eq!(label(&ui, "settings-code"), "Code");
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    assert_eq!(label(&ui, "dock-title"), "Source control");
    assert_eq!(ui.take_focus(), Some(SOURCE_LINK));
    assert!(ui.input(SOURCE_LINK, Input::Down));
    assert_eq!(ui.take_focus(), Some(WORKTREES_LINK));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input("settings-search", Input::Edit("fast-forward".into())));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SOURCE_LINK));
    assert!(ui.node(AUTO_PULL).is_some());
}

#[test]
fn projects_page_starts_the_folder_browser_in_the_default_project_folder() {
    let host = Host::new();
    let mut ui = open(&host, PROJECTS_LINK);
    assert_eq!(label(&ui, "dock-title"), "Projects");
    assert_eq!(label(&ui, "settings-projects-empty"), "No projects");
    assert!(enabled(&ui, ADD_PROJECT));
    assert_eq!(spoken(&ui, START_FOLDER), "Default project folder");
    assert_eq!(field(&ui, START_FOLDER), "");
    assert!(!ui.model().dock.code.saved);
    assert!(ui.input(START_FOLDER, Input::Edit("/work/src".into())));
    assert!(ui.model().dock.code.saved);
    assert_eq!(ui.model().dock.code.prefs.start_folder(), Some("/work/src"));
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    assert!(ui.node(PROJECTS_LINK).is_none(), "Settings closes");
    assert_eq!(field(&ui, "project-path"), "/work/src/");
    assert_eq!(ui.take_focus(), Some("project-path"));
    let mut ui = open(&host, PROJECTS_LINK);
    assert!(ui.input(START_FOLDER, Input::Edit("  ".into())));
    assert_eq!(ui.model().dock.code.prefs.start_folder(), None);
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    assert_eq!(field(&ui, "project-path"), "~/");
}

#[test]
fn projects_page_lists_known_projects_instead_of_the_empty_row() {
    let mut model = Sidebar::fixture();
    model.projects = vec![crate::projects::Project {
        name: "bruhs".into(),
        path: "/work/bruhs".into(),
    }];
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert!(ui.node("settings-projects-empty").is_none());
    assert!(ui.node(ADD_PROJECT).is_none());
    assert_eq!(label(&ui, "settings-project"), "bruhs");
    assert_eq!(label(&ui, "settings-project-path"), "/work/bruhs");
}

#[test]
fn desktop_code_preferences_import_with_the_same_meaning() {
    assert_eq!(
        CodePreferences::from_desktop(None, None),
        CodePreferences::default()
    );
    let prefs = CodePreferences::from_desktop(Some(" ~/src "), Some(true));
    assert_eq!(prefs.start_folder(), Some("~/src"));
    assert!(prefs.auto_pull);
    assert_eq!(
        serde_json::to_string(&CodePreferences::default()).unwrap(),
        "{}"
    );
    let text = serde_json::to_string(&prefs).unwrap();
    assert_eq!(
        serde_json::from_str::<CodePreferences>(&text).unwrap(),
        prefs
    );
    assert!(serde_json::from_str::<CodePreferences>(r#"{"future":1}"#).is_err());
}

#[test]
fn desktop_code_preferences_apply_only_until_peel_saves_its_own() {
    use crate::chat::{desktop_with_files, DesktopServices, FileStore};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let launch = |desktop: CodePreferences| {
        let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
        let services = DesktopServices::from(files)
            .with_code(Host::plain())
            .with_code_preferences(desktop);
        let app = desktop_with_files(
            Some(dir.path()),
            Some(dir.path()),
            "codex/fixture".into(),
            |_| panic!("unexpected catalog request"),
            None,
            services,
            |_| panic!("unexpected turn"),
        )
        .unwrap();
        let mut ui = Session::new(app, 1280., 900.);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input(PROJECTS_LINK, Input::Activate));
        ui
    };
    fn shown(ui: &Session<impl App>) -> String {
        let Control::Field { value, .. } = &ui.node(START_FOLDER).unwrap().control else {
            panic!("start folder field")
        };
        value.clone()
    }
    let desktop = || CodePreferences::from_desktop(Some("/desktop"), Some(false));
    let ui = launch(desktop());
    assert_eq!(shown(&ui), "/desktop");
    drop(ui);
    let mut ui = launch(CodePreferences::from_desktop(Some("/changed"), None));
    assert_eq!(shown(&ui), "/changed", "the desktop value still applies");
    assert!(ui.input(START_FOLDER, Input::Edit("/peel".into())));
    assert!(ui.input("settings-close", Input::Activate));
    drop(ui);
    let ui = launch(desktop());
    assert_eq!(shown(&ui), "/peel");
}

#[test]
fn keep_checkout_up_to_date_refreshes_project_checkouts_every_five_minutes() {
    let host = Host::new();
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(host.clone() as Arc<dyn CodeHost>);
    model.projects = vec![
        crate::projects::Project {
            name: "b".into(),
            path: "/work/b".into(),
        },
        crate::projects::Project {
            name: "a".into(),
            path: "/work/a".into(),
        },
    ];
    let mut ui = Session::new(model, 1280., 900.);
    let pulls = |timers: Vec<Request<Action>>| -> Vec<Request<Action>> {
        timers
            .into_iter()
            .filter(|t| t.delay() == Some(PULL_INTERVAL))
            .collect()
    };
    assert!(pulls(run(&mut ui)).is_empty(), "off by default");
    settings(&mut ui);
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    assert!(pulls(run(&mut ui)).is_empty());
    assert_eq!(spoken(&ui, AUTO_PULL), "Keep checkout up to date, off");
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert_eq!(ui.take_focus(), Some(AUTO_PULL));
    assert_eq!(spoken(&ui, AUTO_PULL), "Keep checkout up to date, on");
    assert!(ui.model().dock.code.saved);
    let timers = pulls(run(&mut ui));
    assert_eq!(timers.len(), 1);
    let tick = timers.into_iter().next().unwrap().run().unwrap();
    assert!(ui.complete(tick));
    let next = pulls(run(&mut ui));
    assert_eq!(
        *host.refreshed.lock().unwrap(),
        [PathBuf::from("/work/a"), PathBuf::from("/work/b")]
    );
    assert_eq!(next.len(), 1, "the next refresh is scheduled");
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert!(!ui.model().dock.code.prefs.auto_pull);
    assert!(
        next.into_iter().next().unwrap().run().is_none(),
        "turning it off cancels the timer"
    );
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(host as Arc<dyn CodeHost>);
    model.dock.code.prefs.auto_pull = true;
    let mut ui = Session::new(model, 1280., 900.);
    assert_eq!(
        pulls(run(&mut ui)).len(),
        1,
        "a saved choice resumes at launch"
    );
}

#[test]
fn delivery_preferences_load_then_save_every_change_through_the_host() {
    let host = Host::new();
    let mut ui = open(&host, SOURCE_LINK);
    for key in [CREDITS, MERGE, STYLE, GUIDES] {
        assert_eq!(label(&ui, key), "Loading…");
    }
    assert!(!ui.input(CREDITS, Input::Activate));
    run(&mut ui);
    assert_eq!(*host.reads.lock().unwrap(), 1);
    assert_eq!(
        spoken(&ui, CREDITS),
        "Omit agent credits from merge messages, off"
    );
    assert_eq!(spoken(&ui, MERGE), "Preferred merge method, Squash");
    assert_eq!(spoken(&ui, STYLE), "Writing style, Match recent commits");
    assert_eq!(spoken(&ui, GUIDES), "Review guides, off");
    assert!(ui.input(CREDITS, Input::Activate));
    assert_eq!(label(&ui, CREDITS), "Saving…");
    run(&mut ui);
    assert_eq!(
        spoken(&ui, CREDITS),
        "Omit agent credits from merge messages, on"
    );
    assert_eq!(ui.take_focus(), Some(CREDITS));
    assert!(ui.input(GUIDES, Input::Activate));
    run(&mut ui);
    assert_eq!(spoken(&ui, GUIDES), "Review guides, on");
    assert!(ui.input(MERGE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(OPTIONS));
    assert_eq!(ui.node(OPTIONS).unwrap().selected, Some(0));
    assert!(ui.dismiss_dialog(), "Escape closes the list, not Settings");
    assert_eq!(ui.take_focus(), Some(MERGE));
    assert!(ui.node(OPTIONS).is_none() && ui.node(SOURCE_LINK).is_some());
    assert!(ui.input(MERGE, Input::Activate));
    assert!(ui.input(OPTIONS, Input::Open(2)));
    assert_eq!(ui.take_focus(), Some(MERGE));
    run(&mut ui);
    assert_eq!(spoken(&ui, MERGE), "Preferred merge method, Rebase");
    assert!(ui.node(TEMPLATES).is_none());
    assert!(ui.input(ADVANCED, Input::Activate));
    assert_eq!(spoken(&ui, ADVANCED), "Advanced writing settings, expanded");
    assert!(ui.input(TEMPLATES, Input::Activate));
    run(&mut ui);
    assert!(ui.node(INSTRUCTIONS).is_none());
    assert!(ui.input(STYLE, Input::Activate));
    assert!(ui.input(OPTIONS, Input::Open(2)));
    run(&mut ui);
    assert_eq!(field(&ui, INSTRUCTIONS), "");
    assert!(ui.input(INSTRUCTIONS, Input::Edit("Short subjects".into())));
    let timers = run(&mut ui);
    assert_eq!(timers.len(), 1);
    assert_eq!(timers[0].delay(), Some(INSTRUCTIONS_DELAY));
    let done = timers.into_iter().next().unwrap().run().unwrap();
    assert!(ui.complete(done));
    run(&mut ui);
    assert_eq!(field(&ui, INSTRUCTIONS), "Short subjects");
    assert_eq!(
        host.changes(),
        [
            "RemoveAgentCredits(Some(true))",
            "ReviewGuidesEnabled(Some(true))",
            "MergeMethod(Some(Rebase))",
            "FollowTemplates(Some(false))",
            "WritingStyle(Some(Custom))",
            "WriterInstructions(Some(\"Short subjects\"))",
        ]
    );
    assert_eq!(*host.reads.lock().unwrap(), 1);
}

#[test]
fn delivery_errors_say_unavailable_and_retry_reloads() {
    let host = Host::new();
    *host.fail.lock().unwrap() = true;
    let mut ui = open(&host, SOURCE_LINK);
    run(&mut ui);
    assert_eq!(label(&ui, CREDITS), "Unavailable");
    assert_eq!(label(&ui, "settings-delivery-host"), "Delivery host");
    assert_eq!(
        label(&ui, "settings-delivery-error"),
        "Local server unavailable."
    );
    *host.fail.lock().unwrap() = false;
    assert!(ui.input(DELIVERY, Input::Activate));
    assert_eq!(ui.take_focus(), Some(SOURCE_LINK));
    assert_eq!(label(&ui, CREDITS), "Loading…");
    run(&mut ui);
    assert!(ui.node(DELIVERY).is_none());
    assert_eq!(
        spoken(&ui, CREDITS),
        "Omit agent credits from merge messages, off"
    );
    *host.fail.lock().unwrap() = true;
    assert!(ui.input(CREDITS, Input::Activate));
    run(&mut ui);
    assert!(ui.node(DELIVERY).is_some(), "a failed save offers Retry");
    assert!(host.changes().is_empty());
}

#[test]
fn worktree_folder_reads_from_the_host_and_changes_through_a_folder_chooser() {
    let host = Host::new();
    let mut ui = open(&host, WORKTREES_LINK);
    assert_eq!(
        spoken(&ui, CHOOSE_FOLDER),
        "Choose worktree folder, Loading…"
    );
    assert!(!enabled(&ui, CHOOSE_FOLDER));
    run(&mut ui);
    assert_eq!(label(&ui, CHOOSE_FOLDER), "/data/worktrees");
    assert_eq!(enabled(&ui, CHOOSE_FOLDER), peel::FOLDER_PICKER);
    if !peel::FOLDER_PICKER {
        return;
    }
    assert!(ui.input(CHOOSE_FOLDER, Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(prompt.folder);
    assert!(!enabled(&ui, CHOOSE_FOLDER));
    assert!(ui.complete(prompt.finish(Ok(Vec::new())).unwrap()));
    assert!(enabled(&ui, CHOOSE_FOLDER), "cancelling changes nothing");
    assert!(host.chosen.lock().unwrap().is_empty());
    assert!(ui.input(CHOOSE_FOLDER, Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    let picked = PathBuf::from("/fast/worktrees");
    assert!(ui.complete(prompt.finish(Ok(vec![picked.clone()])).unwrap()));
    run(&mut ui);
    assert_eq!(*host.chosen.lock().unwrap(), [picked]);
    assert_eq!(label(&ui, CHOOSE_FOLDER), "/fast/worktrees");
    assert_eq!(ui.take_focus(), Some(CHOOSE_FOLDER));
    assert!(ui.input(CHOOSE_FOLDER, Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    let failed = prompt.finish(Err(std::io::Error::other("denied"))).unwrap();
    assert!(ui.complete(failed));
    assert_eq!(
        label(&ui, "settings-worktree-folder-error"),
        "Could not open the folder picker."
    );
}

#[test]
fn workspace_files_carry_the_desktop_code_preferences_both_ways() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"t","title":"Thread","project_name":"","messages":[]}],
        "project_start_folder":"/desktop/src","maintenance":{"auto_pull":true,"fetch_seconds":900}}"#;
    std::fs::write(&source, original).unwrap();
    let mut model = crate::workspace_copy::create_copy(&source, &copy).unwrap();
    assert_eq!(model.dock.code.prefs.start_folder(), Some("/desktop/src"));
    assert!(model.dock.code.prefs.auto_pull);
    assert!(!model.dock.code.saved);
    model.dock.code.host = Some(Host::new() as Arc<dyn CodeHost>);
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert!(ui.input(START_FOLDER, Input::Edit("/peel/src".into())));
    run(&mut ui);
    drop(ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["project_start_folder"], "/peel/src");
    assert_eq!(saved["maintenance"]["auto_pull"], false);
    assert_eq!(saved["maintenance"]["fetch_seconds"], 900);
    assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
    let reopened =
        crate::snapshot::decode(&std::fs::read(&copy).unwrap(), crate::EpochMs::now()).unwrap();
    assert_eq!(reopened.dock.code.prefs.start_folder(), Some("/peel/src"));
    assert!(!reopened.dock.code.prefs.auto_pull);
}
