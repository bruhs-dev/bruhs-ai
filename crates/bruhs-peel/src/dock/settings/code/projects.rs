use super::*;
use crate::{folds::CheckoutMode, panel::scripts, terminal};
use bruhs_models::logic::project_action::ProjectAction;

mod commands;
pub(super) mod icon;

pub(super) const BACK: Key = "project-settings-back";
pub(super) const PROJECT_NAME: Key = "settings-project-name";
pub(super) const ACTIONS: Key = "settings-project-actions";
pub(super) const ADD: Key = "settings-project-action-add-button";
pub(super) const OPTIONS: Key = "settings-project-rules";
pub(super) const RULES: [(Option<CheckoutMode>, &str); 4] = [
    (None, "Use global default"),
    (Some(CheckoutMode::Repository), "Group by repository"),
    (
        Some(CheckoutMode::RepositoryPath),
        "Group by repository path",
    ),
    (Some(CheckoutMode::Separate), "Keep separate"),
];
pub(super) const GROUP: Key = "settings-project-grouping-override";
const CHECK: Key = "settings-verify-checkout";

#[derive(Clone)]
pub(crate) enum Event {
    Open(u64),
    Icon(icon::Command),
    Back,
    Name(String),
    Rename(u64),
    Group(u64),
    Rule(u64),
    CloseRules,
    Pick(u64),
    Add(u64),
    Edit(u64),
    Remove(u64),
    Run(u64),
    Preview(u64),
    Terminal(u64),
    Checked(u64, Result<String, String>),
}

pub(super) fn action(event: Event) -> Action {
    change(Change::Project(event))
}

struct Launch {
    token: u64,
    thread: u64,
    cwd: String,
    script: Option<ProjectAction>,
}

pub(in crate::dock::settings) struct Detail {
    index: usize,
    pub(super) path: String,
    pub(super) name: String,
    pub(super) title: String,
    pub(super) draft: String,
    pub(super) error: Option<String>,
    pub(super) first: u64,
    pub(super) selected: usize,
    book: Option<Arc<scripts::Book>>,
    slots: Vec<commands::Slot>,
    editor_origin: Key,
    editor: Option<scripts::Form>,
    pub(super) choosing: bool,
    launch: Option<Launch>,
    pub(super) icon: Option<icon::Editor>,
}

