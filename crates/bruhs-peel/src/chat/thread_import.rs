use super::{Action, AgentProvider, DesktopServices, Sidebar};
use crate::{appearance, dock};
use bruhs_models::{
    imports::{import_key, ImportJobState},
    logic::portable::{ImportCandidate, ImportSource, ImportedThread},
};
use peel::{Context, Key, Rows};
use std::{path::PathBuf, sync::Arc, time::Duration};

mod review;
use review::Review;
#[cfg(test)]
pub(super) mod tests;
mod view;

const READ: Key = "thread-import-read";
const QUERY: Key = "thread-import-query";
const LIST: Key = "thread-import-list";

pub trait Host: Send + Sync {
    fn list(&self, source: ImportSource, query: &str) -> Result<Vec<ImportCandidate>, String>;
    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String>;
    fn read(&self, paths: Vec<PathBuf>) -> Result<Arc<dyn Batch>, String>;
}

pub trait Batch: Send + Sync {
    fn poll(&self) -> Result<ImportJobState, String>;
    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String>;
}

impl DesktopServices {
    #[must_use]
    pub fn with_thread_imports(mut self, reader: impl Host + 'static) -> Self {
        self.imports = Some(Arc::new(reader));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Edit {
    Open(Key),
    Source(Option<ImportSource>),
    Query(String),
    Refresh,
    Listed(Result<Arc<[ImportCandidate]>, String>),
    Pick(bool),
    Selected(u64, Result<Vec<PathBuf>, String>),
    Reading(Result<Arc<dyn Batch>, String>),
    Poll,
    Progress(Result<Arc<ImportJobState>, String>),
    Review(u64),
    Loaded(Result<Arc<Review>, String>),
    Back,
    Import(u64),
    Memory(u64),
    NextMemory,
    Cancel,
}

fn edit(event: Edit) -> Action {
    Action::Dock(dock::Event::Import(event))
}

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) host: Option<Arc<dyn Host>>,
    form: Option<Form>,
    serial: u64,
}

impl Picker {
    pub(crate) fn open(&self) -> bool {
        self.form.is_some()
    }
}

#[derive(Default)]
struct Form {
    origin: Key,
    source: Option<ImportSource>,
    query: String,
    picking: Option<u64>,
    batch: Option<Arc<dyn Batch>>,
    candidates: Arc<[ImportCandidate]>,
    memory: std::collections::VecDeque<bruhs_models::imports::MemorySuggestion>,
    visible: Vec<usize>,
    rows: Rows,
    first: u64,
    loading: bool,
    notice: String,
    review: Option<Arc<Review>>,
}

impl Form {
    fn begin(&mut self, text: &str) {
        self.review = None;
        self.rows = Rows::default();
        self.visible.clear();
        self.loading = true;
        self.notice = text.into();
    }

    fn failed(&mut self, message: String) {
        self.loading = false;
        self.notice = message;
    }

    fn listed(&mut self, live: &super::Live, serial: &mut u64, cx: &mut Context<Action>) {
        self.loading = false;
        let query = self.query.trim().to_lowercase();
        let mut seen = std::collections::HashSet::new();
        let known = live.known_imports();
        self.visible = self
            .candidates
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let matches_source = self
                    .source
                    .map_or_else(|| c.source.is_export(), |s| c.source == s);
                (matches_source
                    && !c.id.is_empty()
                    && !known.contains(&import_key(c.source, &c.id))
                    && !c.session_id.as_ref().is_some_and(|id| known.contains(id))
                    && seen.insert((c.source, &c.id))
                    && (query.is_empty()
                        || self.source.is_some()
                        || c.title.to_lowercase().contains(&query)
                        || c.source.label().to_lowercase().contains(&query)))
                .then_some(i)
            })
            .collect();
        self.first = *serial + 1;
        *serial = self.first + self.visible.len() as u64;
        self.rows = self.results();
        if !self.visible.is_empty() {
            cx.select(LIST, self.first);
        }
    }

    fn refresh(
        &mut self,
        host: Arc<dyn Host>,
        live: &super::Live,
        serial: &mut u64,
        cx: &mut Context<Action>,
    ) {
        self.review = None;
        if let Some(source) = self.source {
            let query = self.query.clone();
            self.begin("Reading local history…");
            cx.latest(READ, move || {
                edit(Edit::Listed(host.list(source, &query).map(Into::into)))
            });
        } else {
            self.listed(live, serial, cx);
        }
    }
}

impl super::Live {
    fn known_imports(&self) -> std::collections::HashSet<String> {
        self.conversations
            .values()
            .flat_map(|state| {
                [
                    state.session.clone(),
                    state.import_key.as_deref().map(str::to_owned),
                ]
            })
            .flatten()
            .collect()
    }
}

impl Sidebar {
    pub(crate) fn can_import_thread(&self) -> bool {
        self.dock.imports.host.is_some() && self.live.is_some() && self.can_capture()
    }

    pub(crate) fn import_thread(&self, focus: Option<Key>) -> Action {
        edit(Edit::Open(focus.unwrap_or(self.dock.page.focus())))
    }

