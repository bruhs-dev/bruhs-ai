use super::*;
use bruhs_models::{backup as model, EpochMs};
use model::{BackupOverview, JobState, OptionKind, PreRestoreInfo, RestorePreview};
use peel::SecretText;
use std::{path::PathBuf, time::Duration};

mod service;
#[cfg(all(target_os = "macos", test))]
mod tests;
mod view;
pub use service::{BackupHost, BackupReply, BackupRequest};
use BackupReply as Reply;
use BackupRequest as Request;

const POLL: Key = "backup-poll";
const RESTART: Key = "backup-restart";

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn BackupHost>>,
    next: u64,
    busy: bool,
    applying: bool,
    stopping: bool,
    pending: bool,
}

impl State {
    fn nonce(&mut self) -> u64 {
        self.next = self.next.wrapping_add(1);
        self.next
    }
    fn request(&mut self, request: Request, cx: &mut Context<Action>) {
        if self.busy || self.pending || self.stopping {
            return;
        }
        if let Some(host) = self.host.clone() {
            self.applying = matches!(request, Request::PutBack(_) | Request::Replace(_));
            self.busy = cx.submit("backup-request", move || {
                act(Change::Done(Arc::new(host.call(request))))
            });
        }
    }
}

enum Ask {
    Replace(Box<RestorePreview>),
    PutBack(PreRestoreInfo),
    Delete(PreRestoreInfo),
    Overwrite(PathBuf),
}

#[derive(Default)]
pub(super) struct Page {
    unavailable: bool,
    refresh_after_request: bool,
    version: &'static str,
    overview: Option<Box<BackupOverview>>,
    job: Option<model::BackupJob>,
    notice: Option<String>,
    result: Option<String>,
    options: model::BackupOptions,
    password: SecretText,
    again: SecretText,
    open_password: SecretText,
    opening: bool,
    open_error: Option<String>,
    clear: u64,
    source: Option<PathBuf>,
    picker: Option<(u64, bool)>,
    review: Option<(u64, Ask)>,
    index: usize,
    blocked: Vec<String>,
    applying_kept: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Toggle(OptionKind),
    Password(SecretText),
    Again(SecretText),
    Unlock(SecretText),
    Choose(bool),
    Picked(u64, Result<Vec<PathBuf>, ()>),
    Open,
    Poll(String),
    Cancel(String),
    Discard(String),
    Replace(String),
    Select(usize),
    Kept(String, bool),
    Confirm(u64),
    Back,
    Done(Arc<Result<Reply, String>>),
    Relaunch,
}

fn act(change: Change) -> Action {
    edit(Edit::Backup(change))
}

