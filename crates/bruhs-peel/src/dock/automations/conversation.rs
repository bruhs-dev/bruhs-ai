//! A saved task can have its own conversation even when recent runs are empty.
use super::*;
use bruhs_models::{
    crew::{composer_block, may_have_more, task_transcript, TranscriptItem},
    ids::ThreadId,
};
use peel::{document, editor, TextBuffer};
use std::collections::HashSet;

const TICK: Key = "automation-chat-tick";
const UPDATE: Key = "automation-chat-update";
const READ_PAGE: Key = "automation-chat-page";
const SEND: Key = "automation-chat-send";
const MESSAGE: Key = "automation-message";

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Link {
    task: String,
    agent: String,
    thread: ThreadId,
    project: String,
}

#[derive(Clone)]
pub(crate) enum Change {
    Open(Link),
    Back,
    Refresh,
    Earlier,
    Check(u64),
    Updated(u64, Result<Arc<Vec<ReactiveRun>>, String>),
    Loaded(u64, Option<String>, Result<Arc<Vec<ReactiveRun>>, String>),
    Draft(String),
    Send(u64),
    Sent(u64, Result<Arc<ReactiveRun>, String>),
}

fn action_for(change: Change) -> Action {
    edit(Edit::Conversation(change))
}

#[derive(Default)]
pub(super) struct Conversations {
    open: Option<Chat>,
    drafts: Vec<(Link, String)>,
    detached: Option<(u64, Link)>,
}

struct Chat {
    id: u64,
    link: Link,
    title: String,
    author: String,
    writable: bool,
    sending: bool,
    reading: bool,
    ready: bool,
    error: Option<String>,
    cursor: Option<String>,
    draft: String,
    runs: Vec<ReactiveRun>,
    text: TextSnapshot,
}

impl Automations {
    fn link(&self) -> Option<Link> {
        if !cfg!(target_os = "macos")
            || self.history
            || self.routine.is_some()
            || self.tab != Tab::Scheduled
        {
            return None;
        }
        let snapshot = self.data.remote.as_ref()?;
        let task = self.task()?;
        if !task.subscription.task_conversation.has_destination() {
            return None;
        }
        let thread = snapshot.task_threads.get(&task.subscription.id)?.clone();
        Some(Link {
            task: task.subscription.id,
            agent: task.agent.id,
            thread,
            project: task.agent.project_path,
        })
    }

    pub(super) fn open_thread_button(&self) -> Option<View<Action>> {
        let link = self.link()?;
        Some(
            button(
                "automation-open-thread",
                "Open thread",
                action_for(Change::Open(link)),
            )
            .enabled(self.conversations.detached.is_none()),
        )
    }

    fn read_messages(&mut self, earlier: bool, cx: &mut Context<Action>) {
        let (Some(chat), Some(host)) = (&mut self.conversations.open, self.host.clone()) else {
            return;
        };
        if chat.reading || chat.sending {
            return;
        }
        let before = if earlier {
            let Some(cursor) = chat.cursor.clone() else {
                return;
            };
            Some(cursor)
        } else {
            None
        };
        let data = self.data.clone();
        let link = chat.link.clone();
        let id = chat.id;
        chat.stop_updates(cx);
        chat.reading = true;
        chat.error = None;
        cx.latest(READ_PAGE, move || {
            let result = link
                .page(host.as_ref(), &data, before.as_deref())
                .map(Arc::new);
            action_for(Change::Loaded(id, before, result))
        });
    }

