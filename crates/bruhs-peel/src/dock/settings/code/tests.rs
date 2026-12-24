use super::view::{
    ADD_PROJECT, ADVANCED, AUTO_PULL, CHOOSE_FOLDER, COPY_FOLDER, CREDITS, DELIVERY, GUIDES,
    INSTRUCTIONS, MERGE, OPTIONS, PROJECT_LIST, RESET_STYLE, START_FOLDER, STYLE, TEMPLATES,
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
    paused: Mutex<bool>,
    fetched: Mutex<Vec<PathBuf>>,
    forwarded: Mutex<Vec<PathBuf>>,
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
    fn create_project_folder(&self, path: &Path, home: &Path) -> Result<PathBuf, String> {
        assert!(path.starts_with(home));
        self.chosen.lock().unwrap().push(path.to_owned());
        std::fs::create_dir(path).map_err(|error| error.to_string())?;
        Ok(path.to_owned())
    }

    fn clone_project(&self, base: &Path, remote: &str, grouped: bool) -> Result<PathBuf, String> {
        self.chosen.lock().unwrap().push(base.to_owned());
        if remote != "https://example.invalid/team/orchard.git" {
            return Err("Check the repository address.".into());
        }
        let result = base.join(if grouped {
            "example.invalid/team/orchard"
        } else {
            "orchard"
        });
        std::fs::create_dir_all(&result).unwrap();
        Ok(result)
    }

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
                prefs.writer_instructions = text.trim().to_owned();
            }
            DeliveryPreferenceChange::ResetWritingStyle => {
                prefs.writing_style = WritingStyle::Repository;
                prefs.writer_instructions.clear();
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

    fn background_paused(&self) -> bool {
        *self.paused.lock().unwrap()
    }

    fn fetch_checkout(&self, project: &Path) -> Result<bool, String> {
        self.fetched.lock().unwrap().push(project.to_owned());
        Ok(true)
    }

    fn fast_forward_checkout(&self, project: &Path) -> Result<bool, String> {
        self.forwarded.lock().unwrap().push(project.to_owned());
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

fn run<M: App>(ui: &mut Session<M>) -> Vec<Request<M::Action>> {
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

fn text(ui: &Session<Sidebar>, key: &str) -> String {
    let Control::Editor { value, .. } = &ui.node(key).unwrap().control else {
        panic!("{key} is an editor")
    };
    value.clone()
}

fn project(name: &str, path: &str) -> crate::projects::Project {
    crate::projects::Project {
        name: name.into(),
        path: path.into(),
    }
}

fn pulls<A>(timers: Vec<Request<A>>) -> Vec<Request<A>> {
    timers
        .into_iter()
        .filter(|t| t.delay() == Some(PULL_INTERVAL))
        .collect()
}

fn tick(ui: &mut Session<Sidebar>) -> Vec<Request<Action>> {
    let timers = pulls(run(ui));
    assert_eq!(timers.len(), 1, "one refresh is scheduled");
    let done = timers.into_iter().next().unwrap().run().unwrap();
    assert!(ui.complete(done));
    pulls(run(ui))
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
fn projects_page_lists_every_known_project_as_its_own_row() {
    let mut model = Sidebar::fixture();
    model.projects = vec![
        project("bruhs", "/work/bruhs"),
        project("peel", "/work/peel"),
        project("site", "/work/site"),
    ];
    let shown = |ui: &Session<Sidebar>| {
        assert!(ui.node("settings-projects-empty").is_none());
        assert!(ui.node(ADD_PROJECT).is_none());
        let Control::List { rows, name, .. } = &ui.node(PROJECT_LIST).unwrap().control else {
            panic!("projects list")
        };
        assert_eq!(name, "Projects");
        rows.items()
            .iter()
            .map(|item| format!("{} {}", item.label, item.detail.as_deref().unwrap_or("")))
            .collect::<Vec<_>>()
    };
    let expected = ["bruhs /work/bruhs", "peel /work/peel", "site /work/site"];
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert_eq!(shown(&ui), expected);
    let list = ui.node(PROJECT_LIST).unwrap().bounds;
    let folder = ui.node(START_FOLDER).unwrap().bounds;
    assert!(
        list.y + list.height <= folder.y,
        "the rows sit above New projects"
    );
    assert!(ui.input(PROJECT_LIST, Input::Open(1)));
    assert_eq!(label(&ui, "dock-title"), "Projects");
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input(
        "settings-search",
        Input::Edit("default project folder".into())
    ));
    assert!(ui.input("settings-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some(PROJECTS_LINK));
    assert_eq!(shown(&ui), expected);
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
    model.projects = vec![project("b", "/work/b"), project("a", "/work/a")];
    let mut ui = Session::new(model, 1280., 900.);
    assert!(pulls(run(&mut ui)).is_empty(), "off by default");
    settings(&mut ui);
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    assert!(pulls(run(&mut ui)).is_empty());
    assert_eq!(spoken(&ui, AUTO_PULL), "Keep checkout up to date, off");
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert_eq!(ui.take_focus(), Some(AUTO_PULL));
    assert_eq!(spoken(&ui, AUTO_PULL), "Keep checkout up to date, on");
    assert!(ui.model().dock.code.saved);
    let next = tick(&mut ui);
    let both = [PathBuf::from("/work/a"), PathBuf::from("/work/b")];
    assert_eq!(*host.fetched.lock().unwrap(), both);
    assert_eq!(*host.forwarded.lock().unwrap(), both);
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
    assert!(ui.node(RESET_STYLE).is_none(), "nothing to reset");
    assert!(ui.input(CREDITS, Input::Activate));
    assert_eq!(label(&ui, CREDITS), "Saving…");
    assert_eq!(label(&ui, MERGE), "Saving…");
    assert_eq!(spoken(&ui, STYLE), "Writing style, Match recent commits");
    assert_eq!(spoken(&ui, GUIDES), "Review guides, off");
    assert!(
        !enabled(&ui, GUIDES),
        "a save in flight disables the switch"
    );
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
    assert_eq!(
        spoken(&ui, ADVANCED),
        "Advanced commit and pull request settings, expanded"
    );
    assert!(ui.input(TEMPLATES, Input::Activate));
    assert!(!enabled(&ui, TEMPLATES) && !enabled(&ui, GUIDES));
    run(&mut ui);
    assert!(enabled(&ui, TEMPLATES) && enabled(&ui, GUIDES));
    assert!(ui.node(INSTRUCTIONS).is_none());
    assert!(ui.input(STYLE, Input::Activate));
    assert!(ui.input(OPTIONS, Input::Open(2)));
    run(&mut ui);
    assert_eq!(text(&ui, INSTRUCTIONS), "");
    assert_eq!(
        spoken(&ui, INSTRUCTIONS),
        "Writing style for commit messages and pull requests"
    );
    let style = ui.node(STYLE).unwrap().bounds;
    let editor = ui.node(INSTRUCTIONS).unwrap().bounds;
    assert!(
        editor.y >= style.y + style.height,
        "the editor sits under Writing style"
    );
    assert!(editor.height >= 90.0, "room for four lines");
    assert!(ui.input(
        INSTRUCTIONS,
        Input::Edit("Short subjects\n\nList checks run.".into())
    ));
    let timers = run(&mut ui);
    assert_eq!(timers.len(), 1);
    assert_eq!(timers[0].delay(), Some(INSTRUCTIONS_DELAY));
    let done = timers.into_iter().next().unwrap().run().unwrap();
    assert!(ui.complete(done));
    assert_eq!(
        text(&ui, INSTRUCTIONS),
        "Short subjects\n\nList checks run."
    );
    run(&mut ui);
    assert_eq!(
        text(&ui, INSTRUCTIONS),
        "Short subjects\n\nList checks run."
    );
    assert_eq!(
        host.changes(),
        [
            "RemoveAgentCredits(Some(true))",
            "ReviewGuidesEnabled(Some(true))",
            "MergeMethod(Some(Rebase))",
            "FollowTemplates(Some(false))",
            "WritingStyle(Some(Custom))",
            "WriterInstructions(Some(\"Short subjects\\n\\nList checks run.\"))",
        ]
    );
    assert_eq!(
        host.prefs
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .writer_instructions,
        "Short subjects\n\nList checks run."
    );
    assert_eq!(*host.reads.lock().unwrap(), 1);
}

#[test]
fn delivery_errors_say_unavailable_and_retry_reloads() {
    let host = Host::new();
    *host.fail.lock().unwrap() = true;
    let mut ui = open(&host, SOURCE_LINK);
    assert_eq!(ui.take_focus(), Some(SOURCE_LINK));
    run(&mut ui);
    assert_eq!(label(&ui, CREDITS), "Unavailable");
    assert_eq!(label(&ui, "settings-delivery-host"), "Delivery host");
    assert_eq!(
        label(&ui, "settings-delivery-error"),
        "Local server unavailable."
    );
    assert!(ui.input(DELIVERY, Input::Activate));
    let focus = ui.take_focus();
    assert!(focus.is_none(), "Retry keeps focus, not {focus:?}");
    assert!(
        ui.node(DELIVERY).is_some(),
        "Retry stays while the load runs"
    );
    assert_eq!(label(&ui, "settings-delivery-error"), "Loading…");
    run(&mut ui);
    assert_eq!(*host.reads.lock().unwrap(), 2);
    assert_eq!(
        label(&ui, "settings-delivery-error"),
        "Local server unavailable."
    );
    assert!(
        ui.take_focus().is_none(),
        "a failed retry leaves focus on Retry"
    );
    *host.fail.lock().unwrap() = false;
    assert!(ui.input(DELIVERY, Input::Activate));
    assert!(
        ui.input(DELIVERY, Input::Activate),
        "a second press waits for the load"
    );
    assert_eq!(label(&ui, CREDITS), "Loading…");
    run(&mut ui);
    assert_eq!(*host.reads.lock().unwrap(), 3);
    assert!(ui.node(DELIVERY).is_none());
    assert_eq!(
        ui.take_focus(),
        Some(CREDITS),
        "focus moves to the first row"
    );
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
    assert!(ui.node(COPY_FOLDER).is_none(), "nothing to copy yet");
    run(&mut ui);
    assert_eq!(label(&ui, CHOOSE_FOLDER), "/data/worktrees");
    assert_eq!(enabled(&ui, CHOOSE_FOLDER), peel::FOLDER_PICKER);
    assert_eq!(spoken(&ui, COPY_FOLDER), "Copy worktree path");
    assert!(ui.input(COPY_FOLDER, Input::Activate));
    assert_eq!(ui.take_focus(), Some(COPY_FOLDER));
    assert_eq!(
        label(&ui, "settings-worktree-folder-error"),
        "Could not copy the worktree path.",
        "a headless session has no clipboard"
    );
    let copied = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = copied.clone();
    ui.set_clipboard_writer(move |value| {
        sink.borrow_mut().push(value.to_owned());
        true
    });
    assert!(ui.input(COPY_FOLDER, Input::Activate));
    assert_eq!(*copied.borrow(), ["/data/worktrees"]);
    assert_eq!(spoken(&ui, COPY_FOLDER), "Copied worktree path");
    assert!(ui.node("settings-worktree-folder-error").is_none());
    let timers = run(&mut ui);
    let clear = timers
        .into_iter()
        .find(|t| t.delay() == Some(COPIED_DELAY))
        .expect("the check clears");
    assert!(ui.complete(clear.run().unwrap()));
    assert_eq!(spoken(&ui, COPY_FOLDER), "Copy worktree path");
    let choose = ui.node(CHOOSE_FOLDER).unwrap().bounds;
    let copy = ui.node(COPY_FOLDER).unwrap().bounds;
    assert!(
        copy.x >= choose.x + choose.width,
        "Copy sits after the folder"
    );
    assert!((copy.y + copy.height / 2. - (choose.y + choose.height / 2.)).abs() < 1.5);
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

fn pulling(projects: &[(&str, Option<bool>)], global: bool) -> (Arc<Host>, Session<Sidebar>) {
    let host = Host::new();
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(host.clone() as Arc<dyn CodeHost>);
    model.dock.code.prefs.auto_pull = global;
    model.projects = projects
        .iter()
        .map(|(path, _)| project(path, path))
        .collect();
    model.dock.code.project_auto_pull = projects
        .iter()
        .filter_map(|(path, own)| Some(((*path).to_owned(), (*own)?)))
        .collect();
    (host, Session::new(model, 1280., 900.))
}

#[test]
fn a_project_excluded_from_keep_checkout_up_to_date_is_never_fetched_or_moved() {
    let (host, mut ui) = pulling(&[("/work/a", Some(false)), ("/work/b", None)], true);
    tick(&mut ui);
    assert_eq!(*host.fetched.lock().unwrap(), [PathBuf::from("/work/b")]);
    assert_eq!(*host.forwarded.lock().unwrap(), [PathBuf::from("/work/b")]);
    let (host, mut ui) = pulling(&[("/work/a", Some(false))], true);
    assert_eq!(tick(&mut ui).len(), 1, "the global choice still schedules");
    assert!(host.fetched.lock().unwrap().is_empty());
    assert!(host.forwarded.lock().unwrap().is_empty());
}

#[test]
fn a_project_included_in_keep_checkout_up_to_date_is_pulled_while_the_global_choice_is_off() {
    let (host, mut ui) = pulling(&[("/work/a", Some(true)), ("/work/b", None)], false);
    let next = tick(&mut ui);
    assert_eq!(next.len(), 1);
    assert_eq!(*host.fetched.lock().unwrap(), [PathBuf::from("/work/a")]);
    assert_eq!(*host.forwarded.lock().unwrap(), [PathBuf::from("/work/a")]);
    settings(&mut ui);
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    assert_eq!(spoken(&ui, AUTO_PULL), "Keep checkout up to date, off");
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert!(ui.input(AUTO_PULL, Input::Activate));
    assert_eq!(
        pulls(run(&mut ui)).len(),
        1,
        "turning the global choice off keeps the project's own refresh"
    );
    let (_, mut ui) = pulling(&[("/work/a", Some(false))], false);
    assert!(pulls(run(&mut ui)).is_empty(), "nothing to keep up to date");
}

#[test]
fn keep_checkout_up_to_date_waits_while_background_work_is_paused() {
    let (host, mut ui) = pulling(&[("/work/a", None)], true);
    *host.paused.lock().unwrap() = true;
    let next = tick(&mut ui);
    assert!(host.fetched.lock().unwrap().is_empty());
    assert!(host.forwarded.lock().unwrap().is_empty());
    *host.paused.lock().unwrap() = false;
    let done = next.into_iter().next().unwrap().run().unwrap();
    assert!(ui.complete(done));
    run(&mut ui);
    assert_eq!(*host.forwarded.lock().unwrap(), [PathBuf::from("/work/a")]);
}

struct Pending;

impl crate::chat::Turn for Pending {
    fn poll_event(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<crate::chat::Event> {
        std::task::Poll::Pending
    }
}

#[test]
fn a_checkout_whose_thread_starts_working_after_the_fetch_is_not_moved() {
    let host = Host::new();
    let mut model = crate::chat::build(
        "Project".into(),
        Some("/work/a".into()),
        "codex/test".into(),
        Box::new(|_| Box::new(Pending)),
    );
    model.dock.code.host = Some(host.clone() as Arc<dyn CodeHost>);
    model.dock.code.prefs.auto_pull = true;
    let mut ui = Session::new(model, 1280., 900.);
    let timer = pulls(run(&mut ui)).into_iter().next().unwrap();
    assert!(ui.complete(timer.run().unwrap()));
    let fetch = ui
        .take_requests()
        .into_iter()
        .find(|request| request.delay().is_none())
        .expect("the refresh fetches");
    let fetched = fetch.run().unwrap();
    assert_eq!(*host.fetched.lock().unwrap(), [PathBuf::from("/work/a")]);
    assert!(ui.input("draft", Input::Edit("Run".into())));
    ui.dispatch(Action::Submit);
    let key = ui.model().threads[&ui.model().current].key;
    assert!(ui.model().live.as_ref().unwrap().working(key));
    assert!(ui.complete(fetched));
    run(&mut ui);
    assert!(
        host.forwarded.lock().unwrap().is_empty(),
        "a busy checkout keeps its commit"
    );
}

#[test]
fn custom_instructions_survive_reopening_source_control_before_they_save() {
    let host = Host::new();
    host.prefs.lock().unwrap().as_mut().unwrap().writing_style = WritingStyle::Custom;
    let mut ui = open(&host, SOURCE_LINK);
    run(&mut ui);
    assert!(ui.input(
        INSTRUCTIONS,
        Input::Edit("Lead with impact.\nList checks.".into())
    ));
    assert!(
        ui.input(SOURCE_LINK, Input::Activate),
        "reopen inside the delay"
    );
    let timers = run(&mut ui);
    assert!(timers.iter().all(|t| t.delay() != Some(INSTRUCTIONS_DELAY)));
    assert_eq!(
        host.changes(),
        ["WriterInstructions(Some(\"Lead with impact.\\nList checks.\"))"]
    );
    assert_eq!(text(&ui, INSTRUCTIONS), "Lead with impact.\nList checks.");
    assert!(ui.input(INSTRUCTIONS, Input::Edit("  Short.  ".into())));
    assert!(ui.input("settings-close", Input::Activate));
    let timers = run(&mut ui);
    let commit = timers
        .into_iter()
        .find(|t| t.delay() == Some(INSTRUCTIONS_DELAY))
        .expect("the draft still saves after Settings closes");
    assert!(ui.complete(commit.run().unwrap()));
    run(&mut ui);
    assert_eq!(
        host.prefs
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .writer_instructions,
        "Short."
    );
}

#[test]
fn a_failed_instructions_save_keeps_the_text() {
    let host = Host::new();
    host.prefs.lock().unwrap().as_mut().unwrap().writing_style = WritingStyle::Custom;
    let mut ui = open(&host, SOURCE_LINK);
    run(&mut ui);
    *host.fail.lock().unwrap() = true;
    assert!(ui.input(INSTRUCTIONS, Input::Edit("Keep me".into())));
    let timers = run(&mut ui);
    let commit = timers.into_iter().next().unwrap();
    assert!(ui.complete(commit.run().unwrap()));
    run(&mut ui);
    assert!(ui.node(DELIVERY).is_some());
    assert_eq!(text(&ui, INSTRUCTIONS), "Keep me");
    *host.fail.lock().unwrap() = false;
    assert!(ui.input(GUIDES, Input::Activate));
    run(&mut ui);
    assert_eq!(
        host.changes(),
        [
            "ReviewGuidesEnabled(Some(true))",
            "WriterInstructions(Some(\"Keep me\"))"
        ]
    );
}

#[test]
fn reset_writing_style_returns_to_matching_recent_commits() {
    let host = Host::new();
    *host.prefs.lock().unwrap() = Some(DeliveryPreferences {
        writing_style: WritingStyle::Custom,
        writer_instructions: "Old".into(),
        ..delivery()
    });
    let mut ui = open(&host, SOURCE_LINK);
    assert!(ui.node(RESET_STYLE).is_none(), "nothing loaded yet");
    run(&mut ui);
    assert_eq!(spoken(&ui, RESET_STYLE), "Reset writing style");
    let title = ui.node("settings-style-title").unwrap().bounds;
    let reset = ui.node(RESET_STYLE).unwrap().bounds;
    assert!(reset.x >= title.x + title.width && reset.x - (title.x + title.width) < 12.);
    assert!(ui.input(RESET_STYLE, Input::Activate));
    assert_eq!(ui.take_focus(), Some(STYLE));
    run(&mut ui);
    assert_eq!(host.changes(), ["ResetWritingStyle"]);
    assert!(ui.node(RESET_STYLE).is_none());
    assert!(ui.node(INSTRUCTIONS).is_none());
    assert_eq!(spoken(&ui, STYLE), "Writing style, Match recent commits");
}

#[test]
fn loaded_source_control_rows_line_up_inside_their_cards() {
    let host = Host::new();
    let mut ui = open(&host, SOURCE_LINK);
    run(&mut ui);
    let b = |key: &str| ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds;
    let rows = [
        ("settings-auto-pull-title", AUTO_PULL),
        ("settings-credits-title", CREDITS),
        ("settings-merge-title", MERGE),
        ("settings-style-title", STYLE),
        ("settings-guides-title", GUIDES),
    ];
    let left = b(rows[0].0).x;
    let right = b(rows[0].1).x + b(rows[0].1).width;
    let mut last = 0.;
    for (title, control) in rows {
        let (t, c) = (b(title), b(control));
        assert!((t.x - left).abs() < 0.5, "{title} starts with the others");
        assert!(
            (c.x + c.width - right).abs() <= 2.,
            "{control} ends at the card edge"
        );
        assert!(t.x + t.width <= c.x, "{title} stays left of {control}");
        assert!(t.y > last, "{title} sits below the row above");
        let bottom = ui
            .node(&title.replace("-title", "-detail"))
            .map_or(t.y + t.height, |d| d.bounds.y + d.bounds.height);
        let middle = c.y + c.height / 2.;
        assert!(
            (middle - (t.y + bottom) / 2.).abs() <= 5.,
            "{control} centers on its row"
        );
        last = t.y;
    }
    for (detail, title) in [
        ("settings-auto-pull-detail", "settings-auto-pull-title"),
        ("settings-credits-detail", "settings-credits-title"),
        ("settings-merge-detail", "settings-merge-title"),
        ("settings-guides-detail", "settings-guides-title"),
    ] {
        let (d, t) = (b(detail), b(title));
        assert!(d.y >= t.y + t.height && (d.x - t.x).abs() < 0.5);
    }
    let merging = b("settings-merging");
    let writing = b("settings-git-writing");
    assert!(b(CREDITS).y > merging.y && b(MERGE).y < writing.y);
    assert!(b(STYLE).y > writing.y && b(ADVANCED).y > b(GUIDES).y);
    assert!(enabled(&ui, CREDITS) && enabled(&ui, GUIDES) && enabled(&ui, AUTO_PULL));
}

#[test]
fn loaded_worktree_folder_row_shows_the_folder_and_copy() {
    let host = Host::new();
    let mut ui = open(&host, WORKTREES_LINK);
    run(&mut ui);
    let b = |key: &str| ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds;
    let title = b("settings-worktree-folder-title");
    let choose = b(CHOOSE_FOLDER);
    let copy = b(COPY_FOLDER);
    assert!(b("settings-worktree-creation").y < title.y);
    assert!(title.x + title.width <= choose.x);
    assert!(copy.x >= choose.x + choose.width);
    assert!((copy.width - 24.).abs() < 0.5 && (copy.height - 24.).abs() < 0.5);
    for (key, node) in [("title", title), ("copy", copy)] {
        let middle = node.y + node.height / 2.;
        assert!(
            (middle - (choose.y + choose.height / 2.)).abs() <= 2.,
            "{key} centers on the folder button"
        );
    }
    assert_eq!(
        spoken(&ui, CHOOSE_FOLDER),
        "Choose worktree folder, /data/worktrees"
    );
}

#[test]
fn workspace_files_carry_each_projects_keep_checkout_choice() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    std::fs::write(
        &source,
        r#"{"threads":[{"id":"t","title":"Thread","project_name":"","messages":[]}],"maintenance":{"auto_pull":true},
        "project_defaults":{"/work/a":{"auto_pull":false},"/work/b":{"auto_pull":true},"/work/c":{}}}"#,
    )
    .unwrap();
    let model = crate::workspace_copy::create_copy(&source, &dir.path().join("copy")).unwrap();
    let code = &model.dock.code;
    assert_eq!(
        code.project_auto_pull,
        HashMap::from([("/work/a".to_owned(), false), ("/work/b".to_owned(), true)])
    );
    assert!(!code.auto_pull_for("/work/a"));
    assert!(code.auto_pull_for("/work/b") && code.auto_pull_for("/work/c"));
}

#[test]
fn desktop_services_carry_each_projects_keep_checkout_choice() {
    use crate::chat::{desktop_with_files, DesktopServices, FileStore};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let launch = |projects: Vec<(String, bool)>| {
        let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
        let services = DesktopServices::from(files)
            .with_code(Host::plain())
            .with_code_preferences(CodePreferences::default())
            .with_project_auto_pull(projects);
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
        pulls(run(&mut ui)).len()
    };
    assert_eq!(launch(Vec::new()), 0);
    assert_eq!(launch(vec![("/work/a".into(), false)]), 0);
    assert_eq!(launch(vec![("/work/a".into(), true)]), 1);
}

#[test]
fn apple_settings_opens_the_selected_checkout_and_returns_to_its_directory_row() {
    let mut model = Sidebar::fixture();
    model.projects = vec![
        project("Orchard", "/work/orchard"),
        project("Orchard", "/work/west"),
    ];
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert!(ui.input(PROJECT_LIST, Input::Open(1)));
    assert!(
        ui.node("project-settings-back").is_some(),
        "missing selected checkout settings"
    );
    assert_eq!(label(&ui, "settings-project-folder"), "/work/west");
    assert!(ui.node(START_FOLDER).is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(PROJECT_LIST));
    assert_eq!(ui.node(PROJECT_LIST).unwrap().selected, Some(1));
}

#[cfg(target_os = "macos")]
#[test]
fn projects_clone_grouping_roundtrips_through_a_workspace_copy() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    let original = r#"{"threads":[{"id":"t","title":"Thread","project_name":"","messages":[]}],
        "clone_host_folders":true,"project_start_folder":"/desktop/src"}"#;
    std::fs::write(&source, original).unwrap();
    let mut model = crate::workspace_copy::create_copy(&source, &copy).unwrap();
    model.dock.code.host = Some(Host::new() as Arc<dyn CodeHost>);
    let mut ui = Session::new(model, 1280., 900.);
    settings(&mut ui);
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert!(
        ui.input("settings-clone-host-folders", Input::Activate),
        "Projects omitted clone grouping"
    );
    run(&mut ui);
    drop(ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["clone_host_folders"], false);
    assert_eq!(saved["project_start_folder"], "/desktop/src");
    assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
}

#[cfg(target_os = "macos")]
#[test]
fn projects_clone_form_rejects_blank_input_and_returns_to_the_folder_browser() {
    let host = Host::new();
    let mut ui = open(&host, PROJECTS_LINK);
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    assert!(
        ui.input("project-clone-show", Input::Activate),
        "project picker lacks Clone repository"
    );
    assert_eq!(ui.take_focus(), Some("project-clone-remote"));
    assert!(ui.input("project-clone-remote", Input::Edit("   ".into())));
    assert!(ui.input("project-clone-remote", Input::Activate));
    assert_eq!(label(&ui, "project-clone-error"), "Enter a repository URL.");
    assert!(ui.dismiss_dialog());
    assert!(ui.node("project-clone-remote").is_none());
    assert_eq!(ui.take_focus(), Some("project-path"));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("project-path").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_clone_success_and_dismissed_completion_never_retarget_a_different_picker() {
    for dismissed in [false, true] {
        let home = bruhs_os::BaseDirs::new().unwrap();
        let dir = bruhs_os::temp::tempdir_in(home.home_dir()).unwrap();
        let base = dir.path().canonicalize().unwrap();
        let host = Host::new();
        let mut ui = window(Some(&host));
        assert!(ui.input("draft", Input::Edit("Keep my draft".into())));
        settings(&mut ui);
        assert!(ui.input(PROJECTS_LINK, Input::Activate));
        assert!(ui.input(START_FOLDER, Input::Edit(base.display().to_string())));
        assert!(ui.input("settings-clone-host-folders", Input::Activate));
        assert!(ui.input(ADD_PROJECT, Input::Activate));
        run(&mut ui);
        assert!(ui.input("project-clone-show", Input::Activate));
        let remote = "project-clone-remote";
        assert!(ui.input(remote, Input::Edit("bad".into())));
        assert!(ui.input(remote, Input::Activate));
        run(&mut ui);
        assert_eq!(
            label(&ui, "project-clone-error"),
            "Check the repository address."
        );
        assert_eq!(ui.take_focus(), Some(remote));
        assert!(ui.input(
            remote,
            Input::Edit(" https://example.invalid/team/orchard.git ".into())
        ));
        assert!(ui.input("project-clone-submit", Input::Activate));
        assert!(!enabled(&ui, "project-clone-submit"));
        if dismissed {
            assert!(ui.dismiss_dialog());
            assert!(ui.input("project-crumb", Input::Activate));
        }
        run(&mut ui);
        assert_eq!(*host.chosen.lock().unwrap(), [base.clone(), base.clone()]);
        let model = ui.model();
        let thread = &model.threads[&model.current];
        assert_eq!(thread.draft, "Keep my draft");
        assert_eq!(model.picker.is_some(), dismissed);
        assert_eq!(thread.project.is_none(), dismissed);
        assert!(model
            .projects
            .iter()
            .any(|p| Path::new(&p.path) == base.join("example.invalid/team/orchard")));
        if !dismissed {
            assert_eq!(model.project_name(thread), "orchard");
            assert_eq!(ui.take_focus(), Some("draft"));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn projects_picker_creates_only_the_submitted_child_and_preserves_the_draft() {
    let home = bruhs_os::BaseDirs::new().unwrap();
    let dir = bruhs_os::temp::tempdir_in(home.home_dir()).unwrap();
    let root = dir.path().canonicalize().unwrap();
    let host = Host::new();
    let mut ui = window(Some(&host));
    assert!(ui.input("draft", Input::Edit("Retain this".into())));
    settings(&mut ui);
    assert!(ui.input(PROJECTS_LINK, Input::Activate));
    assert!(ui.input(START_FOLDER, Input::Edit(root.display().to_string())));
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    run(&mut ui);
    let child = root.join("Café 🍊");
    assert!(ui.input("project-path", Input::Edit(child.display().to_string())));
    run(&mut ui);
    assert_eq!(
        spoken(&ui, "use-folder"),
        "Create & Add",
        "missing project creation affordance"
    );
    assert!(!child.exists());
    assert!(ui.input("project-path", Input::Activate));
    run(&mut ui);
    assert!(child.is_dir());
    let model = ui.model();
    let thread = &model.threads[&model.current];
    assert_eq!(thread.draft, "Retain this");
    assert_eq!(
        Path::new(&model.projects[thread.project.unwrap()].path),
        child
    );
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[cfg(target_os = "macos")]
#[test]
fn projects_picker_never_creates_on_cancel_stale_or_unknown_parent() {
    let home = bruhs_os::BaseDirs::new().unwrap();
    let dir = bruhs_os::temp::tempdir_in(home.home_dir()).unwrap();
    let root = dir.path().canonicalize().unwrap();
    let host = Host::new();
    let mut ui = open(&host, PROJECTS_LINK);
    assert!(ui.input(START_FOLDER, Input::Edit(root.display().to_string())));
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    run(&mut ui);
    let child = root.join("missing");
    assert!(ui.input("project-path", Input::Edit(child.display().to_string())));
    assert!(
        ui.node("folder-create").is_some(),
        "creation needs an explicit keyboard hint"
    );
    let Control::Button { action, .. } = &ui.node("use-folder").unwrap().control else {
        panic!("create button missing");
    };
    let stale = action.clone();
    assert!(ui.input(
        "project-path",
        Input::Edit(root.join("replacement").display().to_string())
    ));
    ui.dispatch(stale);
    run(&mut ui);
    assert!(host.chosen.lock().unwrap().is_empty());
    assert!(!child.exists() && !root.join("replacement").exists());
    assert!(ui.input(
        "project-path",
        Input::Edit(child.join("nested").display().to_string())
    ));
    assert!(ui.node("folder-create").is_none());
    run(&mut ui);
    assert!(ui.node("folder-create").is_none());
    assert!(ui.input("project-path", Input::Edit(child.display().to_string())));
    run(&mut ui);
    assert!(ui.node("folder-create").is_some());
    assert!(ui.dismiss_dialog());
    run(&mut ui);
    assert!(!child.exists());
    assert!(host.chosen.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_picker_search_arrows_include_folder_and_clone_sources() {
    let host = Host::new();
    let mut ui = window(Some(&host));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(
        ui.input("project-filter", Input::Down),
        "search arrows skipped project sources"
    );
    assert!(ui.input("project-filter", Input::Down));
    assert!(ui.input("project-filter", Input::Activate));
    assert_eq!(ui.take_focus(), Some("project-clone-remote"));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("project-recents", Input::Activate));
    assert!(ui.input("project-filter", Input::Down));
    assert!(ui.input("project-filter", Input::Activate));
    assert_eq!(ui.take_focus(), Some("project-path"));
    assert!(ui.input("project-path", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(host.chosen.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_folder_tab_extends_common_prefix_then_enters_the_selected_directory() {
    let dir = bruhs_os::temp::tempdir_in(bruhs_os::BaseDirs::new().unwrap().home_dir()).unwrap();
    let root = dir.path().canonicalize().unwrap();
    for name in ["Orchard East", "Orchard West", "Café"] {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let host = Host::new();
    let mut ui = open(&host, PROJECTS_LINK);
    assert!(ui.input(START_FOLDER, Input::Edit(root.display().to_string())));
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    run(&mut ui);
    let tab = Shortcut {
        key: peel::ShortcutKey::Tab,
        primary: false,
        alt: false,
        shift: false,
    };
    let path = "project-path";
    let enter = |name: &str| Input::Edit(root.join(name).display().to_string());
    assert!(ui.input(path, enter("or")));
    assert!(!ui.shortcut(Shortcut { shift: true, ..tab }, Some(path)));
    assert!(
        ui.shortcut(tab, Some(path)),
        "Tab did not complete the common folder prefix"
    );
    assert_eq!(
        field(&ui, path),
        root.join("Orchard ").display().to_string()
    );
    assert!(ui.input(path, Input::Down));
    assert!(ui.input(path, Input::Down));
    assert!(ui.shortcut(tab, Some(path)));
    run(&mut ui);
    assert_eq!(
        field(&ui, path),
        format!("{}/Orchard West/", root.display())
    );
    assert!(ui.input(path, enter("caf")));
    run(&mut ui);
    assert!(ui.shortcut(tab, Some(path)));
    run(&mut ui);
    assert_eq!(field(&ui, path), format!("{}/Café/", root.display()));
    let back = Shortcut {
        key: peel::ShortcutKey::Backspace,
        ..tab
    };
    assert!(!ui.shortcut(back, Some(path)));
    assert!(ui.input(path, Input::Edit(String::new())));
    assert!(ui.shortcut(back, Some(path)));
    assert_eq!(ui.take_focus(), Some("project-filter"));
    assert!(ui.node(path).is_none());
    assert!(host.chosen.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_folder_direct_submit_uses_the_typed_leaf_even_when_a_similar_name_is_selected() {
    let dir = bruhs_os::temp::tempdir_in(bruhs_os::BaseDirs::new().unwrap().home_dir()).unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("Orchard East")).unwrap();
    let host = Host::new();
    let mut ui = open(&host, PROJECTS_LINK);
    assert!(ui.input(START_FOLDER, Input::Edit(root.display().to_string())));
    assert!(ui.input(ADD_PROJECT, Input::Activate));
    run(&mut ui);
    let path = "project-path";
    let project = root.join("Orchard");
    assert!(ui.input(path, Input::Edit(project.display().to_string())));
    assert!(ui.input(path, Input::Down));
    let direct = Shortcut {
        key: peel::ShortcutKey::Enter,
        primary: true,
        alt: false,
        shift: false,
    };
    assert!(
        ui.shortcut(direct, Some(path)),
        "Command-Return did not submit the typed folder"
    );
    run(&mut ui);
    assert_eq!(
        host.chosen.lock().unwrap().as_slice(),
        std::slice::from_ref(&project)
    );
    assert!(project.is_dir());
    let model = ui.model();
    assert_eq!(
        Path::new(&model.projects[model.threads[&model.current].project.unwrap()].path),
        project
    );
}

#[cfg(target_os = "macos")]
#[test]
fn projects_folder_search_filters_source_actions_and_restores_them_when_cleared() {
    let mut ui = window(Some(&Host::new()));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.node("project-clone-show").is_some());
    assert!(ui.input("project-filter", Input::Edit("filtered".into())));
    assert!(
        ui.node("project-clone-show").is_none(),
        "project filter retained unrelated sources"
    );
    assert!(!ui.input("project-filter", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit(String::new())));
    assert!(ui.node("project-clone-show").is_some());
}

#[test]
#[cfg(target_os = "macos")]
fn narrow_source_control_stacks_controls_and_shows_every_word() {
    let mut model = Sidebar::fixture();
    model.dock.code.host = Some(Host::new() as Arc<dyn CodeHost>);
    let mut ui = Session::with_scroll_areas(model, 800., 700.);
    settings(&mut ui);
    assert!(ui.input(SOURCE_LINK, Input::Activate));
    let detail = ui.node("settings-credits-detail").unwrap().bounds;
    assert!((detail.height - 80.).abs() < 0.01, "{detail:?}");
    for (text, control) in [
        ("settings-auto-pull-detail", "settings-auto-pull"),
        ("settings-credits-detail", "settings-delivery-credits"),
        ("settings-merge-detail", "settings-delivery-merge"),
    ] {
        let text = ui.node(text).unwrap().bounds;
        let node = ui.node(control).unwrap();
        assert!(
            node.bounds.y >= text.y + text.height,
            "{control} sits beside its text: {text:?} {:?}",
            node.bounds
        );
        if let Control::Label { .. } = &node.control {
            let letters =
                bruhs_models::num::ToFloatLossy::to_f64_lossy(node.control.name().chars().count());
            assert!(node.bounds.width >= 7.8 * letters, "{control} is clipped");
        }
    }
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "settings-code-scroll")
        .expect("Source control scrolls");
    assert!(area.content_height > area.viewport.height);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_one_line_switch_rows_are_as_tall_as_their_switch() {
    let ui = open(&Host::new(), PROJECTS_LINK);
    let middle = |key| {
        let bounds = ui.node(key).unwrap().bounds;
        bounds.y + bounds.height / 2.
    };
    let apart = middle("settings-clone-title") - middle(START_FOLDER);
    assert!(apart < 55., "the rows sit {apart} points apart");
}

#[test]
fn settings_loading_status_uses_the_menu_text_size() {
    let ui = open(&Host::new(), SOURCE_LINK);
    let Control::Label { text, style, .. } = &ui.node(CREDITS).unwrap().control else {
        panic!("a loading status")
    };
    assert_eq!(text, "Loading…");
    assert_eq!(style.as_ref().unwrap().text.size, 14);
}

#[test]
fn settings_controls_keep_their_size_when_the_page_is_a_little_narrow() {
    let mut ui = open(&Host::new(), SOURCE_LINK);
    run(&mut ui);
    for width in [1280., 960., 880.] {
        ui.resize(width, 2400.);
        let menu = ui.node(MERGE).unwrap().bounds.width.round();
        assert_eq!(menu, 318., "the menu is {menu} wide at {width} points");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_source_control_wraps_a_long_title() {
    let mut ui = open(&Host::new(), SOURCE_LINK);
    ui.resize(480., 2400.);
    let title = ui.node("settings-credits-title").unwrap().bounds;
    let detail = ui.node("settings-credits-detail").unwrap().bounds;
    assert_eq!(title.height, 40., "a long title is cut to one line");
    assert!(detail.y >= title.y + title.height);
    let merge = ui.node("settings-merge-title").unwrap().bounds;
    assert_eq!(merge.height, 20.);
}

#[cfg(target_os = "macos")]
#[test]
fn a_little_narrow_source_control_shows_the_whole_description() {
    let mut ui = open(&Host::new(), SOURCE_LINK);
    for (width, height) in [(1280., 40.), (920., 60.)] {
        ui.resize(width, 2400.);
        let detail = ui.node("settings-credits-detail").unwrap().bounds;
        assert_eq!(detail.height, height, "the text is cut at {width}");
    }
}
