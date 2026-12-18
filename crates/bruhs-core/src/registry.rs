//! In-memory registry of background tasks (backgrounded Bash commands)
//! started by agent turns. Listeners get every change as a [`TaskEvent`].
//!
//! Listeners run on the mutating thread, after every lock is released, so a
//! listener may call back into the registry (including `subscribe` /
//! `unsubscribe`). Finished tasks are kept for the UI up to
//! [`MAX_FINISHED_TASKS`]; older ones are evicted with a `Removed` event.

use crate::models::{BackgroundTask, TaskEvent, TaskKind, TaskStatus};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

const LOG_TAIL_MAX: usize = 64 * 1024;

/// Finished (non-running) tasks kept before the oldest are evicted.
pub const MAX_FINISHED_TASKS: usize = 200;

type TaskListener = Arc<dyn Fn(&TaskEvent) + Send + Sync>;
type TaskListeners = Vec<Option<TaskListener>>;
type TaskMap = HashMap<String, BackgroundTask>;

fn now_ms() -> i64 {
    bruhs_models::EpochMs::now().as_millis()
}

/// Evict the oldest finished tasks beyond [`MAX_FINISHED_TASKS`]; returns
/// the evicted ids. Running tasks are never evicted.
fn evict_finished(tasks: &mut TaskMap) -> Vec<String> {
    let mut finished: Vec<(i64, i64, String)> = tasks
        .values()
        .filter(|t| t.status != TaskStatus::Running)
        .map(|t| {
            (
                t.ended_at.unwrap_or(t.started_at),
                t.started_at,
                t.id.clone(),
            )
        })
        .collect();
    let excess = finished.len().saturating_sub(MAX_FINISHED_TASKS);
    if excess == 0 {
        return Vec::new();
    }
    finished.sort();
    finished
        .into_iter()
        .take(excess)
        .map(|(_, _, id)| {
            tasks.remove(&id);
            id
        })
        .collect()
}

/// Fields [`BackgroundTaskRegistry::update`] sets; `None` leaves a field as
/// it is.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaskUpdate {
    pub status: Option<TaskStatus>,
    pub ended_at: Option<i64>,
    pub exit_code: Option<i32>,
}

#[cfg(any(test, feature = "test-support"))]
impl TaskUpdate {
    /// The task exited with `exit_code` at `ended_at`.
    pub fn exited(ended_at: i64, exit_code: i32) -> Self {
        Self {
            status: Some(TaskStatus::Exited),
            ended_at: Some(ended_at),
            exit_code: Some(exit_code),
        }
    }
}

/// Why [`BackgroundTaskRegistry::remove`] kept a task.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RemoveTaskError {
    #[error("no background task {0}")]
    NotFound(String),
    /// Running tasks are removed only once they finish.
    #[error("background task {0} is still running")]
    StillRunning(String),
}

pub struct BackgroundTaskRegistry {
    tasks: Mutex<TaskMap>,
    listeners: Mutex<TaskListeners>,
    /// Bumped after every change, for async consumers that only need to
    /// know that something changed (see [`Self::watch_changes`]).
    changes: watch::Sender<u64>,
}

impl BackgroundTaskRegistry {
    pub fn new() -> Self {
        Self {
            tasks: Mutex::new(HashMap::new()),
            listeners: Mutex::new(Vec::new()),
            changes: watch::Sender::new(0),
        }
    }

    /// A receiver that is marked changed after every change to the tasks.
    /// Unlike [`Self::subscribe`] it needs no unsubscribe: dropping the
    /// receiver is enough.
    pub fn watch_changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Deliver `events` to a snapshot of the listeners, with no lock held.
    fn emit_all(&self, events: &[TaskEvent]) {
        if events.is_empty() {
            return;
        }
        self.changes
            .send_modify(|version| *version = version.wrapping_add(1));
        let listeners: Vec<TaskListener> =
            self.lock_listeners().iter().flatten().cloned().collect();
        for event in events {
            for listener in &listeners {
                listener(event);
            }
        }
    }

    fn emit(&self, event: TaskEvent) {
        self.emit_all(&[event]);
    }

