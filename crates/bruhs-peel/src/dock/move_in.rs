use super::*;
use bruhs_models::{
    agent::DEFAULT_AGENT_MODEL, crew::BruhDraft, imports::*, logic::portable::ImportSource,
    EpochMs, Uuid,
};
use std::{path::PathBuf, sync::Arc};
mod service;
pub use service::MoveInHost;
use service::{Crew, Plan, Receipt};
#[cfg(test)]
pub(crate) mod tests;
mod view;

const READ: Key = "move-in-scan";
const LOAD: Key = "move-in-crew";
const WRITE: Key = "move-in-apply";
const FOLDER_FIELD: Key = "move-in-folder";
const PERSONAS: Key = "move-in-personas";
const ANSWER: Key = "move-in-answer";

#[derive(Clone)]
pub(crate) enum Edit {
    Welcome,
    Go(Destination),
    Tab(MoveInTab),
    Folder(String),
    Choose,
    Chosen(u64, Result<Vec<PathBuf>, String>),
    Scan,
    Scanned(Result<Arc<AgentScan>, String>),
    Cycle,
    ChoosePersona(u64),
    Copy,
    Answer(String),
    Target,
    Load,
    Loaded(Result<Arc<Crew>, String>),
    Make,
    Name(String),
    Job(String),
    Submit,
    Saved(Result<Arc<Receipt>, String>),
    OpenBruh(String),
    Back,
    Close,
}

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Agents,
    Project,
    Phone,
    Thread,
    Move,
}

fn edit(change: Edit) -> Action {
    action(Event::MoveIn(change))
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_move_in(mut self, host: impl MoveInHost + 'static, welcome: bool) -> Self {
        self.move_in = Some((Arc::new(host), welcome));
        self
    }
}

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) host: Option<Arc<dyn MoveInHost>>,
    welcome: Option<Key>,
    form: Option<Form>,
    serial: u64,
}

impl Picker {
    pub(super) fn open(&self) -> bool {
        self.welcome.is_some() || self.form.is_some()
    }
    pub(crate) fn first_focus(&self) -> Key {
        if self.welcome.is_some() {
            "welcome-close"
        } else {
            "draft"
        }
    }
}

impl Dock {
    pub(crate) fn dialog_shortcut(
        &self,
        key: peel::Shortcut,
        focus: Option<peel::ShortcutFocus>,
    ) -> Option<Action> {
        if focus.is_some_and(|f| f.key == ANSWER)
            && key.primary
            && !key.alt
            && !key.shift
            && key.key == peel::ShortcutKey::Enter
        {
            let form = self.move_in.form.as_ref()?;
            return (form.tab == MoveInTab::ByPrompt
                && form.creation.is_none()
                && form.person().is_some())
            .then(|| edit(Edit::Submit));
        }
        self.record_key(key, focus)
    }
}

#[derive(Default)]
struct Pane {
    first: u64,
    folder: String,
    scan: Option<Arc<AgentScan>>,
    index: usize,
}

