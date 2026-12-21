use super::{file::Checkout, Action, Backend, Context, Event, Sidebar};
use crate::{chat::PullRequest, EpochMs, Thread};
use bruhs_models::logic::desktop_store::Object;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

const CHECK: &str = "pull-lifecycle";
const PERIOD: Duration = Duration::from_secs(60);
const LIMIT: usize = 4;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Preferences {
    keep: bool,
    merged: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Project {
    keep_pull: Option<bool>,
    settle_merged: Option<bool>,
    idle_settle_days: Option<u16>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Observation {
    project: String,
    branch: String,
    number: u64,
    state: String,
    handled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    explicit_link: bool,
}

pub(crate) type Observations = Arc<HashMap<String, Observation>>;

#[derive(Default)]
pub(crate) struct State {
    pub(super) owner: bool,
    preferences: Preferences,
    days: u16,
    projects: HashMap<String, Project>,
    pub(crate) observations: Observations,
    latest: HashMap<u64, Instant>,
    cursor: Option<(String, String)>,
    armed: bool,
}

impl State {
    pub(crate) fn restore(root: &Object<'_>, owner: bool) -> Self {
        fn read<T: DeserializeOwned>(root: &Object<'_>, key: &str) -> Option<T> {
            serde_json::from_str(root.get(key)?.get()).ok()
        }
        fn records<T: DeserializeOwned>(root: &Object<'_>, key: &str) -> HashMap<String, T> {
            read::<HashMap<String, Box<serde_json::value::RawValue>>>(root, key)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(id, raw)| Some((id, serde_json::from_str(raw.get()).ok()?)))
                .collect()
        }
        Self {
            owner,
            days: read(root, "idle_settle_days").unwrap_or(1),
            preferences: read(root, "pull_preferences").unwrap_or_default(),
            projects: records(root, "project_defaults"),
            observations: Arc::new(records(root, "known_thread_pulls")),
            ..Self::default()
        }
    }

    pub(crate) fn forget(&mut self, id: &str, key: u64) {
        self.latest.remove(&key);
        if self.observations.contains_key(id) {
            Arc::make_mut(&mut self.observations).remove(id);
        }
    }

    pub(crate) fn number(&self, id: &str, thread: &Thread) -> Option<u64> {
        self.observations
            .get(id)
            .filter(|pull| {
                thread.project.is_some()
                    && thread.reply.settings_path() == pull.project
                    && thread.reply.branch() == Some(&pull.branch)
            })
            .map(|pull| pull.number)
    }

    pub(crate) fn delay(&self, id: &str, thread: &Thread) -> Option<i64> {
        if thread.shelf.idle_settle_resumed_at
            == Some(EpochMs::saturating_from_i64(thread.updated_at_ms))
        {
            return None;
        }
        let path = thread.reply.settings_path();
        let project = self.projects.get(path);
        let keep = project
            .and_then(|p| p.keep_pull)
            .unwrap_or(self.preferences.keep);
        if keep
            && self.observations.get(id).is_some_and(|known| {
                known.project == path
                    && thread.reply.branch() == Some(&known.branch)
                    && matches!(known.state.as_str(), "open" | "draft")
            })
        {
            return None;
        }
        let days = project
            .and_then(|p| p.idle_settle_days)
            .unwrap_or(self.days)
            .min(365);
        (days > 0).then(|| i64::from(days) * 86_400_000)
    }

    fn observe(&mut self, id: &str, thread: &mut Thread, lookup: &Lookup, idle: bool) -> bool {
        let Ok(result) = &lookup.result else {
            return false;
        };
        let check = &lookup.check;
        if !self.owner
            || thread.reply.branch() != Some(&check.branch)
            || thread.reply.settings_path() != check.project
            || self
                .latest
                .get(&thread.key)
                .is_some_and(|last| *last > check.started)
        {
            return false;
        }
        self.latest.insert(thread.key, check.started);
        let previous = self.observations.get(id);
        let matching = previous.filter(|p| p.project == check.project && p.branch == check.branch);
        let linked = matching.filter(|p| p.explicit_link);
        if linked.is_some_and(|p| result.as_ref().is_none_or(|r| r.number != p.number)) {
            return false;
        }
        let Some(pull) = result else {
            return previous.is_some()
                && Arc::make_mut(&mut self.observations).remove(id).is_some();
        };
        let handled =
            matching.is_some_and(|p| p.handled && p.number == pull.number && p.state == pull.state);
        let merged = self
            .projects
            .get(&check.project)
            .and_then(|p| p.settle_merged)
            .unwrap_or(self.preferences.merged);
        let terminal = pull.state == "closed" || (merged && pull.state == "merged");
        let settle = !handled
            && terminal
            && (thread.shelf.settled
                || (idle && !thread.shelf.pinned && thread.shelf.snoozed_until_ms.is_none()));
        if matching.is_some_and(|p| p.number == pull.number && p.state == pull.state && !settle) {
            return false;
        }
        let next = Observation {
            project: check.project.clone(),
            branch: check.branch.clone(),
            number: pull.number,
            state: pull.state.clone(),
            handled: handled || settle,
            explicit_link: linked.is_some(),
        };
        if settle {
            thread.shelf.settled = true;
            thread.shelf.active_rank = None;
        }
        Arc::make_mut(&mut self.observations).insert(id.to_owned(), next);
        true
    }
}

pub(super) struct Check {
    project: String,
    branch: String,
    threads: Vec<(String, u64)>,
    started: Instant,
}

pub(crate) struct Lookup {
    check: Check,
    result: Result<Option<Arc<PullRequest>>, String>,
}

impl Check {
    pub(super) fn active(sidebar: &Sidebar, branch: &str) -> Self {
        let thread = &sidebar.threads[&sidebar.current];
        Self {
            project: thread.reply.settings_path().into(),
            branch: branch.into(),
            threads: vec![(sidebar.current.clone(), thread.key)],
            started: Instant::now(),
        }
    }

    pub(super) fn lookup(self, checkout: Result<Checkout, String>, host: &dyn Backend) -> Lookup {
        let result = checkout
            .and_then(|repo| host.branch_pull(repo.trusted_root()?, &self.branch))
            .map(|p| p.map(Arc::new));
        Lookup {
            check: self,
            result,
        }
    }
}

impl Sidebar {
    pub(super) fn active_pull_checked(&mut self, lookup: &Lookup, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        if !lookup
            .check
            .threads
            .iter()
            .any(|(id, key)| id == &self.current && *key == thread.key)
            || thread.reply.settings_path() != lookup.check.project
            || self
                .panel
                .lifecycle
                .as_ref()
                .and_then(|state| state.latest.get(&thread.key))
                .is_some_and(|last| *last > lookup.check.started)
        {
            return;
        }
        self.apply_pull_checks(std::slice::from_ref(lookup), cx);
        self.branch_review_loaded(lookup.result.as_ref().ok().cloned().flatten(), cx);
    }

    fn apply_pull_checks(&mut self, results: &[Lookup], cx: &mut Context<Action>) {
        let Some(state) = &mut self.panel.lifecycle else {
            return;
        };
        let mut changed = false;
        let mut settled = Vec::new();
        for lookup in results {
            for (id, key) in &lookup.check.threads {
                let Some(thread) = self.threads.get_mut(id).filter(|t| t.key == *key) else {
                    continue;
                };
                let idle = id != &self.current
                    && !self.unread.contains(id)
                    && !self
                        .live
                        .as_ref()
                        .is_some_and(|live| live.working(*key) || live.waiting(*key));
                let was_settled = thread.shelf.settled;
                changed |= state.observe(id, thread, lookup, idle);
                if !was_settled && thread.shelf.settled {
                    settled.push(id);
                }
            }
        }
        for id in settled {
            self.settle_scripts(id, cx);
        }
        if changed {
            self.refresh_shelves();
            cx.keep_selection("threads");
            self.schedule_checkpoint(cx, false);
        }
    }

    pub(crate) fn arm_pull_checks(&mut self, cx: &mut Context<Action>) {
        let Some(state) = &mut self.panel.lifecycle else {
            return;
        };
        if state.armed || !state.owner || self.panel.service.is_none() || self.trust.host.is_none()
        {
            return;
        }
        if self
            .threads
            .values()
            .any(|t| t.project.is_some() && t.reply.branch().is_some())
        {
            state.armed = true;
            cx.after(CHECK, PERIOD, Action::Panel(Event::CheckPulls));
        }
    }

    fn pull_batch(&self) -> Vec<Check> {
        let Some(state) = self.panel.lifecycle.as_ref().filter(|state| state.owner) else {
            return Vec::new();
        };
        let mut groups = BTreeMap::new();
        for (id, thread) in &self.threads {
            let Some(branch) = thread.reply.branch() else {
                continue;
            };
            let Some(project) = thread.project.and_then(|index| self.projects.get(index)) else {
                continue;
            };
            if thread.reply.settings_path() != project.path {
                continue;
            }
            groups
                .entry((project.path.as_str(), branch))
                .or_insert_with(Vec::new)
                .push((id, thread.key));
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        if let Some((project, branch)) = &state.cursor {
            let at =
                groups.partition_point(|(scope, _)| *scope <= (project.as_str(), branch.as_str()));
            groups.rotate_left(at);
        }
        groups
            .into_iter()
            .take(LIMIT)
            .map(|((project, branch), threads)| Check {
                project: project.into(),
                branch: branch.into(),
                threads: threads
                    .into_iter()
                    .map(|(id, key)| (id.clone(), key))
                    .collect(),
                started: Instant::now(),
            })
            .collect()
    }

    pub(super) fn check_pulls(&mut self, cx: &mut Context<Action>) {
        let Some(service) = self.panel.service.clone() else {
            return;
        };
        let batch = self.pull_batch();
        if let Some(state) = &mut self.panel.lifecycle {
            state.cursor = batch
                .last()
                .map(|check| (check.project.clone(), check.branch.clone()));
            if batch.is_empty() {
                state.armed = false;
                return;
            }
        }
        let code = self.dock.code.host.clone();
        let trust = self.trust.host.clone();
        cx.latest(CHECK, move || {
            let mut results = Vec::new();
            for check in batch {
                if code.as_ref().is_some_and(|host| host.background_paused()) {
                    break;
                }
                let checkout = Checkout::project(&check.project, trust.clone());
                let Ok(root) = checkout.trusted_root() else {
                    continue;
                };
                if !Path::new(root).join(".git").exists() {
                    continue;
                }
                let result = service
                    .branch_pull(root, &check.branch)
                    .map(|p| p.map(Arc::new));
                results.push(Lookup { check, result });
            }
            Action::Panel(Event::PullsChecked(results.into()))
        });
    }

    pub(super) fn pulls_checked(&mut self, results: &[Lookup], cx: &mut Context<Action>) {
        self.apply_pull_checks(results, cx);
        if let Some(state) = &mut self.panel.lifecycle {
            state.armed = false;
        }
        self.arm_pull_checks(cx);
    }
}

#[cfg(test)]
mod tests;
