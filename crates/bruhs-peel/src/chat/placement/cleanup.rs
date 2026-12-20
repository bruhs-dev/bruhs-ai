use super::{Event as Placement, ProjectDefaults, Service, Settings};
use crate::{Action, Sidebar, Thread};
use bruhs_models::coordination::worktree::{CleanupMode, KeepWhen, ScratchCleanup};
use peel::Context;
use serde_json::Value;
use std::path::{Path, PathBuf};

const POLL: &str = "worktree-cleanup-poll";
const RESULTS: &str = "worktree-cleanup-results";
const POLL_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
const SHARED: &str = "Another thread uses this folder. It was kept.";
const UNVERIFIED: &str = "The checkout could not be verified. Review its folder in Worktrees.";
const WAITING: &str = "Checkout cleanup is waiting for the host.";

/// A deleted thread's worktree to clean up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub thread_id: String,
    pub path: PathBuf,
    /// The project the worktree belongs to.
    pub project: PathBuf,
    pub branch: String,
    pub keep_when: KeepWhen,
}

/// The host's progress on a saved cleanup request.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The saved request, as `capture_cleanup` returned it.
    pub request: Value,
    pub branch: String,
    pub message: String,
    pub finished: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct State {
    pub(crate) pending: Vec<Value>,
    pub(crate) scratch: Vec<ScratchCleanup>,
    attempted: std::collections::HashSet<String>,
    pub(crate) status: Option<String>,
    polling: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Poll,
    Results(Vec<Outcome>),
    Scratch(ScratchCleanup, Option<Result<(), String>>),
}

fn resolve(path: &str) -> PathBuf {
    let path = Path::new(path);
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

impl Service {
    pub(crate) fn cleanup_rules(&self, settings: &Settings, project: &str) -> (bool, KeepWhen) {
        let inherited = (settings.cleanup_deleted, settings.keep_when);
        let Some(defaults) = self.projects.get(project) else {
            return inherited;
        };
        let ProjectDefaults {
            cleanup_mode,
            cleanup_deleted_worktrees,
            cleanup_keep_when,
            ..
        } = defaults;
        match cleanup_mode {
            None => inherited,
            Some(CleanupMode::Off) => (false, inherited.1),
            Some(CleanupMode::Custom) => (
                cleanup_deleted_worktrees.unwrap_or(inherited.0),
                cleanup_keep_when.unwrap_or(inherited.1),
            ),
        }
    }

    fn start_polling(&mut self, cx: &mut Context<Action>) {
        if self.cleanup.is_empty() || self.cleanup.polling {
            return;
        }
        self.cleanup.polling = true;
        self.cleanup.status = Some(WAITING.into());
        cx.after(
            POLL,
            POLL_EVERY,
            Action::Placement(Placement::Cleanup(Event::Poll)),
        );
    }
}

impl State {
    fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

impl Sidebar {
    pub(crate) fn clean_deleted(&mut self, id: &str, thread: &Thread, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let places = &live.places;
        let place = thread.reply.place();
        if place.cleanup_busy || !live.can_archive(thread.key) {
            return;
        }
        let Some(path) = place.worktree.clone() else {
            return;
        };
        let project = thread.reply.settings_path().to_owned();
        let (enabled, keep_when) = places.cleanup_rules(&self.dock.code.worktrees, &project);
        if !enabled {
            return;
        }
        if thread.is_scratch() {
            if place.unverified_scratch.is_some()
                || thread.reply.branch().is_some()
                || path != project
                || !self.supports_scratch()
            {
                return;
            }
        } else if thread.reply.branch().is_none() || places.host.is_none() {
            return;
        }
        let target = resolve(&path);
        let shared = self
            .threads
            .values()
            .chain(self.archive.threads.values())
            .flat_map(|other| {
                std::iter::once(other.reply.project_path())
                    .chain(other.reply.place().worktree.as_deref())
            })
            .filter(|other| !other.is_empty())
            .any(|other| resolve(other).starts_with(&target));
        let live = self.live.as_mut().expect("live");
        let places = &mut live.places;
        if shared {
            places.cleanup.status = Some(SHARED.into());
            return;
        }
        if thread.is_scratch() {
            if let Ok(thread_id) = bruhs_models::ids::ThreadId::try_from(id) {
                places.cleanup.scratch.push(ScratchCleanup {
                    thread_id,
                    path,
                    keep_when,
                });
                places.cleanup.status = Some(WAITING.into());
            }
            return;
        }
        let (Some(host), Some(branch)) = (&places.host, thread.reply.branch()) else {
            return;
        };
        let request = Request {
            thread_id: id.to_owned(),
            path: PathBuf::from(&path),
            project: PathBuf::from(project),
            branch: branch.to_owned(),
            keep_when,
        };
        match host.capture_cleanup(&request) {
            Some(saved) => {
                places.cleanup.pending.push(saved);
                places.start_polling(cx);
            }
            None => places.cleanup.status = Some(UNVERIFIED.into()),
        }
    }

    pub(super) fn cleanup_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let places = &mut live.places;
        match event {
            Event::Scratch(request, result) => {
                let state = &mut places.cleanup;
                if !state.scratch.contains(&request) {
                    return;
                }
                if result.is_some() {
                    state.scratch.retain(|saved| saved != &request);
                    state.attempted.remove(request.thread_id.as_str());
                }
                state.status = Some(match result {
                    Some(Ok(())) => "The unused scratch folder was removed.".into(),
                    Some(Err(reason)) => format!("The scratch folder was kept. {reason}"),
                    None => "Scratch cleanup is pending until the host is available.".into(),
                });
            }
            Event::Poll => {
                let Some(host) = places.host.clone() else {
                    places.cleanup.polling = false;
                    return;
                };
                cx.latest(RESULTS, move || {
                    Action::Placement(Placement::Cleanup(Event::Results(host.cleanup_results())))
                });
            }
            Event::Results(outcomes) => {
                let state = &mut places.cleanup;
                for outcome in outcomes {
                    if !state.pending.contains(&outcome.request) {
                        continue;
                    }
                    state.status = Some(format!("{}: {}", outcome.branch, outcome.message));
                    if outcome.finished {
                        state.pending.retain(|saved| saved != &outcome.request);
                    }
                }
                state.polling = false;
                if state.is_empty() {
                    return;
                }
                state.polling = true;
                cx.after(
                    POLL,
                    POLL_EVERY,
                    Action::Placement(Placement::Cleanup(Event::Poll)),
                );
            }
        }
    }

    pub(crate) fn dispatch_scratch_cleanup(&mut self, cx: &mut Context<Action>) {
        if !self.supports_scratch() {
            return;
        }
        let Some(live) = self.live.as_mut().filter(|live| live.saved()) else {
            return;
        };
        let places = &mut live.places;
        let Some(host) = places.scratch.clone() else {
            return;
        };
        let state = &mut places.cleanup;
        let Some(request) = state
            .scratch
            .iter()
            .find(|entry| {
                !state.attempted.contains(entry.thread_id.as_str())
                    && host.managed(Path::new(&entry.path))
            })
            .cloned()
        else {
            return;
        };
        let id = request.thread_id.to_string();
        if cx.submit("scratch-cleanup", move || {
            let result = host.cleanup(&request);
            Action::Placement(Placement::Cleanup(Event::Scratch(request, result)))
        }) {
            state.attempted.insert(id);
        }
    }

    pub(crate) fn resume_cleanup(&mut self, cx: &mut Context<Action>) {
        self.dispatch_scratch_cleanup(cx);
        if let Some(live) = self.live.as_mut() {
            live.places.start_polling(cx);
        }
    }
}