    fn lock_tasks(&self) -> MutexGuard<'_, TaskMap> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_listeners(&self) -> MutexGuard<'_, TaskListeners> {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn register(
        &self,
        thread_id: impl Into<String>,
        kind: TaskKind,
        label: impl Into<String>,
        meta: serde_json::Value,
    ) -> BackgroundTask {
        let task = BackgroundTask {
            id: bruhs_models::Uuid::new_v4().to_string(),
            thread_id: thread_id.into(),
            parent_task_id: None,
            kind,
            label: label.into(),
            status: TaskStatus::Running,
            started_at: now_ms(),
            ended_at: None,
            exit_code: None,
            meta,
            log_tail: String::new(),
        };
        {
            let mut tasks = self.lock_tasks();
            tasks.insert(task.id.clone(), task.clone());
        }
        self.emit(TaskEvent::Created(task.clone()));
        task
    }

    /// Test fixture: set status / end time / exit code directly. Production
    /// code finishes tasks through `mark_stream_ended` / `mark_stream_killed`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn update(&self, id: &str, update: TaskUpdate) {
        let events = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return;
            };
            if let Some(status) = update.status {
                task.status = status;
            }
            if update.ended_at.is_some() {
                task.ended_at = update.ended_at;
            }
            if update.exit_code.is_some() {
                task.exit_code = update.exit_code;
            }
            let mut events = vec![TaskEvent::Updated(task.clone())];
            events.extend(
                evict_finished(&mut tasks)
                    .into_iter()
                    .map(TaskEvent::Removed),
            );
            drop(tasks);
            events
        };
        self.emit_all(&events);
    }

    /// Append to a task's log tail (capped at 64 KiB).
    pub fn append_log(&self, id: &str, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        let updated = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return;
            };
            task.log_tail.push_str(chunk);
            // If over cap, trim from the front to keep the tail
            if task.log_tail.len() > LOG_TAIL_MAX {
                let excess = task.log_tail.len() - LOG_TAIL_MAX;
                // Advance past a char boundary
                let trim_at = task
                    .log_tail
                    .char_indices()
                    .map(|(i, _)| i)
                    .find(|&i| i >= excess)
                    .unwrap_or(excess);
                task.log_tail = task.log_tail[trim_at..].to_string();
            }
            let updated = task.clone();
            drop(tasks);
            updated
        };
        self.emit(TaskEvent::Updated(updated));
    }

    /// Update a task's display label.
    pub fn update_label(&self, id: &str, label: impl Into<String>) {
        let label = label.into();
        let updated = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return;
            };
            if task.label == label {
                return;
            }
            task.label = label;
            let updated = task.clone();
            drop(tasks);
            updated
        };
        self.emit(TaskEvent::Updated(updated));
    }

    /// Merge JSON object keys into `task.meta`.
    pub fn merge_meta(&self, id: &str, patch: serde_json::Value) {
        let Some(entries) = patch.as_object() else {
            return;
        };
        let updated = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return;
            };
            if !task.meta.is_object() {
                task.meta = serde_json::json!({});
            }
            if let Some(target) = task.meta.as_object_mut() {
                for (key, value) in entries {
                    target.insert(key.clone(), value.clone());
                }
            }
            let updated = task.clone();
            drop(tasks);
            updated
        };
        self.emit(TaskEvent::Updated(updated));
    }

    /// Transition one running task to a terminal status, optionally appending
    /// a completion summary to its log tail.
    pub fn complete_task(
        &self,
        id: &str,
        status: TaskStatus,
        exit_code: Option<i32>,
        note: Option<&str>,
    ) -> bool {
        let events = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return false;
            };
            if task.status != TaskStatus::Running {
                return false;
            }
            task.status = status;
            task.ended_at = Some(now_ms());
            if exit_code.is_some() {
                task.exit_code = exit_code;
            }
            if let Some(note) = note.map(str::trim).filter(|s| !s.is_empty()) {
                if !task.log_tail.is_empty() && !task.log_tail.ends_with('\n') {
                    task.log_tail.push('\n');
                }
                task.log_tail.push_str(note);
                if task.log_tail.len() > LOG_TAIL_MAX {
                    let excess = task.log_tail.len() - LOG_TAIL_MAX;
                    let trim_at = task
                        .log_tail
                        .char_indices()
                        .map(|(i, _)| i)
                        .find(|&i| i >= excess)
                        .unwrap_or(excess);
                    task.log_tail = task.log_tail[trim_at..].to_string();
                }
            }
            let mut events = vec![TaskEvent::Updated(task.clone())];
            events.extend(
                evict_finished(&mut tasks)
                    .into_iter()
                    .map(TaskEvent::Removed),
            );
            drop(tasks);
            events
        };
        self.emit_all(&events);
        true
    }

    /// Stop a single running task (marks it `Killed`). Returns `NotFound` if
    /// no task has `id`.
    pub fn stop_task(&self, id: &str) -> Result<BackgroundTask, RemoveTaskError> {
        let (task, events) = {
            let mut tasks = self.lock_tasks();
            let Some(task) = tasks.get_mut(id) else {
                return Err(RemoveTaskError::NotFound(id.to_string()));
            };
            if task.status == TaskStatus::Running {
                task.status = TaskStatus::Killed;
                task.ended_at = Some(now_ms());
                let updated = task.clone();
                let mut events = vec![TaskEvent::Updated(updated.clone())];
                events.extend(
                    evict_finished(&mut tasks)
                        .into_iter()
                        .map(TaskEvent::Removed),
                );
                drop(tasks);
                (updated, events)
            } else {
                let existing = task.clone();
                drop(tasks);
                (existing, Vec::new())
            }
        };
        self.emit_all(&events);
        Ok(task)
    }

    /// Running task ids in `thread_id` whose `meta[key]` equals `value`
    /// (case-insensitive for string values).
    pub fn find_running_by_meta(&self, thread_id: &str, key: &str, value: &str) -> Vec<String> {
        let tasks = self.lock_tasks();
        tasks
            .values()
            .filter(|t| {
                t.thread_id == thread_id
                    && t.status == TaskStatus::Running
                    && t.meta
                        .get(key)
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|v| v.eq_ignore_ascii_case(value))
            })
            .map(|t| t.id.clone())
            .collect()
    }

    /// Complete every running task of `kind` belonging to `thread_id`.
    pub fn finish_thread_kind(&self, thread_id: &str, kind: TaskKind, status: TaskStatus) {
        self.finish_where(|t| t.thread_id == thread_id && t.kind == kind, status);
    }

    /// Whether `thread_id` currently has any running background task, subagent,
    /// or teamwork worker.
    pub fn has_running_for_thread(&self, thread_id: &str) -> bool {
        let tasks = self.lock_tasks();
        tasks
            .values()
            .any(|t| t.thread_id == thread_id && t.status == TaskStatus::Running)
    }

    /// Distinct thread ids that currently have at least one running task.
    pub fn running_thread_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = {
            let tasks = self.lock_tasks();
            tasks
                .values()
                .filter(|t| t.status == TaskStatus::Running)
                .map(|t| t.thread_id.clone())
                .collect()
        };
        ids.sort();
        ids.dedup();
        ids
    }

    /// Remove a finished task.
    ///
    /// # Errors
    ///
    /// [`RemoveTaskError::NotFound`] for an unknown id and
    /// [`RemoveTaskError::StillRunning`] for a running task (which is kept).
    pub fn remove(&self, id: &str) -> Result<(), RemoveTaskError> {
        {
            let mut tasks = self.lock_tasks();
            match tasks.get(id) {
                None => return Err(RemoveTaskError::NotFound(id.to_string())),
                Some(task) if task.status == TaskStatus::Running => {
                    return Err(RemoveTaskError::StillRunning(id.to_string()))
                }
                Some(_) => tasks.remove(id),
            };
        }
        self.emit(TaskEvent::Removed(id.to_string()));
        Ok(())
    }

    /// Move every running task `selected` picks to `status`, then evict the
    /// oldest finished tasks beyond the cap.
    fn finish_where(&self, selected: impl Fn(&BackgroundTask) -> bool, status: TaskStatus) {
        let events: Vec<TaskEvent> = {
            let mut tasks = self.lock_tasks();
            let ended_at = now_ms();
            let mut events: Vec<TaskEvent> = tasks
                .values_mut()
                .filter(|t| t.status == TaskStatus::Running && selected(t))
                .map(|t| {
                    t.status = status.clone();
                    t.ended_at = Some(ended_at);
                    TaskEvent::Updated(t.clone())
                })
                .collect();
            events.extend(
                evict_finished(&mut tasks)
                    .into_iter()
                    .map(TaskEvent::Removed),
            );
            drop(tasks);
            events
        };
        self.emit_all(&events);
    }

    /// Every running task of `thread_id` exited with its turn.
    pub fn mark_stream_ended(&self, thread_id: &str) {
        self.finish_where(|t| t.thread_id == thread_id, TaskStatus::Exited);
    }

    /// Every running task of `thread_id` was killed with its turn.
    pub fn mark_stream_killed(&self, thread_id: &str) {
        self.finish_where(|t| t.thread_id == thread_id, TaskStatus::Killed);
    }

    /// The running tasks among `ids` exited with the turn that started them.
    /// Asynchronous teamwork/subagent tasks marked `meta.persists_after_turn = true`
    /// remain running after a normal turn end so the thread stays in Working
    /// status while background workers execute.
    pub fn mark_tasks_ended(&self, ids: &[String]) {
        self.finish_where(
            |t| {
                ids.contains(&t.id)
                    && !t
                        .meta
                        .get("persists_after_turn")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false)
            },
            TaskStatus::Exited,
        );
    }

    /// The running tasks among `ids` were killed with the turn that started
    /// them.
    pub fn mark_tasks_killed(&self, ids: &[String]) {
        self.finish_where(|t| ids.contains(&t.id), TaskStatus::Killed);
    }

    pub fn get_all(&self) -> Vec<BackgroundTask> {
        let tasks = self.lock_tasks();
        tasks.values().cloned().collect()
    }

    pub fn get_by_thread(&self, thread_id: &str) -> Vec<BackgroundTask> {
        let tasks = self.lock_tasks();
        tasks
            .values()
            .filter(|t| t.thread_id == thread_id)
            .cloned()
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<BackgroundTask> {
        let tasks = self.lock_tasks();
        tasks.get(id).cloned()
    }

    /// Subscribe a listener; returns its index for use with `unsubscribe`.
    pub fn subscribe(&self, callback: impl Fn(&TaskEvent) + Send + Sync + 'static) -> usize {
        let mut listeners = self.lock_listeners();
        let index = listeners.len();
        listeners.push(Some(Arc::new(callback)));
        index
    }

    /// Unsubscribe by the index returned from `subscribe`.
    pub fn unsubscribe(&self, index: usize) {
        let mut listeners = self.lock_listeners();
        if let Some(slot) = listeners.get_mut(index) {
            *slot = None;
        }
    }
}

impl Default for BackgroundTaskRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
