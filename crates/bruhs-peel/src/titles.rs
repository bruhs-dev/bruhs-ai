use super::{Action, Context, Sidebar};
use bruhs_models::logic::attachments::UploadedFile;
use std::{collections::VecDeque, sync::Arc, time::Duration};

mod first;

const WORK: peel::Key = "regenerate-title";
pub(crate) const STATUS: peel::Key = "thread-status";
const STATUS_MS: u64 = 6_000;
const GENERAL: &str = "New thread";

/// A settled message the title model reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleTurn {
    pub from_user: bool,
    pub text: String,
    pub files: Vec<UploadedFile>,
}

/// What a title host needs to suggest a better title for one thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleRequest {
    /// The model the thread runs on, for choosing the title model.
    pub thread_model: String,
    pub title: String,
    pub project: String,
    pub project_path: String,
    pub turns: Vec<TitleTurn>,
}

/// Suggests thread titles with the user's title model.
pub trait TitleHost: Send + Sync {
    /// Runs on a worker and may block. The error is a sentence the user reads.
    fn regenerate(&self, request: &TitleRequest) -> Result<String, String>;
}

impl crate::chat::DesktopServices {
    /// Offer Regenerate title in the thread menu.
    #[must_use]
    pub fn with_titles(mut self, host: impl TitleHost + 'static) -> Self {
        self.titles = Some(Arc::new(host));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    First(u64),
    Regenerate(u64),
    Done {
        id: String,
        previous: String,
        result: Result<String, String>,
    },
    Expire,
}

#[derive(Default)]
pub(crate) struct Titles {
    pub(crate) instructions: String,
    pub(crate) scoped: std::collections::BTreeMap<String, String>,
    pub(crate) host: Option<Arc<dyn TitleHost>>,
    waiting: VecDeque<String>,
    running: Option<String>,
    pub(crate) status: Option<String>,
}

impl Titles {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(crate) fn pending(&self, id: &str) -> bool {
        self.running.as_deref() == Some(id) || self.waiting.iter().any(|w| w == id)
    }
}

impl Sidebar {
    pub(crate) fn title_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::First(key) => self.name_first_turn(key, cx),
            Event::Regenerate(key) => {
                let Some(id) = self.ids.get(usize::try_from(key).unwrap_or(usize::MAX)) else {
                    return;
                };
                if !self.titles.available()
                    || !self.threads.contains_key(id)
                    || self.titles.pending(id)
                {
                    return;
                }
                if self.threads[id].reply.title_turns().is_empty() {
                    self.show_thread_status("Send a message first, then regenerate the title.", cx);
                    return;
                }
                self.titles.waiting.push_back(id.clone());
                cx.announce("Regenerating title");
                self.start_title(cx);
                self.refresh();
            }
            Event::Done {
                id,
                previous,
                result,
            } => {
                if self.titles.running.as_deref() == Some(id.as_str()) {
                    self.titles.running = None;
                }
                self.finish_title(&id, &previous, result, cx);
                self.start_title(cx);
                self.refresh();
            }
            Event::Expire => self.titles.status = None,
        }
    }

    fn start_title(&mut self, cx: &mut Context<Action>) {
        if self.titles.running.is_some() {
            return;
        }
        let Some(host) = self.titles.host.clone() else {
            return;
        };
        while let Some(id) = self.titles.waiting.pop_front() {
            let Some(thread) = self.threads.get(&id) else {
                continue;
            };
            let request = TitleRequest {
                thread_model: thread.model.id.clone(),
                title: thread.title.clone(),
                project: self.project_name(thread).to_owned(),
                project_path: thread.reply.project_path().to_owned(),
                turns: thread.reply.title_turns(),
            };
            let previous = request.title.clone();
            let thread_id = id.clone();
            if cx.submit(WORK, move || {
                Action::Title(Event::Done {
                    id: thread_id,
                    previous,
                    result: host.regenerate(&request),
                })
            }) {
                self.titles.running = Some(id);
            } else {
                self.titles.waiting.push_front(id);
            }
            return;
        }
    }

    fn finish_title(
        &mut self,
        id: &str,
        previous: &str,
        result: Result<String, String>,
        cx: &mut Context<Action>,
    ) {
        let Some(thread) = self.threads.get_mut(id) else {
            return;
        };
        if thread.title != previous {
            return;
        }
        match result {
            Ok(title) if title.trim().is_empty() || title == GENERAL || title == previous => {
                self.show_thread_status(
                    "The suggested title matched the current one, so nothing changed.",
                    cx,
                );
            }
            Ok(title) => {
                let key = thread.key;
                if let Some(writer) = &mut self.workspace_copy {
                    writer.save_title(key, id, &title, cx);
                }
                thread.title = title;
                if self.layout.inline {
                    self.details = None;
                }
                self.schedule_checkpoint(cx, false);
            }
            Err(reason) => {
                self.show_thread_status(
                    &format!("Couldn’t regenerate the thread title. {reason}"),
                    cx,
                );
            }
        }
    }

    pub(crate) fn show_thread_status(&mut self, message: &str, cx: &mut Context<Action>) {
        cx.announce(message);
        self.titles.status = Some(message.to_owned());
        cx.after(
            STATUS,
            Duration::from_millis(STATUS_MS),
            Action::Title(Event::Expire),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{TitleHost, TitleRequest};
    use crate::{snapshot, EpochMs, Sidebar};
    use peel::{Control, Input, Role, Session};
    use std::sync::{Arc, Mutex};

    struct Host {
        reply: Result<String, String>,
        seen: Arc<Mutex<Vec<TitleRequest>>>,
    }

    impl TitleHost for Host {
        fn regenerate(&self, request: &TitleRequest) -> Result<String, String> {
            self.seen.lock().unwrap().push(request.clone());
            self.reply.clone()
        }
    }

    pub(crate) fn threads() -> Sidebar {
        let saved = serde_json::json!({
            "current_model": "claude-sonnet-4-6",
            "threads": [
                {"id":"a","title":"Asked","project_name":"Repo","project_path":"/repo","model_id":"claude-sonnet-4-6","updated_at_ms":4102444800000_u64,"messages":[
                    {"role":"user","content":"Make the sidebar match"},
                    {"role":"assistant","content":"Done","model":"claude-sonnet-4-6"}
                ]},
                {"id":"b","title":"Fresh","project_name":"","model_id":"claude-opus-4-1","updated_at_ms":4102444700000_u64,"messages":[]}
            ],
            "active_thread_id": "a"
        });
        snapshot::decode(&serde_json::to_vec(&saved).unwrap(), EpochMs::now()).unwrap()
    }

    fn session(reply: Result<String, String>) -> (Session<Sidebar>, Arc<Mutex<Vec<TitleRequest>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut sidebar = threads();
        sidebar.titles.host = Some(Arc::new(Host {
            reply,
            seen: seen.clone(),
        }));
        sidebar.refresh();
        (Session::new(sidebar, 1280., 640.), seen)
    }

    fn settle(ui: &mut Session<Sidebar>) {
        for request in ui.take_requests() {
            if request.delay().is_none() {
                if let Some(done) = request.run() {
                    ui.complete(done);
                }
            }
        }
    }

    pub(crate) fn labels(ui: &Session<Sidebar>, key: u64) -> Vec<(String, bool)> {
        let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
            panic!("thread list");
        };
        let row = &rows.items()[rows.position(key).unwrap()];
        row.commands
            .as_ref()
            .unwrap()
            .iter()
            .filter(|c| !c.is_separator())
            .map(|c| (c.label.to_string(), row.command_enabled(c.key)))
            .collect()
    }

    #[test]
    fn regenerate_title_renames_from_the_saved_conversation() {
        let (mut ui, seen) = session(Ok("Sidebar parity".into()));
        let key = ui.model().threads["a"].key;
        assert!(labels(&ui, key).contains(&("Regenerate title".into(), true)));
        assert!(ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
        assert!(labels(&ui, key).contains(&("Regenerating…".into(), false)));
        assert!(!ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
        settle(&mut ui);
        assert!(labels(&ui, key).contains(&("Regenerate title".into(), true)));
        assert_eq!(ui.model().threads["a"].title, "Sidebar parity");
        let request = seen.lock().unwrap()[0].clone();
        assert_eq!(request.title, "Asked");
        assert_eq!(request.project, "Repo");
        assert_eq!(request.project_path, "/repo");
        assert_eq!(request.thread_model, "claude-sonnet-4-6");
        assert_eq!(
            request
                .turns
                .iter()
                .map(|t| (t.from_user, t.text.as_str()))
                .collect::<Vec<_>>(),
            [(true, "Make the sidebar match"), (false, "Done")]
        );
    }

    #[test]
    fn regenerate_title_reports_failures_unchanged_titles_and_empty_threads() {
        let (mut ui, seen) = session(Err("The selected model timed out.".into()));
        let key = ui.model().threads["a"].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
        settle(&mut ui);
        assert_eq!(ui.model().threads["a"].title, "Asked");
        let failed = "Couldn’t regenerate the thread title. The selected model timed out.";
        assert!(ui.find(Role::Label, failed).is_some());
        let empty = ui.model().threads["b"].key;
        assert!(ui.input("threads", Input::ContextMenu(empty, "regenerate-title")));
        assert!(ui
            .find(
                Role::Label,
                "Send a message first, then regenerate the title."
            )
            .is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (mut ui, _) = session(Ok("Asked".into()));
        assert!(ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
        settle(&mut ui);
        let same = "The suggested title matched the current one, so nothing changed.";
        assert!(ui.find(Role::Label, same).is_some());
        ui.dispatch(crate::Action::Title(super::Event::Expire));
        assert!(ui.find(Role::Label, same).is_none());
    }

    #[test]
    fn a_rename_during_regeneration_wins() {
        let (mut ui, _) = session(Ok("Sidebar parity".into()));
        let key = ui.model().threads["a"].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
        assert!(ui.input("threads", Input::ContextMenu(key, "rename")));
        assert!(ui.input("rename", Input::Edit("Mine".into())));
        assert!(ui.input("rename", Input::Activate));
        settle(&mut ui);
        assert_eq!(ui.model().threads["a"].title, "Mine");
    }

    #[test]
    fn regenerate_title_is_hidden_without_a_title_service() {
        let mut ui = Session::new(threads(), 1280., 640.);
        let key = ui.model().threads["a"].key;
        assert!(!labels(&ui, key)
            .iter()
            .any(|(label, _)| label.starts_with("Regenerat")));
        assert!(!ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
    }
}