impl Detail {
    pub(in crate::dock::settings) fn back(&self) -> Action {
        action(if self.choosing {
            Event::CloseRules
        } else if let Some(icon) = &self.icon {
            Event::Icon(icon::Command::Toggle(icon.generation))
        } else {
            Event::Back
        })
    }
    pub(super) fn local(&self) -> &[ProjectAction] {
        self.actions(&self.path)
    }
    fn actions(&self, path: &str) -> &[ProjectAction] {
        self.book
            .as_ref()
            .and_then(|book| book.get(path))
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn all(&self) -> impl Iterator<Item = &ProjectAction> {
        self.local().iter().chain(self.actions(""))
    }
    pub(super) fn key(&self) -> u64 {
        self.first + self.selected as u64
    }
    pub(super) fn busy(&self) -> bool {
        self.launch.is_some()
    }
    pub(super) fn current(&self, app: &Sidebar) -> bool {
        matches!(app.dock.overlay, Overlay::Settings(_))
            && app.dock.settings.code == Some(Page::Projects)
            && app
                .projects
                .get(self.index)
                .is_some_and(|p| p.path == self.path && p.name == self.name)
            && app
                .dock
                .board
                .checkout_title(&self.path)
                .unwrap_or_default()
                == self.title
    }
    pub(super) fn writable(&self, app: &Sidebar) -> bool {
        self.current(app)
            && app.workspace_copy.is_none()
            && app
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store() && !live.failed_save())
            && Path::new(&self.path).is_absolute()
            && !self.path.chars().any(char::is_control)
    }
    pub(super) fn scripts_ready(&self, app: &Sidebar) -> bool {
        !app.panel.scripts.invalid
            && match (&self.book, &app.panel.scripts.book) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
    pub(super) fn can_run(&self, app: &Sidebar) -> bool {
        app.terminal.available() && app.trust.host.is_some()
    }
    pub(super) fn can_preview(&self, app: &Sidebar) -> bool {
        self.all()
            .nth(self.selected)
            .is_some_and(|a| Self::preview_available(app, a))
    }
    pub(super) fn preview_available(app: &Sidebar, script: &ProjectAction) -> bool {
        cfg!(target_os = "macos")
            && app.panel.available()
            && script
                .preview_url
                .as_deref()
                .is_some_and(scripts::valid_url)
    }
    fn bind(&mut self, app: &mut Sidebar) {
        self.book.clone_from(&app.panel.scripts.book);
        self.bind_commands();
        let count = self.all().count();
        self.selected = self.selected.min(count.saturating_sub(1));
        self.first = app.dock.code.project_generation + 1;
        app.dock.code.project_generation = self.first + count as u64;
    }
    fn verify(
        &mut self,
        app: &mut Sidebar,
        script: Option<ProjectAction>,
        cx: &mut Context<Action>,
    ) {
        if !self.can_run(app) {
            return;
        }
        if script
            .as_ref()
            .is_some_and(|s| !scripts::single_line(&s.name) || !scripts::single_line(&s.command))
        {
            self.error = Some("Check the project action name and command.".into());
            return;
        }
        let (cwd, verify) = match app.settings_checkout(&self.path) {
            Ok(request) => request,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        app.dock.code.project_generation += 1;
        let token = app.dock.code.project_generation;
        self.launch = Some(Launch {
            token,
            thread: app.threads[&app.current].key,
            cwd,
            script,
        });
        cx.latest(CHECK, move || action(Event::Checked(token, verify())));
    }

    fn finish(
        &mut self,
        app: &mut Sidebar,
        result: Result<String, String>,
        cx: &mut Context<Action>,
    ) -> bool {
        let Some(request) = self.launch.take() else {
            return false;
        };
        let cwd = match result {
            Ok(path) => path,
            Err(e) => {
                self.error = Some(e);
                return false;
            }
        };
        if !self.can_run(app)
            || !self.writable(app)
            || request.thread != app.threads[&app.current].key
            || cwd != request.cwd
            || !app
                .settings_checkout(&self.path)
                .is_ok_and(|(path, _)| path == cwd)
            || request.script.is_some() && !self.scripts_ready(app)
        {
            self.error = Some("Checkout changed. Reopen the project and try again.".into());
            return false;
        }
        let mut location = terminal::Location {
            cwd: Some(cwd),
            project: Some(self.name.clone()),
            ..Default::default()
        };
        let mut owner = None;
        let mut preview = None;
        if let Some(script) = request.script {
            owner = (script.lifecycle.stop_on_settle
                && app.threads[&app.current].reply.settings_path() == self.path)
                .then_some(request.thread);
            location.title = Some(script.name);
            location.script = Some(script.command);
            if script.auto_open_preview
                && !app.panel.scripts.suppress_preview
                && self.can_preview(app)
            {
                preview = script.preview_url;
            }
        }
        app.close_project_settings(cx);
        app.dock.page = crate::dock::Page::Terminal;
        app.compact_detail = true;
        app.terminal_event(terminal::Event::Script(location, owner), cx);
        if let Some(url) = preview {
            app.dock.page = crate::dock::Page::Chat;
            app.settings_script_preview(url, cx);
        }
        true
    }
}

impl Sidebar {
    fn close_project_settings(&mut self, cx: &mut Context<Action>) {
        self.dock.settings.leave_about(cx);
        self.dock.overlay = Overlay::Closed;
        self.dock.settings = Settings::default();
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
    }

    pub(super) fn edit_project_settings(&mut self, event: Event, cx: &mut Context<Action>) {
        if !matches!(self.dock.overlay, Overlay::Settings(_))
            || self.dock.settings.code != Some(Page::Projects)
        {
            return;
        }
        if let Event::Open(id) = event {
            if self.dock.settings.project.is_some() {
                return;
            }
            let Ok(index) = usize::try_from(id) else {
                return;
            };
            let Some(p) = self.projects.get(index).filter(|p| !p.path.is_empty()) else {
                return;
            };
            let title = self
                .dock
                .board
                .checkout_title(&p.path)
                .unwrap_or_default()
                .to_owned();
            let mut detail = Box::new(Detail {
                index,
                path: p.path.clone(),
                name: p.name.clone(),
                draft: title.clone(),
                title,
                error: None,
                first: 0,
                selected: 0,
                book: None,
                slots: Vec::new(),
                editor_origin: ADD,
                editor: None,
                choosing: false,
                launch: None,
                icon: None,
            });
            detail.bind(self);
            self.dock.settings.project = Some(detail);
            cx.focus(BACK);
            return;
        }
        let Some(mut d) = self.dock.settings.project.take() else {
            return;
        };
        match event {
            _ if d.editor.is_some() => {}
            Event::Back => {
                cx.cancel(CHECK);
                cx.cancel(icon::LOAD);
                if d.current(self) {
                    cx.select(view::PROJECT_LIST, d.index as u64);
                }
                cx.focus(view::PROJECT_LIST);
                return;
            }
            Event::Checked(token, result)
                if d.launch.as_ref().is_some_and(|req| req.token == token) =>
            {
                if d.finish(self, result, cx) {
                    return;
                }
            }
            Event::Icon(cmd) if cfg!(target_os = "macos") => d.edit_icon(self, cmd, cx),
            _ if d.busy()
                || !d.current(self)
                || d.icon.as_ref().is_some_and(|icon| icon.loading) => {}
            _ if d.choosing
                && !matches!(event, Event::Group(_) | Event::Rule(_) | Event::CloseRules) => {}
            Event::Pick(id) if d.slots.is_empty() => {
                if let Some(i) = id
                    .checked_sub(d.first)
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|i| *i < d.all().count())
                {
                    d.selected = i;
                    cx.select(ACTIONS, id);
                    cx.focus(ACTIONS);
                }
            }
            _ if !d.writable(self) => {}
            Event::Name(text) => {
                d.draft = text;
                d.error = None;
            }
            Event::Rename(id) if id == d.first => {
                let title = d.draft.trim();
                if title.chars().any(char::is_control) {
                    d.error = Some("Enter a single-line project name.".into());
                } else {
                    let checkouts = self.dock.board.checkout_preferences();
                    if title.is_empty() {
                        checkouts.titles.remove(&d.path);
                    } else {
                        checkouts.titles.insert(d.path.clone(), title.to_owned());
                    }
                    d.title = title.into();
                    d.draft.clone_from(&d.title);
                    self.refresh();
                    self.schedule_checkpoint(cx, false);
                    cx.focus(PROJECT_NAME);
                }
            }
            Event::Group(id) if id == d.first => {
                d.icon = None;
                d.choosing = !d.choosing;
                cx.focus(if d.choosing { OPTIONS } else { GROUP });
            }
            Event::CloseRules if d.choosing => {
                d.choosing = false;
                cx.focus(GROUP);
            }
            Event::Rule(id) if d.choosing => {
                if let Some((value, _)) = id
                    .checked_sub(d.first)
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|i| RULES.get(i))
                {
                    let rules = &mut self.dock.board.checkout_preferences().grouping.overrides;
                    if let Some(mode) = value {
                        rules.insert(d.path.clone(), *mode);
                    } else {
                        rules.remove(&d.path);
                    }
                    self.regroup_checkout(&d.path, cx);
                    self.schedule_checkpoint(cx, false);
                    d.choosing = false;
                    cx.focus(GROUP);
                }
            }
            Event::Terminal(id) if id == d.first => d.verify(self, None, cx),
            _ if !d.scripts_ready(self) => {}
            Event::Add(id) if id == d.first => {
                d.editor = Some(scripts::Form::new(None));
                cx.focus("script-name");
            }
            Event::Remove(_) if d.slots.is_empty() => {}
            Event::Edit(id) | Event::Remove(id) if d.select_command(id) => {
                if let Some(script) = d.local().get(d.selected).cloned() {
                    let mut form = scripts::Form::new(Some(script));
                    let keys = d.keys(d.selected);
                    if matches!(event, Event::Remove(_)) {
                        d.editor_origin = keys.expect("direct command").remove;
                        form.ask_delete();
                        cx.focus("script-cancel");
                    } else {
                        d.editor_origin = keys.map_or("settings-project-edit", |keys| keys.edit);
                        cx.focus("script-name");
                    }
                    d.editor = Some(form);
                }
            }
            Event::Run(id) if d.select_command(id) => {
                let script = d.all().nth(d.selected).cloned();
                if let Some(script) = script {
                    d.verify(self, Some(script), cx);
                }
            }
            Event::Preview(id) if d.select_command(id) && d.can_preview(self) => {
                if let Some(url) = d.all().nth(d.selected).and_then(|s| s.preview_url.clone()) {
                    self.close_project_settings(cx);
                    self.dock.page = crate::dock::Page::Chat;
                    self.settings_script_preview(url, cx);
                    return;
                }
            }
            _ => {}
        }
        self.dock.settings.project = Some(d);
    }