impl Sidebar {
    pub(super) fn open_backup(&mut self, origin: Key, cx: &mut Context<Action>) {
        let state = &mut self.dock.backup;
        let unavailable =
            state.host.is_none() || self.live.as_ref().is_some_and(|l| l.read_only_store());
        self.dock.settings = Settings {
            backup: Some(Box::new(Page {
                unavailable,
                refresh_after_request: state.busy,
                version: self
                    .dock
                    .about
                    .as_ref()
                    .map_or(env!("CARGO_PKG_VERSION"), |about| about.version),
                ..Default::default()
            })),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        if !unavailable {
            state.request(Request::Overview, cx);
        }
        cx.focus("settings-backup");
    }

    pub(super) fn edit_backup(&mut self, change: Change, cx: &mut Context<Action>) {
        let state = &mut self.dock.backup;
        let visible = matches!(self.dock.overlay, Overlay::Settings(_));
        let page = self
            .dock
            .settings
            .backup
            .as_deref_mut()
            .filter(|p| visible && !p.unavailable);
        match change {
            Change::Relaunch if state.stopping => {
                state.stopping = false;
                state.pending = true;
                if let Some(host) = &state.host {
                    let _ = host.relaunch();
                }
            }
            Change::Done(reply) if state.busy => {
                state.busy = false;
                let applying = std::mem::take(&mut state.applying);
                match Arc::unwrap_or_clone(reply) {
                    Ok(Reply::Accepted) if applying => {
                        state.stopping = true;
                        cx.after(RESTART, Duration::from_millis(300), act(Change::Relaunch));
                    }
                    result => {
                        if let Some(page) = page {
                            if std::mem::take(&mut page.refresh_after_request) {
                                state.request(Request::Overview, cx);
                            } else {
                                page.finish(result, state, cx);
                            }
                        }
                    }
                }
            }
            _ if state.busy || state.pending || state.stopping => {}
            _ => {
                if let Some(page) = page {
                    page.update(change, state, cx);
                }
            }
        }
    }
}

impl Page {
    pub(super) fn back(&self) -> Option<Action> {
        self.review.is_some().then(|| act(Change::Back))
    }
    pub(super) fn hide_form(&mut self) {
        self.picker = None;
        self.review = None;
        self.wipe();
    }
    fn wipe(&mut self) {
        self.opening = false;
        self.open_error = None;
        self.clear = self.clear.wrapping_add(1);
        self.password = SecretText::default();
        self.again = SecretText::default();
        self.open_password = SecretText::default();
    }
    fn error(&self) -> Option<&'static str> {
        model::password_pair_error(self.password.expose(), self.again.expose())
    }
    fn running(&mut self, job: model::BackupJob, cx: &mut Context<Action>) {
        if model::valid_id(&job.id) {
            cx.after(
                POLL,
                Duration::from_millis(500),
                act(Change::Poll(job.id.clone())),
            );
            self.job = Some(job);
        } else {
            self.notice = Some(model::UNREADABLE_REPLY.into());
        }
    }
    fn finish(
        &mut self,
        result: Result<Reply, String>,
        state: &mut State,
        cx: &mut Context<Action>,
    ) {
        let kept = self.applying_kept.take();
        let was_opening = std::mem::take(&mut self.opening);
        self.job = None;
        match result {
            Err(error) => {
                if let Some(stamp) = kept.filter(|_| {
                    matches!(
                        error.as_str(),
                        model::NOTHING_TO_PUT_BACK | model::KEYCHAIN_SET_UNREADABLE
                    )
                }) {
                    self.blocked.push(stamp);
                }
                self.notice = Some(error);
            }
            Ok(Reply::Overview(mut overview, status)) => {
                state.pending = overview.pending.is_some() || status.pending.is_some();
                if overview.supported && !state.pending {
                    self.result = status
                        .result
                        .filter(|r| {
                            (-60_000..=600_000)
                                .contains(&EpochMs::now().millis_since(r.applied_at_ms))
                        })
                        .map(|r| {
                            let mut messages = r.warnings;
                            if !messages.iter().any(|w| w == model::RESTORE_ROLLED_BACK) {
                                messages.insert(0, model::RESTORED.into());
                            }
                            messages.join("\n")
                        });
                    if let Some(job) = overview
                        .job
                        .take()
                        .filter(|j| model::job_line(&j.state).is_some())
                    {
                        self.running(job, cx);
                    }
                    self.index = self
                        .index
                        .min(overview.pre_restores.len().saturating_sub(1));
                }
                self.overview = Some(overview);
            }
            Ok(Reply::Job(job)) => match job.state {
                JobState::Running { .. } => self.running(job, cx),
                JobState::Opened { preview } if model::valid_id(&preview.id) => {
                    if let Some(data) = &mut self.overview {
                        data.staged = Some(model::StagedRestore { preview: *preview });
                        self.source = None;
                    }
                }
                JobState::Created { file } => {
                    let mut lines = vec![model::created_line(&file)];
                    lines.extend(file.warnings);
                    self.notice = Some(lines.join("\n"));
                    state.request(Request::Overview, cx);
                }
                JobState::Failed { message } => self.notice = Some(message),
                _ => self.notice = Some(model::UNREADABLE_REPLY.into()),
            },
            Ok(Reply::Changed) => {
                self.overview = None;
                state.request(Request::Overview, cx);
            }
            Ok(Reply::Accepted) => self.notice = Some(model::UNREADABLE_REPLY.into()),
        }
        if was_opening {
            if self.job.is_some() {
                self.opening = true;
            } else if let Some(error) = self.notice.take() {
                cx.announce(&error);
                self.open_error = Some(error);
                cx.focus("backup-unlock");
                return;
            }
        }
        cx.focus_first_available(vec![
            "backup-cancel-job",
            "backup-discard",
            "backup-refresh",
            "settings-backup",
        ]);
    }
    fn update(&mut self, change: Change, state: &mut State, cx: &mut Context<Action>) {
        if self.review.is_some() {
            match change {
                Change::Back => {
                    self.review = None;
                    self.wipe();
                    cx.focus_first_available(vec!["backup-discard", "backup-refresh"]);
                }
                Change::Confirm(nonce)
                    if self.review.as_ref().is_some_and(|(id, _)| *id == nonce) =>
                {
                    if let Some((_, ask)) = self.review.take() {
                        let request = match ask {
                            Ask::Replace(preview) => Request::Replace(preview),
                            Ask::Delete(set) => Request::Delete(set),
                            Ask::PutBack(set) => {
                                self.applying_kept = Some(set.stamp.clone());
                                Request::PutBack(set)
                            }
                            Ask::Overwrite(destination) => self.make(destination, true),
                        };
                        state.request(request, cx);
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some((id, save)) = self.picker {
            if let Change::Picked(nonce, result) = change {
                if nonce == id {
                    self.picker = None;
                    self.picked(result, save, state, cx);
                }
            }
            return;
        }
        if let Some(job) = &self.job {
            match change {
                Change::Poll(id) if id == job.id => state.request(Request::Job(id), cx),
                Change::Cancel(id) if id == job.id => {
                    self.opening = false;
                    cx.cancel(POLL);
                    state.request(Request::Cancel(id), cx);
                }
                _ => {}
            }
            return;
        }
        if matches!(change, Change::Refresh) {
            self.wipe();
            self.notice = None;
            self.overview = None;
            state.request(Request::Overview, cx);
            return;
        }
        let Some(data) = self.overview.as_ref().filter(|o| o.supported) else {
            return;
        };
        if let Some(stage) = &data.staged {
            let preview = &stage.preview;
            if model::valid_id(&preview.id) {
                match change {
                    Change::Replace(id) if id == preview.id => {
                        self.ask(Ask::Replace(Box::new(preview.clone())), state, cx)
                    }
                    Change::Discard(id) if id == preview.id => {
                        state.request(Request::Discard(id), cx)
                    }
                    _ => {}
                }
            }
            return;
        }
        match change {
            Change::Toggle(kind) => {
                let flag = match kind {
                    OptionKind::Audio => &mut self.options.audio,
                    OptionKind::Keychain => &mut self.options.keychain,
                    OptionKind::Browsers => &mut self.options.browser_profiles,
                };
                *flag = !*flag;
            }
            Change::Password(value) => self.password = value,
            Change::Again(value) => self.again = value,
            Change::Unlock(value) if self.source.is_some() => {
                self.open_error = None;
                self.open_password = value;
            }
            Change::Choose(save) if !save || self.error().is_none() => {
                self.notice = None;
                self.open_error = None;
                let nonce = state.nonce();
                let callback =
                    move |r: peel::FileSelection| act(Change::Picked(nonce, r.map_err(|_| ())));
                let started = if save {
                    cx.save_file(model::backup_file_name(EpochMs::now()), callback)
                } else {
                    cx.pick_files(model::CHOOSE_FILE, callback)
                };
                if started {
                    self.picker = Some((nonce, save));
                } else {
                    self.wipe();
                    self.notice = Some("A file dialog is already open.".into());
                }
            }
            Change::Open if model::validate_password(self.open_password.expose()).is_ok() => {
                if let Some(file) = self.source.clone() {
                    self.notice = None;
                    let password = std::mem::take(&mut self.open_password);
                    self.wipe();
                    state.request(Request::Open { file, password }, cx);
                    self.opening = state.busy;
                }
            }
            Change::Select(index) if index < data.pre_restores.len() => self.index = index,
            Change::Kept(stamp, delete) if model::valid_stamp(&stamp) => {
                if let Some(set) = data
                    .pre_restores
                    .get(self.index)
                    .filter(|set| set.stamp == stamp)
                {
                    if delete {
                        self.ask(Ask::Delete(set.clone()), state, cx);
                    } else if !self.blocked.contains(&stamp) {
                        self.ask(Ask::PutBack(set.clone()), state, cx);
                    }
                }
            }
            _ => {}
        }
    }
    fn ask(&mut self, ask: Ask, state: &mut State, cx: &mut Context<Action>) {
        if !matches!(ask, Ask::Overwrite(_)) {
            self.wipe();
        }
        self.notice = None;
        self.review = Some((state.nonce(), ask));
        cx.focus("backup-keep");
    }
    fn make(&mut self, destination: PathBuf, overwrite: bool) -> Request {
        let password = std::mem::take(&mut self.password);
        self.wipe();
        Request::Make {
            destination,
            password,
            overwrite,
            options: self.options,
        }
    }
    fn picked(
        &mut self,
        result: Result<Vec<PathBuf>, ()>,
        save: bool,
        state: &mut State,
        cx: &mut Context<Action>,
    ) {
        let files = result.as_deref().unwrap_or_default();
        if let [path] = files {
            if path.is_absolute() && path.to_str().is_some() {
                if !save {
                    self.wipe();
                    self.source = Some(path.clone());
                    cx.focus("backup-unlock");
                    return;
                }
                if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                    let destination = path.with_file_name(model::with_backup_extension(name));
                    if destination.symlink_metadata().is_err() {
                        state.request(self.make(destination, false), cx);
                    } else if destination == *path {
                        self.ask(Ask::Overwrite(destination), state, cx);
                    } else {
                        self.wipe();
                        self.notice = Some(model::DESTINATION_EXISTS.into());
                    }
                    return;
                }
            }
        }
        self.wipe();
        if result.is_err() || !files.is_empty() {
            self.notice = Some("Choose one backup file on this Mac.".into());
        }
    }
}
