use super::{Action, Context, Sidebar};
use bruhs_models::logic::attachments::UploadedFile;
use std::{collections::VecDeque, sync::Arc, time::Duration};

mod first;
mod pending;
pub(crate) use pending::Pending;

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

/// The parent title and frozen conversation up to the selected reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleSource {
    pub title: String,
    pub turns: Vec<TitleTurn>,
}

/// What a title host needs to suggest a better title for one thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleRequest {
    /// The model the thread runs on, for choosing the title model.
    pub thread_model: String,
    pub title: String,
    pub project: String,
    /// The working directory for the current checkout.
    pub project_path: String,
    /// Project root whose title model applies even in a worktree.
    pub settings_path: String,
    pub source: Option<TitleSource>,
    pub turns: Vec<TitleTurn>,
}

/// Whether the title provider may be tried again for this first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstTitleFailure {
    Temporary,
    Permanent,
}

/// Suggests thread titles with the user's title model.
pub trait TitleHost: Send + Sync {
    /// Runs on a worker and may block. The error is a sentence the user reads.
    fn regenerate(&self, request: &TitleRequest) -> Result<String, String>;

    /// Optionally refine the local title from the first user message only.
    /// Manual-only hosts keep the local title without invoking a model.
    fn first_title(&self, request: &TitleRequest) -> Result<String, FirstTitleFailure> {
        Ok(request.title.clone())
    }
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
pub(crate) enum Failure {
    First(FirstTitleFailure),
    Manual(String),
}

#[derive(Clone)]
pub(crate) enum Event {
    Resume(std::time::Instant),
    First(u64),
    Regenerate(u64),
    Done {
        id: String,
        previous: String,
        result: Result<String, Failure>,
    },
    Expire,
}

#[derive(Default)]
pub(crate) struct Titles {
    pub(crate) instructions: String,
    pub(crate) scoped: std::collections::BTreeMap<String, String>,
    pub(crate) host: Option<Arc<dyn TitleHost>>,
    waiting: VecDeque<first::Job>,
    delayed: VecDeque<(std::time::Instant, first::Job)>,
    running: Option<first::Job>,
    pub(crate) status: Option<String>,
}

impl Titles {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(crate) fn pending(&self, id: &str) -> bool {
        self.jobs().any(|job| job.id == id)
    }
}

impl Sidebar {
    pub(crate) fn title_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Resume(deadline) => {
                self.titles.resume(deadline, cx);
                self.start_title(cx);
                self.refresh();
            }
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
                let reply = &self.threads[id].reply;
                if reply.title_turns().is_empty()
                    && !reply
                        .fork()
                        .is_some_and(|fork| fork.title_text().next().is_some())
                {
                    self.show_thread_status("Send a message first, then regenerate the title.", cx);
                    return;
                }
                self.titles.waiting.push_back(first::Job {
                    id: id.clone(),
                    initial: None,
                });
                cx.announce("Regenerating title");
                self.start_title(cx);
                self.refresh();
            }
            Event::Done {
                id,
                previous,
                result,
            } => {
                let Some(job) = self.titles.running.take_if(|job| job.id == id) else {
                    return;
                };
                let manual = job.initial.is_none();
                if manual
                    || self
                        .threads
                        .get(&id)
                        .is_some_and(|thread| job.current(thread))
                {
                    if matches!(result, Err(Failure::First(FirstTitleFailure::Temporary))) {
                        self.titles.defer(job, cx);
                    } else {
                        self.finish_title(&id, &previous, result, manual, cx);
                    }
                }
                if !manual {
                    self.schedule_checkpoint(cx, false);
                }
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
        while let Some(job) = self.titles.waiting.pop_front() {
            let Some(thread) = self
                .threads
                .get(&job.id)
                .filter(|thread| job.current(thread))
            else {
                continue;
            };
            let source = thread.reply.fork().map(|fork| {
                let parent = self
                    .threads
                    .get(&fork.parent)
                    .map_or(&fork.title, |t| &t.title);
                (parent.clone(), Arc::clone(fork))
            });
            let mut request = TitleRequest {
                source: None,
                thread_model: thread.model.id.clone(),
                title: thread.title.clone(),
                project: self.project_name(thread).to_owned(),
                project_path: thread.reply.project_path().to_owned(),
                settings_path: thread.reply.settings_path().to_owned(),
                turns: job.turns(thread),
            };
            let previous = request.title.clone();
            let thread_id = job.id.clone();
            let initial = job.initial.is_some();
            if cx.submit(WORK, move || {
                request.source = source.map(|(title, fork)| TitleSource {
                    title,
                    turns: fork
                        .title_text()
                        .map(|(from_user, text)| TitleTurn {
                            from_user,
                            text: text.to_owned(),
                            files: Vec::new(),
                        })
                        .collect(),
                });
                Action::Title(Event::Done {
                    id: thread_id,
                    previous,
                    result: if initial {
                        host.first_title(&request).map_err(Failure::First)
                    } else {
                        host.regenerate(&request).map_err(Failure::Manual)
                    },
                })
            }) {
                self.titles.running = Some(job);
            } else {
                self.titles.waiting.push_front(job);
            }
            return;
        }
    }

    fn finish_title(
        &mut self,
        id: &str,
        previous: &str,
        result: Result<String, Failure>,
        manual: bool,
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
                if !manual {
                    return;
                }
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
            Err(Failure::First(_)) => {}
            Err(Failure::Manual(reason)) => {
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