struct Form {
    origin: Key,
    tab: MoveInTab,
    panes: [Pane; 2],
    loading: bool,
    picking: Option<u64>,
    crew: Option<Arc<Crew>>,
    fetching: bool,
    target: Option<String>,
    answer: String,
    heading: String,
    creation: Option<(String, ImportPrefill)>,
    status: String,
    saving: bool,
    receipt: Option<Arc<Receipt>>,
    serial: u64,
}
impl Form {
    fn pane(&self) -> &Pane {
        &self.panes[usize::from(self.tab == MoveInTab::Hermes)]
    }
    fn pane_mut(&mut self) -> &mut Pane {
        &mut self.panes[usize::from(self.tab == MoveInTab::Hermes)]
    }
    fn source(&self) -> Option<ImportSource> {
        match self.tab {
            MoveInTab::OpenClaw => Some(ImportSource::OpenClaw),
            MoveInTab::Hermes => Some(ImportSource::Hermes),
            MoveInTab::ByPrompt => None,
        }
    }
    fn selected(&self) -> Option<&PersonaCandidate> {
        let pane = self.pane();
        pane.scan.as_ref()?.personas.get(pane.index)
    }
    fn person(&self) -> Option<&service::Person> {
        let id = self.target.as_deref()?;
        self.crew.as_ref()?.people.iter().find(|p| p.id == id)
    }
    fn scan(&mut self, host: Arc<dyn MoveInHost>, cx: &mut Context<Action>) {
        let Some(source) = self.source() else { return };
        self.loading = true;
        self.status.clear();
        let pane = self.pane_mut();
        pane.scan = None;
        pane.index = 0;
        let path = pane.folder.trim().to_string();
        cx.latest(READ, move || {
            let result = host
                .scan(source, (!path.is_empty()).then_some(path.as_str()))
                .and_then(|scan| {
                    if scan
                        .personas
                        .iter()
                        .any(|p| p.source != source || p.name.trim().is_empty())
                    {
                        return Err("Invalid persona data. Select another folder.".into());
                    }
                    Ok(Arc::new(scan))
                });
            edit(Edit::Scanned(result))
        });
    }

    fn load(&mut self, host: Arc<dyn MoveInHost>, cx: &mut Context<Action>) {
        self.fetching = true;
        self.crew = None;
        self.status.clear();
        cx.latest(LOAD, move || {
            edit(Edit::Loaded(Crew::read(host.as_ref()).map(Arc::new)))
        });
    }

    fn tab(&mut self, tab: MoveInTab, host: Arc<dyn MoveInHost>, cx: &mut Context<Action>) {
        cx.cancel(READ);
        cx.cancel(LOAD);
        self.tab = tab;
        self.status.clear();
        self.loading = false;
        self.fetching = false;
        self.picking = None;
        if tab == MoveInTab::ByPrompt {
            self.load(host, cx);
            cx.focus(ANSWER);
        } else {
            if self.pane().scan.is_none() {
                self.scan(host, cx);
            }
            cx.focus(FOLDER_FIELD);
        }
    }

    fn make(&mut self, host: Arc<dyn MoveInHost>, cx: &mut Context<Action>) {
        let prefill = if self.tab == MoveInTab::ByPrompt {
            match prefill_for_answer(&self.answer, &self.heading) {
                Ok(Some(prefill)) => prefill,
                Ok(None) => ImportPrefill {
                    draft: BruhDraft {
                        name: String::new(),
                        instructions: String::new(),
                        model: DEFAULT_AGENT_MODEL.into(),
                        effort: None,
                    },
                    memory: String::new(),
                    lines: Vec::new(),
                },
                Err(e) => {
                    self.status = e.into();
                    return;
                }
            }
        } else if let Some(selected) = self.selected() {
            prefill_from_persona(selected)
        } else {
            return;
        };
        self.creation = Some((Uuid::new_v4().to_string(), prefill));
        self.load(host, cx);
        cx.focus("move-in-name");
    }
}

impl Sidebar {
    pub(crate) fn install_imports(
        &mut self,
        imports: Option<Arc<dyn crate::chat::thread_import::Host>>,
        move_in: Option<(Arc<dyn MoveInHost>, bool)>,
    ) {
        self.dock.imports.host = imports;
        if let Some((host, welcome)) = move_in {
            self.dock.move_in.host = Some(host);
            if welcome && self.can_move_in() {
                self.dock.move_in.welcome = Some("draft");
            }
        }
    }
    pub(crate) fn can_move_in(&self) -> bool {
        self.dock.move_in.host.is_some() && self.live.is_some() && self.can_capture()
    }
    pub(crate) fn open_move_in(
        &mut self,
        origin: Key,
        suggestion: Option<MemorySuggestion>,
        cx: &mut Context<Action>,
    ) {
        if !self.can_move_in() {
            return;
        }
        let picker = &mut self.dock.move_in;
        let Some(host) = picker.host.clone() else {
            return;
        };
        picker.serial += 1;
        let (tab, answer, heading) = if let Some(memory) = suggestion {
            (
                MoveInTab::ByPrompt,
                without_hidden_chars(&memory.text),
                export_memory_from(memory.source),
            )
        } else {
            let date = bruhs_ui::calendar::wall_clock_from_instant(
                EpochMs::now().as_millis(),
                bruhs_ui::calendar::local_offset_minutes_east,
            )
            .map_or_else(|| "today".into(), |d| d.format("%Y-%m-%d").to_string());
            (MoveInTab::OpenClaw, String::new(), moved_in_from(&date))
        };
        let mut form = Form {
            origin,
            tab,
            panes: Default::default(),
            loading: false,
            picking: None,
            crew: None,
            fetching: false,
            target: None,
            answer,
            heading,
            creation: None,
            status: String::new(),
            saving: false,
            receipt: None,
            serial: picker.serial,
        };
        form.tab(tab, host, cx);
        picker.form = Some(form);
    }