    pub(crate) fn import_event(&mut self, event: Edit, cx: &mut Context<Action>) {
        if matches!(event, Edit::Open(_)) && !self.can_import_thread() {
            return;
        }
        if let Edit::Import(id) = event {
            self.commit_import(id, cx);
            return;
        }
        let picker = &mut self.dock.imports;
        let (Some(host), Some(live)) = (picker.host.clone(), self.live.as_ref()) else {
            return;
        };
        if let Edit::Open(origin) = event {
            let mut form = Form {
                origin,
                source: Some(ImportSource::ClaudeCode),
                ..Default::default()
            };
            form.refresh(host, live, &mut picker.serial, cx);
            picker.form = Some(form);
            cx.focus(QUERY);
            return;
        }
        let Some(form) = picker.form.as_mut() else {
            return;
        };
        match event {
            Edit::Memory(id) if id == form.first && !form.loading && form.review.is_none() => {
                let Some(suggestion) = form.memory.pop_front() else {
                    return;
                };
                let origin = form.origin;
                cx.cancel(READ);
                picker.form = None;
                self.open_move_in(origin, Some(suggestion), cx);
            }
            Edit::NextMemory if form.memory.len() > 1 => {
                form.memory.rotate_left(1);
                form.listed(live, &mut picker.serial, cx);
            }
            Edit::Cancel => {
                cx.cancel(READ);
                cx.focus_first_available(vec![
                    form.origin,
                    self.dock.page.focus(),
                    "filter",
                    "apps",
                ]);
                picker.form = None;
            }
            Edit::Source(source) if source != form.source => {
                cx.cancel(READ);
                *form = Form {
                    origin: form.origin,
                    source,
                    ..Default::default()
                };
                form.refresh(host, live, &mut picker.serial, cx);
                cx.focus(if source.is_some() {
                    QUERY
                } else {
                    "thread-import-files"
                });
            }
            Edit::Query(query) if form.review.is_none() => {
                form.query = query;
                if form.source.is_some() {
                    form.begin("Searching local history…");
                    cx.after(READ, Duration::from_millis(200), edit(Edit::Refresh));
                } else if !form.loading {
                    form.listed(live, &mut picker.serial, cx);
                }
            }
            Edit::Refresh => form.refresh(host, live, &mut picker.serial, cx),
            Edit::Listed(result) => match result {
                Ok(rows) => {
                    form.candidates = rows;
                    form.notice.clear();
                    form.listed(live, &mut picker.serial, cx);
                }
                Err(error) => form.failed(error),
            },
            Edit::Pick(folder)
                if form.source.is_none() && form.picking.is_none() && !form.loading =>
            {
                picker.serial += 1;
                let id = picker.serial;
                let selected = move |paths: peel::FileSelection| {
                    edit(Edit::Selected(id, paths.map_err(|e| e.to_string())))
                };
                if if folder {
                    cx.pick_folder("Choose an export folder", selected)
                } else {
                    cx.pick_files("Choose exported conversations", selected)
                } {
                    form.picking = Some(id);
                } else {
                    form.failed("The file chooser is unavailable.".into());
                }
            }
            Edit::Selected(id, paths) if form.picking == Some(id) => {
                form.picking = None;
                match paths {
                    Err(e) => form.failed(e),
                    Ok(paths) if paths.is_empty() => {}
                    Ok(paths) => {
                        form.batch = None;
                        form.candidates = Arc::default();
                        form.memory.clear();
                        form.query.clear();
                        form.begin("Opening the export…");
                        cx.latest(READ, move || edit(Edit::Reading(host.read(paths))));
                    }
                }
            }
            Edit::Reading(result) => match result {
                Err(e) => form.failed(e),
                Ok(batch) => {
                    form.batch = Some(batch);
                    cx.emit(edit(Edit::Poll));
                }
            },
            Edit::Poll => {
                if let Some(batch) = form.batch.clone() {
                    cx.latest(READ, move || {
                        edit(Edit::Progress(batch.poll().map(Arc::new)))
                    });
                }
            }
            Edit::Progress(result) => match result.as_deref() {
                Err(e) | Ok(ImportJobState::Failed { message: e }) => {
                    form.batch = None;
                    form.failed(e.clone());
                }
                Ok(ImportJobState::Reading {
                    files_done,
                    files,
                    conversations,
                }) => {
                    form.notice = format!(
                        "Reading {files_done} of {files} files · {conversations} conversations"
                    );
                    cx.after(READ, Duration::from_millis(150), edit(Edit::Poll));
                }
                Ok(ImportJobState::Ready { batch }) => {
                    form.candidates = batch.candidates.clone().into();
                    if self.dock.move_in.host.is_some() {
                        form.memory = batch
                            .memory
                            .iter()
                            .filter(|s| s.source.is_export() && !s.text.trim().is_empty())
                            .cloned()
                            .collect();
                    }
                    form.notice = batch.warnings.join(" ");
                    form.listed(live, &mut picker.serial, cx);
                    cx.focus(QUERY);
                }
            },
            Edit::Review(id) if form.review.is_none() && !form.loading => {
                let Some(index) = id
                    .checked_sub(form.first)
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| form.visible.get(i))
                else {
                    return;
                };
                let candidate = form.candidates[*index].clone();
                let batch = form.batch.clone();
                let project = self
                    .projects
                    .iter()
                    .find(|p| Some(&p.path) == candidate.cwd.as_ref() && !p.path.is_empty())
                    .map(|p| p.path.clone());
                let trust = self.trust.host.clone();
                form.loading = true;
                form.notice = "Opening the transcript…".into();
                cx.latest(READ, move || {
                    let result = match batch {
                        Some(batch) => batch.load(&candidate),
                        None => host.load(&candidate),
                    }
                    .and_then(|thread| Review::new(id, &candidate, thread, project, trust));
                    edit(Edit::Loaded(result.map(Arc::new)))
                });
            }
            Edit::Loaded(result) => {
                form.loading = false;
                match result {
                    Ok(review) => {
                        form.review = Some(review);
                        form.notice.clear();
                        cx.focus("thread-import-back");
                    }
                    Err(error) => form.failed(error),
                }
            }
            Edit::Back => {
                form.review = None;
                cx.focus(QUERY);
            }
            _ => {}
        }
    }
}
