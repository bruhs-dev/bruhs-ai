use super::{Action, Live};
use crate::{Sidebar, Thread};
use bruhs_models::{
    coordination::worktree::{CleanupMode, KeepWhen, WorktreeRetention},
    logic::{
        attachments::UploadedFile,
        run_place::{
            branch_naming::Naming, first_send, FirstSend, RememberedWorktree, WorkspaceChoice,
            WorktreePreferences,
        },
    },
};
use peel::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) mod branches;
pub(crate) mod cleanup;
pub(crate) mod saved;
mod scratch;
pub(crate) use scratch::scratch_folder;
pub use scratch::ScratchHost;
pub(crate) mod settings;
pub(crate) mod strip;
pub use branches::{GitHost, GitSummary};
pub(crate) use saved::Saved;

const PLACE: &str = "worktree-place";
const REPO: &str = "worktree-repo-defaults";

/// What a new worktree is created from. The host resolves the project's own
/// overrides, setup steps and naming model from its saved settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeRequest {
    /// The project checkout the worktree branches from.
    pub project: PathBuf,
    /// The branch to start from.
    pub base: String,
    /// The thread's stable worktree identity, `bruhs/` plus its id.
    pub identity: String,
    /// The first message, used to name the branch.
    pub prompt: String,
    /// Files attached to the first message.
    pub files: Vec<UploadedFile>,
    /// The thread's model, for choosing the naming model.
    pub model: String,
    /// Environment creation settings from Settings, Worktrees.
    pub prefs: WorktreePreferences,
    /// Environment branch naming from Settings, Worktrees.
    pub naming: Naming,
}

/// A worktree the host created or found for a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub path: PathBuf,
    pub branch: String,
    /// Why the branch name differs from the request, if it does.
    pub notice: Option<String>,
}

/// Desktop Git services behind thread placement. Every method may block
/// and runs on a worker.
pub trait WorktreeHost: Send + Sync {
    /// The repository's own default placement, if its project config sets one.
    fn repo_placement(&self, project: &Path) -> Option<WorkspaceChoice>;
    /// The branch the project checkout has checked out.
    fn current_branch(&self, project: &Path) -> Option<String>;
    /// Create, or reuse, the thread's worktree and run the project's setup steps.
    fn create(&self, request: &WorktreeRequest) -> Result<CreatedWorktree, String>;
    /// Check that `worktree` is a worktree of `project` and return the
    /// branch it has checked out, if any.
    fn reuse(&self, project: &Path, worktree: &Path) -> Result<Option<String>, String>;
    /// Record a deleted thread's worktree for the host's cleanup and return
    /// the request to save in the desktop workspace, or None when the
    /// checkout cannot be verified.
    fn capture_cleanup(&self, request: &cleanup::Request) -> Option<serde_json::Value>;
    /// The host's results for saved cleanup requests.
    fn cleanup_results(&self) -> Vec<cleanup::Outcome>;
}

impl super::DesktopServices {
    /// Let new threads run in worktrees the desktop creates.
    #[must_use]
    pub fn with_worktrees(mut self, host: impl WorktreeHost + 'static) -> Self {
        self.worktrees = Some(Arc::new(host));
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Draft {
    pub(crate) choice: WorkspaceChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) previous: Option<RememberedWorktree>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) unverified_scratch: Option<String>,
    pub(crate) settings_root: Option<String>,
    pub(crate) worktree: Option<String>,
    pub(crate) cleanup_busy: bool,
    pub(crate) locked: bool,
    pub(crate) draft: Option<Draft>,
}

impl Place {
    pub(crate) fn saved(
        settings_root: Option<String>,
        worktree: Option<String>,
        cleanup_busy: bool,
        locked: bool,
        draft: Option<serde_json::Value>,
    ) -> Self {
        Self {
            unverified_scratch: None,
            settings_root: settings_root.filter(|root| !root.is_empty()),
            worktree: worktree.filter(|path| !path.trim().is_empty()),
            cleanup_busy,
            locked,
            draft: draft.and_then(|value| serde_json::from_value(value).ok()),
        }
    }

    pub(crate) fn has_place(&self) -> bool {
        self.locked || self.worktree.is_some()
    }

