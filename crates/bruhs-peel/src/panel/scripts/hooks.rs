use super::{action, single_line, Action, Book, Command, Context, ProjectAction, Sidebar, State};
use crate::terminal::Location;
use bruhs_models::{
    logic::sidebar::{section, SidebarSection},
    EpochMs,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

const VERIFY: &str = "project-hook";
const TIMER: &str = "project-script-idle";

struct Batch {
    key: u64,
    id: String,
    project: String,
    checkout: String,
    settle: bool,
    scripts: Vec<ProjectAction>,
}

#[derive(Default)]
pub(super) struct Hooks {
    scopes: HashSet<String>,
    observed: Option<HashMap<u64, i64>>,
    deadline: Option<i64>,
    dirty: bool,
    queue: VecDeque<Batch>,
    pending: Option<(u64, Batch)>,
}

impl Hooks {
    pub(super) fn configure(&mut self, book: Option<&Book>) {
        self.scopes.clear();
        for (scope, scripts) in book.into_iter().flatten() {
            if scripts
                .iter()
                .any(|s| s.lifecycle.run_on_settle || s.lifecycle.stop_on_settle)
            {
                self.scopes.insert(scope.clone());
            }
        }
        self.observed = None;
        self.dirty = true;
    }

    fn stop(&mut self, key: u64) {
        let stop = |batch: &mut Batch| {
            if !batch.settle && batch.key == key {
                batch.scripts.retain(|s| !s.lifecycle.stop_on_settle);
            }
        };
        if let Some((_, batch)) = &mut self.pending {
            stop(batch);
        }
        for batch in &mut self.queue {
            stop(batch);
        }
    }

    fn schedule(&mut self, next: Option<i64>, cx: &mut Context<Action>) {
        if self.deadline == next {
            return;
        }
        self.deadline = next;
        if let Some(deadline) = next {
            let ms = deadline
                .saturating_sub(EpochMs::now().as_millis())
                .clamp(0, 366 * 86_400_000);
            cx.after(
                TIMER,
                Duration::from_millis(ms.cast_unsigned()),
                action(Command::IdleDeadline),
            );
        } else {
            cx.cancel(TIMER);
        }
    }
}

impl State {
    pub(crate) fn shelves_changed(&mut self) {
        self.hooks.dirty |= !self.hooks.scopes.is_empty();
    }
}

impl Sidebar {
    fn script_owner(&self) -> bool {
        self.panel.service.is_some()
            && self.terminal.available()
            && self.trust.host.is_some()
            && self.live.as_ref().is_some_and(|l| !l.read_only_store())
            && !self.panel.scripts.invalid
            && self
                .panel
                .lifecycle
                .as_ref()
                .is_none_or(|state| state.owner)
    }

    pub(crate) fn observe_script_shelves(&mut self, cx: &mut Context<Action>) {
        if !std::mem::take(&mut self.panel.scripts.hooks.dirty) {
            return;
        }
        if self.panel.scripts.hooks.scopes.is_empty() || !self.script_owner() {
            self.panel.scripts.hooks.schedule(None, cx);
            return;
        }
        let h = &self.panel.scripts.hooks;
        let global = h.scopes.contains("");
        let mut next = None;
        let mut observed = HashMap::new();
        let mut settled = Vec::new();
        let now = self.now.as_millis();
        for id in self.active_ids() {
            let thread = &self.threads[id];
            let scope = thread.reply.settings_path();
            if thread.project.is_none()
                || scope.is_empty()
                || (!global && !h.scopes.contains(scope))
            {
                continue;
            }
            let facts = self.facts(id);
            let handled =
                h.observed.as_ref().and_then(|m| m.get(&thread.key)) == Some(&facts.updated_at_ms);
            if handled || section(&facts, now, self.working_section) == SidebarSection::Settled {
                observed.insert(thread.key, facts.updated_at_ms);
                if h.observed.is_some() && !handled && !facts.settled {
                    settled.push(id.clone());
                }
            } else if !facts.working && !facts.needs_you && !facts.unread && !facts.settled {
                if let Some(age) = facts.idle_settle_after_ms {
                    let due = facts
                        .updated_at_ms
                        .saturating_add(age)
                        .max(facts.snoozed_until_ms.unwrap_or_default());
                    if due > now {
                        next = Some(next.map_or(due, |d: i64| d.min(due)));
                    }
                }
            }
        }
        let h = &mut self.panel.scripts.hooks;
        h.observed = Some(observed);
        h.schedule(next, cx);
        for id in settled {
            self.settle_scripts(&id, cx);
        }
    }

    pub(super) fn script_deadline(&mut self, cx: &mut Context<Action>) {
        self.panel.scripts.hooks.deadline = None;
        self.now = EpochMs::now();
        self.refresh_shelves();
        cx.keep_selection("threads");
    }

    pub(crate) fn worktree_scripts(&mut self, id: &str, cx: &mut Context<Action>) {
        self.queue_hooks(id, false, cx);
    }

    pub(crate) fn settle_scripts(&mut self, id: &str, cx: &mut Context<Action>) {
        let Some(thread) = self.threads.get(id) else {
            return;
        };
        let key = thread.key;
        let s = &mut self.panel.scripts;
        if self.current == id
            && s.pending
                .as_ref()
                .is_some_and(|p| p.script.lifecycle.stop_on_settle)
        {
            s.pending = None;
        }
        s.hooks.stop(key);
        if self.terminal.stop_scripts(key, cx) {
            self.phone_terminal_changed();
        }
        self.queue_hooks(id, true, cx);
    }

    fn queue_hooks(&mut self, id: &str, settle: bool, cx: &mut Context<Action>) {
        if !self.script_owner() {
            return;
        }
        let Some(thread) = self.threads.get(id) else {
            return;
        };
        let project = thread.reply.settings_path();
        if project.is_empty() || thread.project.is_none() {
            return;
        }
        let scripts: Vec<_> = self
            .panel
            .scripts
            .visible(project)
            .filter(|a| {
                let life = a.lifecycle;
                let enabled = if settle {
                    life.run_on_settle
                } else {
                    life.run_on_worktree_create && !life.wait_for_setup
                };
                enabled && single_line(&a.command) && single_line(&a.name)
            })
            .cloned()
            .collect();
        if scripts.is_empty() {
            return;
        }
        self.panel.scripts.hooks.queue.push_back(Batch {
            key: thread.key,
            id: id.to_owned(),
            project: project.to_owned(),
            checkout: thread.reply.project_path().to_owned(),
            settle,
            scripts,
        });
        self.pump_hooks(cx);
    }

    fn hook_current(&self, batch: &Batch) -> bool {
        self.script_owner()
            && self.threads.get(&batch.id).is_some_and(|t| {
                t.key == batch.key
                    && t.reply.project_path() == batch.checkout
                    && t.reply.settings_path() == batch.project
            })
    }

    fn pump_hooks(&mut self, cx: &mut Context<Action>) {
        if self.panel.scripts.hooks.pending.is_some() {
            return;
        }
        while let Some(batch) = self.panel.scripts.hooks.queue.pop_front() {
            if batch.scripts.is_empty() || !self.hook_current(&batch) {
                continue;
            }
            let checkout = self.thread_checkout(&batch.id);
            self.panel.serial += 1;
            let token = self.panel.serial;
            cx.latest(VERIFY, move || {
                action(Command::HookVerified(
                    token,
                    checkout.and_then(|c| c.trusted_root().map(str::to_owned)),
                ))
            });
            self.panel.scripts.hooks.pending = Some((token, batch));
            return;
        }
    }

    pub(super) fn finish_hook(
        &mut self,
        token: u64,
        result: Result<String, String>,
        cx: &mut Context<Action>,
    ) {
        let h = &mut self.panel.scripts.hooks;
        if h.pending.as_ref().is_none_or(|(key, _)| *key != token) {
            return;
        }
        let Some((_, batch)) = h.pending.take() else {
            return;
        };
        self.pump_hooks(cx);
        if batch.scripts.is_empty()
            || !self.hook_current(&batch)
            || self.thread_checkout(&batch.id).is_err()
        {
            return;
        }
        match result {
            Ok(path) if path == batch.checkout => {}
            Err(message) if batch.id == self.current => return self.chat_feedback(&message, cx),
            _ => return,
        }
        for script in batch.scripts {
            if !self
                .panel
                .scripts
                .visible(&batch.project)
                .any(|current| current == &script)
            {
                continue;
            }
            let stop_for = (!batch.settle && script.lifecycle.stop_on_settle).then_some(batch.key);
            self.terminal.background_script(
                Location {
                    cwd: Some(batch.checkout.clone()),
                    project: self.threads[&batch.id]
                        .project
                        .map(|i| self.projects[i].name.clone()),
                    title: Some(script.name),
                    script: Some(script.command),
                    ..Default::default()
                },
                stop_for,
                cx,
            );
        }
        self.phone_terminal_changed();
    }
}