    fn conversation_event(&mut self, change: Change, writable: bool, cx: &mut Context<Action>) {
        let Some(chat) = &mut self.conversations.open else {
            return;
        };
        match change {
            Change::Back if !chat.sending => {
                self.leave_conversation(cx);
                cx.focus("automation-open-thread");
            }
            Change::Check(id) if id == chat.id && !chat.reading && !chat.sending && chat.ready => {
                let Some(host) = self.host.clone() else {
                    return;
                };
                let link = chat.link.clone();
                let data = self.data.clone();
                cx.latest(UPDATE, move || {
                    action_for(Change::Updated(
                        id,
                        link.page(host.as_ref(), &data, None).map(Arc::new),
                    ))
                });
            }
            Change::Updated(id, result) if id == chat.id => match result {
                Ok(page) => {
                    chat.apply_update(Arc::unwrap_or_clone(page));
                    chat.watch(cx);
                }
                Err(error) => {
                    cx.announce(&error);
                    chat.error = Some(error);
                    chat.ready = false;
                }
            },
            Change::Refresh | Change::Earlier => {
                self.read_messages(matches!(change, Change::Earlier), cx)
            }
            Change::Loaded(id, before, result) if chat.id == id && chat.reading => {
                chat.reading = false;
                match result {
                    Ok(page) => {
                        let rows = Arc::unwrap_or_clone(page);
                        chat.cursor = may_have_more(rows.len())
                            .then(|| rows.last().expect("full page").id.clone());
                        if before.is_none() {
                            chat.runs.clear();
                        }
                        let mut seen: HashSet<_> = chat.runs.iter().map(|r| r.id.clone()).collect();
                        let count = chat.runs.len();
                        chat.runs
                            .extend(rows.into_iter().filter(|r| seen.insert(r.id.clone())));
                        if before.is_some() && chat.runs.len() == count {
                            chat.cursor = None;
                        }
                        chat.ready = true;
                        chat.render();
                        chat.watch(cx);
                        if before.is_none() && chat.writable {
                            cx.focus(MESSAGE);
                        }
                    }
                    Err(error) => {
                        chat.ready = false;
                        chat.fail(error, cx);
                    }
                }
            }
            Change::Draft(text) if writable && chat.writable => {
                chat.draft = text;
            }
            Change::Send(id) if chat.id == id && writable && chat.can_send() => {
                let Some(host) = self.host.clone() else {
                    return;
                };
                let link = chat.link.clone();
                let draft = chat.draft.clone();
                let data = self.data.clone();
                chat.error = None;
                chat.stop_updates(cx);
                chat.sending = cx.submit(SEND, move || {
                    let result = link.reply(host.as_ref(), &data, draft).map(Arc::new);
                    action_for(Change::Sent(id, result))
                });
            }
            Change::Sent(id, result) if chat.id == id && chat.sending => {
                chat.sending = false;
                match result {
                    Ok(run) => {
                        if run.owner_message.as_ref() == Some(&chat.draft) {
                            chat.draft.clear();
                        }
                        chat.runs.insert(0, Arc::unwrap_or_clone(run));
                        chat.render();
                        chat.watch(cx);
                        cx.announce("Message sent.");
                        cx.focus(MESSAGE);
                    }
                    Err(error) => {
                        chat.ready = false;
                        chat.fail(error, cx);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Automations {
    pub(in crate::dock) fn leave_conversation(&mut self, cx: &mut Context<Action>) {
        if let Some(chat) = self.conversations.open.take() {
            chat.stop_updates(cx);
            cx.cancel(READ_PAGE);
            if chat.sending {
                self.conversations.detached = Some((chat.id, chat.link.clone()));
            }
            if !chat.draft.is_empty() {
                self.conversations.drafts.push((chat.link, chat.draft));
            }
        }
    }
    pub(super) fn returned(&mut self, change: &Change, cx: &mut Context<Action>) -> bool {
        let Change::Sent(id, receipt) = change else {
            return false;
        };
        let state = &mut self.conversations;
        let Some((pending, link)) = state.detached.as_ref() else {
            return false;
        };
        if id != pending {
            return false;
        }
        match receipt {
            Ok(run) => {
                state.drafts.retain(|(saved, text)| {
                    saved != link || run.owner_message.as_ref() != Some(text)
                });
                cx.announce("Message sent.");
            }
            Err(error) => cx.announce(error),
        }
        state.detached = None;
        true
    }
}

impl Sidebar {
    pub(super) fn scheduled_chat(&mut self, change: Change, cx: &mut Context<Action>) {
        let writable = self.can_change_automations();
        let page = &mut self.dock.automations;
        if let Change::Open(link) = change {
            if page.loading
                || page.editing()
                || page.conversations.visible()
                || page.conversations.detached.is_some()
                || page.link().as_ref() != Some(&link)
            {
                return;
            }
            let thread = link.thread.as_str();
            if self
                .task_threads
                .names
                .get(thread)
                .is_some_and(|tasks| tasks.contains_key(&link.task))
            {
                let key = self
                    .active_ids()
                    .find(|id| *id == thread)
                    .map(|id| self.threads[id].key);
                if let Some(key) = key {
                    self.activate_thread(key, cx);
                    return;
                }
            }
            let page = &mut self.dock.automations;
            let Some(snapshot) = page.data.remote.as_ref() else {
                return;
            };
            let Some(task) = page.task() else { return };
            let title =
                service::destination(snapshot, &task).map_or_else(|| task.title(), threads::title);
            let drafts = &mut page.conversations.drafts;
            let draft = drafts
                .iter()
                .position(|(target, _)| target == &link)
                .map(|i| drafts.swap_remove(i).1)
                .unwrap_or_default();
            page.sequence += 1;
            page.conversations.open = Some(Chat {
                id: page.sequence,
                title: title.to_owned(),
                author: task.agent.name.clone(),
                writable: writable && link.allowed(snapshot, &task),
                link,
                draft,
                ready: false,
                reading: false,
                sending: false,
                error: None,
                cursor: None,
                runs: Vec::new(),
                text: TextBuffer::default().snapshot(),
            });
            page.read_messages(false, cx);
            cx.focus("automation-thread-back");
        } else {
            page.conversation_event(change, writable, cx);
        }
    }
}

impl Link {
    fn allowed(&self, snapshot: &ReactiveSnapshot, task: &AutomationSetup) -> bool {
        task.agent.enabled
            && composer_block(
                snapshot
                    .bruhs
                    .iter()
                    .find(|b| b.agent_id == self.agent)
                    .map(|b| b.status),
            )
            .is_none()
    }

    fn checked(
        &self,
        host: &dyn AutomationHost,
        data: &Data,
    ) -> Result<(ReactiveSnapshot, AutomationSetup), String> {
        let changed = "The scheduled thread changed. Go back and refresh the task.";
        let before = data.remote.as_ref().ok_or(changed)?;
        let current = service::validate(host.snapshot()?)?;
        let task = service::setup(&current, &self.task).ok_or(changed)?;
        if current.task_threads.get(&self.task) != Some(&self.thread)
            || task.agent.id != self.agent
            || task.agent.project_path != self.project
            || service::setup(before, &self.task).as_ref() != Some(&task)
            || service::destination(before, &task) != service::destination(&current, &task)
            || !service::same_owner(before, &current, &task.agent)
        {
            return Err(changed.into());
        }
        Ok((current, task))
    }

    fn page(
        &self,
        host: &dyn AutomationHost,
        data: &Data,
        before: Option<&str>,
    ) -> Result<Vec<ReactiveRun>, String> {
        self.checked(host, data)?;
        let page = host.scheduled_thread_runs(&self.agent, self.thread.as_str(), before)?;
        let mut ids = HashSet::new();
        if page.iter().any(|r| {
            r.agent_id != self.agent
                || r.thread_id != self.thread
                || r.id.trim().is_empty()
                || !ids.insert(&r.id)
                || Some(r.id.as_str()) == before
        }) {
            return Err("The history doesn’t belong to this thread. Refresh to try again.".into());
        }
        Ok(page)
    }

    fn reply(
        &self,
        host: &dyn AutomationHost,
        data: &Data,
        message: String,
    ) -> Result<ReactiveRun, String> {
        let (current, task) = self.checked(host, data)?;
        if !self.allowed(&current, &task) {
            return Err("This task’s agent cannot receive messages right now.".into());
        }
        service::check_execution(host, &current, &task)?;
        let unknown =
            "Couldn’t confirm the message. Refresh and check this thread before sending again.";
        let after = host
            .change(ReactiveCommand::ChatInTaskThread {
                task_id: self.task.clone(),
                thread_id: self.thread.clone(),
                message: message.clone(),
            })
            .and_then(service::validate)
            .map_err(|_| unknown)?;
        after
            .runs
            .into_iter()
            .find(|run| {
                run.thread_id == self.thread
                    && run.agent_id == self.agent
                    && run.trigger == Some(RunTrigger::Chat)
                    && run.subscription_id.as_ref() == Some(&self.task)
                    && run.owner_message.as_ref() == Some(&message)
                    && !current.runs.iter().any(|old| old.id == run.id)
            })
            .ok_or_else(|| unknown.into())
    }
}

impl Chat {
    fn stop_updates(&self, cx: &mut Context<Action>) {
        cx.cancel(TICK);
        cx.cancel(UPDATE);
    }
    fn watch(&self, cx: &mut Context<Action>) {
        if self
            .runs
            .iter()
            .take(HISTORY_LIMIT)
            .any(|run| matches!(run.status, RunStatus::Queued | RunStatus::Running))
        {
            cx.after(
                TICK,
                std::time::Duration::from_secs(3),
                action_for(Change::Check(self.id)),
            );
        }
    }
    fn apply_update(&mut self, mut newest: Vec<ReactiveRun>) {
        if newest.len() < HISTORY_LIMIT {
            self.cursor = None;
        } else if let Some(end) = newest.last() {
            if let Some(i) = self.runs.iter().position(|old| old.id == end.id) {
                let seen: HashSet<_> = newest.iter().map(|run| run.id.as_str()).collect();
                let extra: Vec<_> = self.runs[i + 1..]
                    .iter()
                    .filter(|old| !seen.contains(old.id.as_str()))
                    .cloned()
                    .collect();
                newest.extend(extra);
            } else {
                self.cursor = Some(end.id.clone());
            }
        }
        if self.runs != newest {
            self.runs = newest;
            self.render();
        }
    }

    fn can_send(&self) -> bool {
        self.ready
            && self.writable
            && !self.sending
            && !self.reading
            && !self.draft.trim().is_empty()
    }
    fn fail(&mut self, error: String, cx: &mut Context<Action>) {
        cx.announce(&error);
        self.error = Some(error);
        cx.focus("automation-thread-refresh");
    }
    fn render(&mut self) {
        use crate::dock::crew::prose;
        let mut text = TextBuffer::default();
        let messages = task_transcript(&self.link.agent, &self.runs, &[]);
        if messages.is_empty() {
            text.push_styled("Nothing here yet. Say hi.", appearance::theme().secondary);
        }
        for message in messages {
            match message {
                TranscriptItem::Owner {
                    text: body,
                    caption,
                    pending,
                    ..
                } => {
                    prose::owner(&mut text, caption.as_deref().unwrap_or("You"), &body);
                    if pending {
                        text.set_paragraph(Some(peel::Paragraph {
                            right_aligned: true,
                            line_height: 18,
                            ..Default::default()
                        }));
                        text.push_styled("Waiting for a reply\n", appearance::theme().secondary);
                        text.set_paragraph(None);
                    }
                }
                TranscriptItem::Bruh {
                    text: body,
                    trigger,
                    failed,
                    ..
                } => {
                    let name = if failed {
                        format!("{} · Failed", self.author)
                    } else if let Some(label) = trigger {
                        format!("{} · {label}", self.author)
                    } else {
                        self.author.clone()
                    };
                    prose::answer(&mut text, &name, &body, failed);
                }
                TranscriptItem::Review { prompt, .. } => {
                    prose::owner(&mut text, "Waiting for review", &prompt)
                }
                TranscriptItem::Card { .. } => {}
            }
        }
        self.text = text.snapshot();
    }
}

impl Conversations {
    pub(super) fn visible(&self) -> bool {
        self.open.is_some()
    }
    pub(super) fn back(&self) -> Option<Action> {
        self.open.as_ref().map(|_| action_for(Change::Back))
    }
    pub(super) fn view(&self) -> Option<View<Action>> {
        let chat = self.open.as_ref()?;
        let theme = appearance::theme();
        let controls = row([
            button(
                "automation-thread-back",
                "Back to task",
                action_for(Change::Back),
            )
            .enabled(!chat.sending)
            .height(32)
            .width(96)
            .icon(appearance::icon(icons::ARROW_LEFT, "").bytes),
            spacer(),
            button(
                "automation-thread-refresh",
                "Refresh",
                action_for(Change::Refresh),
            )
            .enabled(!chat.sending && !chat.reading)
            .height(32)
            .width(84)
            .icon(appearance::icon(icons::REFRESH, "").bytes),
        ])
        .center_items()
        .height(44)
        .padding_xy(12, 0);
        let rule = || {
            spacer()
                .height(1)
                .background(appearance::pane_border(theme.window))
        };
        let title =
            label("automation-thread-title", chat.title.clone()).control_style(ControlStyle {
                text: peel::TextStyle {
                    font: theme.heading.font,
                    ..theme.body
                },
                ..Default::default()
            });
        let mut children = vec![
            controls,
            rule(),
            row([title]).height(36).padding_xy(24, 0).center_items(),
            rule(),
        ];
        if let Some(error) = &chat.error {
            children.push(view::note("automation-thread-error", error).height(48));
        }
        if chat.reading {
            children.push(view::note("automation-thread-loading", "Loading messages…").height(24));
        } else if chat.cursor.is_some() {
            children.push(
                button(
                    "automation-thread-earlier",
                    "Load earlier",
                    action_for(Change::Earlier),
                )
                .height(32)
                .enabled(!chat.sending),
            );
        }
        children.push(
            row([
                spacer(),
                document(
                    "automation-messages",
                    "Scheduled conversation",
                    chat.text.clone(),
                )
                .control_style(ControlStyle {
                    fill: Some(theme.window),
                    text_padding: Some((0, 10)),
                    ..Default::default()
                })
                .width(720),
                spacer(),
            ])
            .gap(0)
            .padding_xy(24, 8),
        );
        children.push(rule());
        if chat.writable {
            let send = action_for(Change::Send(chat.id));
            let field = editor(MESSAGE, "Message", chat.id, &chat.draft, |s| {
                action_for(Change::Draft(s))
            })
            .on_submit(send.clone())
            .control_style(ControlStyle {
                text_padding: Some((10, 8)),
                fill: Some(theme.surface),
                ..appearance::outline(&theme, theme.surface)
            });
            children.push(
                row([
                    spacer(),
                    row([
                        field,
                        column([
                            spacer(),
                            button(
                                "automation-thread-send",
                                if chat.sending { "Sending…" } else { "Send" },
                                send,
                            )
                            .height(30)
                            .enabled(chat.can_send())
                            .background(theme.selection)
                            .corner_radius(8),
                        ])
                        .gap(0)
                        .width(if chat.sending { 84 } else { 50 }),
                    ])
                    .gap(8)
                    .width(720),
                    spacer(),
                ])
                .height(86)
                .padding_xy(24, 15)
                .gap(0),
            );
        } else {
            children.push(
                view::note(
                    "automation-thread-locked",
                    "This conversation is read only.",
                )
                .height(34),
            );
        }
        Some(column(children).gap(0))
    }
}