    pub(crate) fn lock(&mut self) {
        self.locked = true;
        self.draft = None;
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) prefs: WorktreePreferences,
    pub(crate) naming: Naming,
    pub(crate) cleanup_deleted: bool,
    pub(crate) keep_when: KeepWhen,
    pub(crate) retention: WorktreeRetention,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct ProjectDefaults {
    pub(crate) placement: Option<WorkspaceChoice>,
    pub(crate) cleanup_mode: Option<CleanupMode>,
    pub(crate) cleanup_deleted_worktrees: Option<bool>,
    pub(crate) cleanup_keep_when: Option<KeepWhen>,
    pub(crate) worktree_retention: Option<WorktreeRetention>,
    pub(crate) start_from_remote: Option<bool>,
    pub(crate) submodules: Option<bruhs_models::logic::run_place::WorktreeSubmodules>,
    pub(crate) branch_mode: Option<bruhs_models::logic::run_place::branch_naming::Mode>,
    pub(crate) branch_prefix: Option<String>,
    pub(crate) branch_instructions: Option<String>,
}

impl ProjectDefaults {
    pub(crate) fn mode(&self) -> Option<CleanupMode> {
        self.cleanup_mode.or_else(|| {
            self.cleanup_deleted_worktrees.map(|enabled| {
                if enabled {
                    CleanupMode::Custom
                } else {
                    CleanupMode::Off
                }
            })
        })
    }
}

#[derive(Clone, Debug, Default)]
struct Repo {
    placement: Option<WorkspaceChoice>,
    branch: Option<String>,
}

struct Job {
    key: u64,
    choice: WorkspaceChoice,
    base: String,
    project: PathBuf,
    previous: Option<RememberedWorktree>,
    thread_id: String,
    prompt: String,
    files: Vec<UploadedFile>,
    model: String,
    prefs: WorktreePreferences,
    naming: Naming,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    Stay,
    Worktree {
        path: String,
        branch: Option<String>,
        created: bool,
        notice: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub(crate) enum Event {
    Menu,
    Dismiss,
    Choose(WorkspaceChoice),
    Repo(String, Option<WorkspaceChoice>, Option<String>),
    Placed(u64, Result<Placed, String>),
    Scratch(String, Result<String, String>),
    UsePrevious,
    Cleanup(cleanup::Event),
    Settings(settings::Edit),
    Branch(branches::Event),
}

#[derive(Default)]
pub(crate) struct Service {
    pub(crate) scratch: Option<Arc<dyn ScratchHost>>,
    creating_scratch: Option<(String, u64)>,
    hide_context_after_start: bool,
    pub(crate) host: Option<Arc<dyn WorktreeHost>>,
    pub(crate) run_choice: Option<WorkspaceChoice>,
    pub(crate) previous: Option<RememberedWorktree>,
    pub(crate) projects: BTreeMap<String, ProjectDefaults>,
    repo: HashMap<String, Repo>,
    menu: Option<u64>,
    queue: VecDeque<Job>,
    sends: HashMap<u64, (String, Vec<UploadedFile>)>,
    running: Option<u64>,
    pub(crate) cleanup: cleanup::State,
    pub(crate) git: branches::State,
}

impl Service {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(crate) fn placing(&self, key: u64) -> bool {
        self.sends.contains_key(&key)
    }

    fn scoped(thread: &Thread) -> bool {
        thread.project.is_some() && !thread.reply.project_path().is_empty()
    }

    fn explicit(&self, thread: &Thread) -> Option<WorkspaceChoice> {
        let place = thread.reply.place();
        place.draft.as_ref().map(|d| d.choice).or_else(|| {
            let scoped = Self::scoped(thread);
            scoped
                .then(|| self.projects.get(thread.reply.settings_path())?.placement)
                .flatten()
                .or(self.run_choice)
        })
    }

    fn worktree_choice(&self, thread: &Thread) -> Option<WorkspaceChoice> {
        if thread.reply.place().has_place() || !self.available() || !Self::scoped(thread) {
            return None;
        }
        self.explicit(thread)
            .or_else(|| {
                let path = thread.reply.settings_path();
                let cached = self.repo.get(path).map(|repo| repo.placement);
                let host = self.host.as_ref()?;
                cached.unwrap_or_else(|| host.repo_placement(Path::new(path)))
            })
            .filter(|choice| *choice != WorkspaceChoice::Checkout)
    }

    pub(crate) fn choice(&self, thread: &Thread) -> WorkspaceChoice {
        self.explicit(thread)
            .or_else(|| {
                Self::scoped(thread)
                    .then(|| self.repo.get(thread.reply.settings_path())?.placement)
                    .flatten()
            })
            .unwrap_or_default()
    }

    fn previous_for(&self, thread: &Thread) -> Option<RememberedWorktree> {
        thread
            .reply
            .place()
            .draft
            .as_ref()
            .and_then(|d| d.previous.clone())
            .or_else(|| self.previous.clone())
    }

    pub(crate) fn branch<'a>(&'a self, thread: &'a Thread) -> Option<&'a str> {
        let place = thread.reply.place();
        let repo = self.repo.get(thread.reply.settings_path());
        if !place.has_place() && self.choice(thread) == WorkspaceChoice::PreviousWorktree {
            if let Some(previous) = place.draft.as_ref().and_then(|d| d.previous.as_ref()) {
                return Some(previous.branch.as_str());
            }
            return self.previous.as_ref().map(|p| p.branch.as_str());
        }
        if place.worktree.is_some() {
            return thread.reply.branch();
        }
        repo.and_then(|repo| repo.branch.as_deref())
    }

    fn pump(&mut self, cx: &mut Context<Action>) {
        if self.running.is_some() {
            return;
        }
        let Some(job) = self.queue.pop_front() else {
            return;
        };
        let key = job.key;
        self.running = Some(key);
        if let Some(host) = self.host.clone() {
            if cx.submit(PLACE, move || {
                Action::Placement(Event::Placed(key, run(host.as_ref(), job)))
            }) {
                return;
            }
        }
        let failure = Event::Placed(key, Err("Could not start worktree placement.".into()));
        cx.emit(Action::Placement(failure));
    }
}

fn run(host: &dyn WorktreeHost, job: Job) -> Result<Placed, String> {
    let choice = job.choice;
    let current = (choice == WorkspaceChoice::NewWorktree && job.base.is_empty())
        .then(|| host.current_branch(&job.project))
        .flatten();
    let project = job.project.to_string_lossy().into_owned();
    match first_send(
        false,
        choice,
        Some(&project),
        &job.base,
        current.as_deref(),
        job.previous.as_ref(),
        &job.thread_id,
    )? {
        FirstSend::Stay => Ok(Placed::Stay),
        FirstSend::Create { base, branch } => {
            let created = host.create(&WorktreeRequest {
                project: job.project,
                base,
                identity: branch,
                prompt: job.prompt,
                files: job.files,
                model: job.model,
                prefs: job.prefs,
                naming: job.naming,
            })?;
            Ok(Placed::Worktree {
                path: created.path.to_string_lossy().into_owned(),
                branch: Some(created.branch),
                created: true,
                notice: created.notice,
            })
        }
        FirstSend::UsePath { path, branch } => {
            let registered = host.reuse(&job.project, Path::new(&path))?;
            Ok(Placed::Worktree {
                path,
                branch: Some(registered.unwrap_or(branch)),
                created: false,
                notice: None,
            })
        }
    }
}

impl Live {
    pub(super) fn place_and_launch(
        &mut self,
        id: &str,
        thread: &mut Thread,
        visible: String,
        files: Vec<UploadedFile>,
        settings: &Settings,
        cx: &mut Context<Action>,
    ) {
        let places = &mut self.places;
        places.menu = None;
        let Some(choice) = places.worktree_choice(thread) else {
            thread.reply.place_mut().lock();
            return self.launch(id, thread, visible, files, cx);
        };
        let previous = places.previous_for(thread);
        let base = places.git.base(thread).unwrap_or_default().to_owned();
        let scoped =
            settings::effective(settings, places.projects.get(thread.reply.settings_path()));
        places.queue.push_back(Job {
            key: thread.key,
            choice,
            base,
            project: PathBuf::from(thread.reply.settings_path()),
            previous,
            thread_id: id.to_owned(),
            prompt: visible.clone(),
            files: files.clone(),
            model: thread.model.id.clone(),
            prefs: scoped.prefs,
            naming: scoped.naming,
        });
        places.sends.insert(thread.key, (visible, files));
        places.pump(cx);
    }
}

impl Sidebar {
    pub(crate) fn placement_event(&mut self, event: Event, cx: &mut Context<Action>) {
        if let Event::Settings(edit) = event {
            return self.worktree_settings(edit, cx);
        }
        if let Event::Branch(event) = event {
            return self.branch_event(event, cx);
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        match event {
            Event::Menu => {
                let key = self.threads[&self.current].key;
                let places = &mut live.places;
                if places.menu.take().is_none() {
                    places.git.menu_closed();
                    places.menu = Some(key);
                    let choice = places.choice(&self.threads[&self.current]);
                    cx.select(strip::MENU, strip::row_id(choice));
                    cx.focus(strip::MENU);
                    self.refresh_placement(cx);
                } else {
                    cx.focus(strip::workspace_focus(&self.threads[&self.current]));
                }
            }
            Event::Dismiss => {
                if live.places.menu.take().is_some() {
                    cx.focus(strip::workspace_focus(&self.threads[&self.current]));
                }
            }
            Event::Choose(choice) => self.choose_placement(choice, cx),
            Event::UsePrevious => {
                if live.places.previous.is_some() {
                    self.choose_placement(WorkspaceChoice::PreviousWorktree, cx);
                    cx.announce("Previous worktree");
                } else {
                    cx.announce("No previous worktree");
                }
            }
            Event::Repo(path, placement, branch) => {
                live.places.repo.insert(path, Repo { placement, branch });
            }
            Event::Placed(key, result) => self.placed(key, result, cx),
            Event::Scratch(id, result) => self.finish_scratch(id, result, cx),
            Event::Cleanup(event) => self.cleanup_event(event, cx),
            Event::Settings(_) | Event::Branch(_) => {}
        }
    }

    fn choose_placement(&mut self, choice: WorkspaceChoice, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let thread = self.threads.get_mut(&self.current).expect("current thread");
        let places = &mut live.places;
        if places.placing(thread.key) {
            return;
        }
        places.menu = None;
        cx.focus(strip::workspace_focus(thread));
        if thread.reply.place().has_place() {
            if Service::scoped(thread) {
                places
                    .projects
                    .entry(thread.reply.settings_path().to_owned())
                    .or_default()
                    .placement = Some(choice);
            } else {
                places.run_choice = Some(choice);
            }
            return;
        }
        let previous = (choice == WorkspaceChoice::PreviousWorktree)
            .then(|| places.previous.clone())
            .flatten();
        thread.reply.place_mut().draft = Some(Draft { choice, previous });
    }

    fn placed(&mut self, key: u64, result: Result<Placed, String>, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let places = &mut live.places;
        if places.running != Some(key) {
            return;
        }
        places.running = None;
        let send = places.sends.remove(&key);
        places.pump(cx);
        let id = usize::try_from(key)
            .ok()
            .and_then(|index| self.ids.get(index))
            .filter(|id| !id.is_empty())
            .cloned();
        let (Some((visible, files)), Some(id)) = (send, id) else {
            return self.placement_aborted(key, None);
        };
        let Some(thread) = self.threads.get_mut(&id) else {
            return self.placement_aborted(key, None);
        };
        match result {
            Ok(placement) => {
                let created = matches!(placement, Placed::Worktree { created: true, .. });
                match placement {
                    Placed::Stay => thread.reply.place_mut().lock(),
                    Placed::Worktree {
                        path,
                        branch,
                        created,
                        notice,
                    } => {
                        if created {
                            live.places.previous = Some(RememberedWorktree {
                                path: path.clone(),
                                branch: branch.clone().unwrap_or_default(),
                                label: thread
                                    .project
                                    .map(|i| self.projects[i].name.clone())
                                    .unwrap_or_default(),
                            });
                        }
                        if let Some(notice) = notice {
                            live.feedback.show(key, notice, cx);
                        }
                        thread.reply.place_on(path, branch);
                    }
                }
                live.launch(&id, thread, visible, files, cx);
                self.thread_waits.launched(key, live.generation(key));
                if created {
                    self.worktree_scripts(&id, cx);
                }
            }
            Err(error) => {
                thread.begin_turn(visible, files, cx);
                thread.reply.finish(false, Some(error.clone()));
                self.placement_aborted(key, Some(&error));
            }
        }
        self.refresh_shelves();
        self.refresh_git(cx);
    }

    pub(crate) fn refresh_placement(&mut self, cx: &mut Context<Action>) {
        self.refresh_git(cx);
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let thread = &self.threads[&self.current];
        let Some(host) = live.places.host.clone().filter(|_| Service::scoped(thread)) else {
            return;
        };
        let project = thread.reply.settings_path().to_owned();
        cx.latest(REPO, move || {
            let path = Path::new(&project);
            let placement = host.repo_placement(path);
            let branch = host.current_branch(path);
            Action::Placement(Event::Repo(project, placement, branch))
        });
    }
}