    fn welcome_destination(&mut self, destination: Destination, cx: &mut Context<Action>) {
        let Some(origin) = self.dock.move_in.welcome.take() else {
            return;
        };
        let origin = match self.dock.overlay {
            Overlay::Settings(key) => key,
            _ => origin,
        };
        self.dock.settings.leave_about(cx);
        self.dock.overlay = Overlay::Closed;
        match destination {
            Destination::Agents | Destination::Phone => {
                self.show_appearance(origin, cx);
                let page = if matches!(destination, Destination::Agents) {
                    settings::PROVIDERS
                } else {
                    settings::SHARING
                };
                self.edit_settings(settings::Edit::Section(page), cx);
            }
            Destination::Project => cx.emit(Action::Projects),
            Destination::Thread => cx.emit(self.import_thread(Some(origin))),
            Destination::Move => self.open_move_in(origin, None, cx),
        }
    }

    pub(super) fn move_in_event(&mut self, change: Edit, cx: &mut Context<Action>) {
        match change {
            Edit::Welcome if matches!(self.dock.overlay, Overlay::Settings(_)) => {
                self.dock.move_in.welcome = Some("about-open-welcome");
                cx.focus("welcome-close");
                return;
            }
            Edit::Go(destination) => return self.welcome_destination(destination, cx),
            Edit::OpenBruh(id) => {
                if self.crew_available()
                    && self
                        .dock
                        .move_in
                        .form
                        .as_ref()
                        .and_then(|form| form.receipt.as_ref())
                        .is_some_and(|receipt| receipt.id == id)
                {
                    self.dock.move_in.form = None;
                    self.open_bruh(id, cx);
                }
                return;
            }
            Edit::Close if self.dock.move_in.welcome.is_some() => {
                if let Some(origin) = self.dock.move_in.welcome.take() {
                    cx.focus(origin)
                }
                return;
            }
            _ => {}
        }
        let writable = self.dock.library.writable
            && self
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store());
        let picker = &mut self.dock.move_in;
        let (Some(host), Some(form)) = (picker.host.clone(), picker.form.as_mut()) else {
            return;
        };
        match change {
            Edit::Saved(result) if form.saving => {
                form.saving = false;
                match result {
                    Ok(receipt) => {
                        form.receipt = Some(receipt);
                        cx.focus("move-in-close");
                    }
                    Err(e) => {
                        form.status = e;
                        cx.focus("move-in-refresh");
                    }
                }
            }
            _ if form.saving => {}
            Edit::Close => {
                cx.cancel(READ);
                cx.cancel(LOAD);
                cx.focus_first_available(vec![form.origin, self.dock.page.focus(), "apps"]);
                picker.form = None;
            }
            _ if form.receipt.is_some() => {}
            Edit::Tab(tab) => form.tab(tab, host, cx),
            Edit::Folder(text) => {
                cx.cancel(READ);
                form.loading = false;
                form.status.clear();
                let pane = form.pane_mut();
                pane.folder = text;
                pane.scan = None;
            }
            Edit::Choose => {
                picker.serial += 1;
                let id = picker.serial;
                if cx.pick_folder("Choose agent folder", move |files| {
                    edit(Edit::Chosen(id, files.map_err(|e| e.to_string())))
                }) {
                    form.picking = Some(id);
                } else {
                    form.status = "The folder chooser is unavailable.".into();
                }
            }
            Edit::Chosen(id, result) if form.picking == Some(id) => {
                form.picking = None;
                match result {
                    Ok(paths) => {
                        if let Some(path) = paths.first() {
                            if let Some(path) = path.to_str() {
                                form.pane_mut().folder = path.to_owned();
                                form.scan(host, cx);
                            } else {
                                form.status = "Choose a folder with a readable name.".into();
                            }
                        }
                    }
                    Err(error) => form.status = error,
                }
            }
            Edit::Scan => form.scan(host, cx),
            Edit::Scanned(result) => {
                form.loading = false;
                match result {
                    Ok(scan) => {
                        let pane = form.pane_mut();
                        pane.first = picker.serial;
                        picker.serial += scan.personas.len() as u64;
                        pane.scan = Some(scan);
                    }
                    Err(e) => form.status = e,
                }
            }
            Edit::ChoosePersona(id) if form.creation.is_none() && form.source().is_some() => {
                let pane = form.pane_mut();
                let Some(index) = id
                    .checked_sub(pane.first)
                    .and_then(|value| usize::try_from(value).ok())
                else {
                    return;
                };
                if let Some(candidate) =
                    pane.scan.as_ref().and_then(|scan| scan.personas.get(index))
                {
                    pane.index = index;
                    cx.announce(&format!(
                        "Selected {}",
                        without_hidden_chars(&candidate.name)
                    ));
                }
            }
            Edit::Cycle => {
                let pane = form.pane_mut();
                if let Some(n) = pane
                    .scan
                    .as_ref()
                    .map(|scan| scan.personas.len())
                    .filter(|n| *n > 0)
                {
                    pane.index = (pane.index + 1) % n;
                    if cfg!(target_os = "macos") {
                        cx.select(PERSONAS, pane.first + pane.index as u64);
                    }
                }
            }
            Edit::Copy => {
                form.status = if cx.copy_text(MOVE_IN_PROMPT) {
                    COPIED
                } else {
                    "Couldn’t copy the prompt."
                }
                .into();
            }
            Edit::Answer(text) => {
                form.answer = text;
                form.status.clear();
            }
            Edit::Target => {
                if let Some(crew) = &form.crew {
                    let next = crew
                        .people
                        .iter()
                        .position(|p| Some(&p.id) == form.target.as_ref())
                        .map_or(0, |i| i + 1);
                    form.target = crew
                        .people
                        .get(next)
                        .or_else(|| crew.people.first())
                        .map(|p| p.id.clone());
                }
                form.status.clear();
            }
            Edit::Load => form.load(host, cx),
            Edit::Loaded(result) => {
                form.fetching = false;
                match result {
                    Ok(crew) => {
                        if form.target.is_none() {
                            form.target = crew.people.first().map(|p| p.id.clone());
                        }
                        form.crew = Some(crew);
                    }
                    Err(error) => form.status = error,
                }
            }
            Edit::Make => form.make(host, cx),
            Edit::Name(name) => {
                if let Some((_, prefill)) = &mut form.creation {
                    prefill.draft.name = name;
                }
            }
            Edit::Job(job) => {
                if let Some((_, prefill)) = &mut form.creation {
                    prefill.draft.instructions = job;
                }
            }
            Edit::Back => {
                form.creation = None;
                form.tab(form.tab, host, cx);
            }
            Edit::Submit if form.crew.is_some() && writable => {
                let plan = match Plan::build(form) {
                    Ok(p) => p,
                    Err(e) => {
                        form.status = e;
                        return;
                    }
                };
                form.status.clear();
                form.saving = cx.submit(WRITE, move || {
                    edit(Edit::Saved(plan.run(host.as_ref()).map(Arc::new)))
                });
                if !form.saving {
                    form.status = "Another change is pending.".into();
                }
            }
            _ => {}
        }
    }
}