    pub(in crate::dock::settings) fn project_settings_dialog(
        &self,
        bounds: Rect,
    ) -> Option<Dialog<Action>> {
        self.dock
            .settings
            .project
            .as_ref()?
            .editor
            .as_ref()
            .map(|form| form.dialog(bounds))
    }
    pub(crate) fn editing_settings_action(&self) -> bool {
        self.dock
            .settings
            .project
            .as_ref()
            .is_some_and(|d| d.editor.is_some())
    }
    pub(crate) fn edit_settings_action(&mut self, cmd: scripts::Command, cx: &mut Context<Action>) {
        let Some(mut d) = self.dock.settings.project.take() else {
            return;
        };
        if let Some(mut form) = d.editor.take() {
            use scripts::Command::*;
            match cmd {
                Back | Close => cx.focus(if form.existing() {
                    d.editor_origin
                } else {
                    ADD
                }),
                Save | Delete if !d.writable(self) || !d.scripts_ready(self) => {
                    d.error = Some("Project actions changed. Reopen this project.".into());
                    cx.focus(BACK);
                }
                Save | Delete
                    if self.save_script_form(&mut form, &d.path, matches!(cmd, Delete), cx) =>
                {
                    d.bind(self);
                    if let Some(index) = d.local().iter().position(|item| item.id == form.id()) {
                        d.selected = index;
                    }
                    d.focus_command(cx);
                }
                _ => {
                    form.update(cmd);
                    d.editor = Some(form);
                }
            }
        }
        self.dock.settings.project = Some(d);
    }
}
