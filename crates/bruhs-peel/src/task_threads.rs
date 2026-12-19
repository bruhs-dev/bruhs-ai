use super::{appearance, Action, Context, Sidebar};
use peel::{column, label, row, spacer, ControlStyle, Dialog, Rect, Rgb, TextStyle};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const WORK: peel::Key = "task-thread-delete";
const FAILED_OK: peel::Key = "task-thread-failed-ok";
const KEPT: &str =
    "The conversation is still running, so it was kept. Delete it again when it finishes.";

/// Deletes a thread that scheduled tasks reply in, with those tasks.
pub trait TaskThreadHost: Send + Sync {
    /// Runs on a worker and may block. The error is a sentence the user reads.
    fn delete(&self, thread_id: &str, tasks: &BTreeSet<String>) -> Result<(), String>;
}

impl crate::chat::DesktopServices {
    /// Offer Delete thread on threads that scheduled tasks reply in.
    #[must_use]
    pub fn with_task_threads(mut self, host: impl TaskThreadHost + 'static) -> Self {
        self.task_threads = Some(Arc::new(host));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    Deleted(String, Result<(), String>),
    Dismiss,
}

#[derive(Default)]
pub(crate) struct TaskThreads {
    pub(crate) host: Option<Arc<dyn TaskThreadHost>>,
    pub(crate) names: BTreeMap<String, BTreeMap<String, String>>,
    failed: Option<String>,
}

pub(crate) fn names(
    links: &std::collections::HashMap<String, serde_json::Value>,
) -> BTreeMap<String, BTreeMap<String, String>> {
    links
        .iter()
        .map(|(thread, tasks)| {
            let tasks = tasks
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(id, name)| Some((id.clone(), name.as_str()?.to_owned())))
                .collect();
            (thread.clone(), tasks)
        })
        .collect()
}

pub(crate) fn detail(tasks: Option<&BTreeMap<String, String>>) -> String {
    let mut names = tasks.into_iter().flat_map(BTreeMap::values);
    match (names.next(), names.next()) {
        (None, _) => bruhs_models::logic::sidebar::THREAD_DELETE_DETAIL.to_owned(),
        (Some(name), None) => {
            format!("This deletes the chat history and the linked scheduled task \u{201c}{name}\u{201d}.")
        }
        (Some(_), Some(_)) => {
            let tasks = tasks.expect("two names");
            format!(
                "This deletes the chat history and {} linked scheduled tasks.\n\n{}",
                tasks.len(),
                tasks.values().cloned().collect::<Vec<_>>().join("\n")
            )
        }
    }
}

impl TaskThreads {
    pub(crate) fn failing(&self) -> bool {
        self.failed.is_some()
    }
}

impl Sidebar {
    fn task_thread(&self, id: &str) -> bool {
        self.task_linked.contains(id) && bruhs_models::ids::ThreadId::try_from(id).is_ok()
    }

    pub(super) fn task_linked_removable(&self, id: &str) -> bool {
        !self.task_thread(id) || self.task_threads.host.is_some()
    }

    pub(super) fn removal_detail(&self, id: &str) -> String {
        if self.task_thread(id) {
            detail(self.task_threads.names.get(id))
        } else {
            bruhs_models::logic::sidebar::THREAD_DELETE_DETAIL.to_owned()
        }
    }

    pub(super) fn delete_task_thread(&mut self, key: u64, cx: &mut Context<Action>) -> bool {
        let id = self.id(key).to_owned();
        if !self.task_thread(&id) {
            return false;
        }
        let Some(host) = self.task_threads.host.clone() else {
            return true;
        };
        let tasks: BTreeSet<String> = self
            .task_threads
            .names
            .get(&id)
            .map(|tasks| tasks.keys().cloned().collect())
            .unwrap_or_default();
        let started = cx.submit(WORK, move || {
            let result = host.delete(&id, &tasks);
            Action::TaskThread(Event::Deleted(id, result))
        });
        if !started {
            self.task_threads.failed = Some("Another deletion is still running.".to_owned());
            cx.focus(FAILED_OK);
        }
        true
    }

    pub(super) fn task_thread_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Deleted(id, Ok(())) => {
                if let Some(key) = self.threads.get(&id).map(|thread| thread.key) {
                    self.remove_thread(key, cx);
                }
                if self.threads.contains_key(&id) {
                    self.task_threads.failed = Some(KEPT.to_owned());
                    cx.focus(FAILED_OK);
                } else {
                    self.task_linked.remove(&id);
                    self.task_threads.names.remove(&id);
                }
            }
            Event::Deleted(_, Err(reason)) => {
                self.task_threads.failed = Some(reason);
                cx.focus(FAILED_OK);
            }
            Event::Dismiss => {
                self.task_threads.failed = None;
                cx.focus("threads");
            }
        }
    }

    pub(super) fn task_thread_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let reason = self.task_threads.failed.as_deref()?;
        let dismiss = Action::TaskThread(Event::Dismiss);
        let controls = appearance::controls();
        let (theme, prose) = (controls.theme, controls.prose);
        let ink = |index: usize| Some(Rgb::from_hex(prose.palette.text[index]));
        let width = (bounds.width - 24.).clamp(0., 448.);
        let height = (bounds.height - 24.).clamp(0., 150.);
        let question = label(
            "task-thread-failed",
            "Couldn\u{2019}t delete the conversation",
        )
        .height(21)
        .control_style(ControlStyle {
            text: TextStyle {
                font: prose.heading,
                size: 16,
                foreground: ink(0),
                ..theme.body
            },
            ..Default::default()
        });
        let detail = label("task-thread-failed-reason", reason)
            .height(36)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: ink(2),
                    ..appearance::small_action()
                },
                wrap_label: true,
                ..Default::default()
            });
        let buttons = row([
            spacer(),
            controls
                .button(
                    FAILED_OK,
                    "OK",
                    dismiss.clone(),
                    bruhs_ui::controls::ButtonStyle::Ghost,
                    controls.modal_surface(),
                )
                .width(56),
        ])
        .height(28);
        let body = column([
            question,
            spacer().height(10),
            detail,
            spacer().height(24),
            buttons,
        ])
        .gap(0)
        .padding_xy(16, 16);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: appearance::modal_panel(body),
            dismiss,
        })
    }
}

#[cfg(test)]
mod tests;
