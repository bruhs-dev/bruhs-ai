//! Answers an agent's requests about other threads: list them, read one,
//! send one a message. The rules and reply text are shared with the web in
//! `bruhs_models::thread_link`.
//!
//! A message goes through the recipient's own chat: it starts a turn there
//! at once when that thread is free, and otherwise waits in its prompt
//! queue. Threads run side by side here, so the view never moves, and a
//! sender may wait: its tool call is held ([`ThreadWait`]) until the
//! recipient's turn for that message ends, and gets that turn's reply.
//!
//! `message_bruh` hands work to a bruh instead. A bruh's chat lives in the
//! background service, so the message goes there as a `Chat` with a run id
//! picked here, and a sender that waits is held ([`BruhWait`]) while that
//! run is read on every crew change and every [`BRUH_WAIT_POLL_MS`].

use super::Workspace;
use crate::app_state::DesktopState;
use crate::views::chat::{ChatView, MessageRole, ThreadMessageAnswer};
use bruhs_models::ids::ThreadId;
use bruhs_models::reactive::{ReactiveCommand, ReactiveRun};
use bruhs_models::thread_link::{
    answer_reply, bruh_sent_reply, bruh_service_refusal, delivered_reply, due_bruh_answers,
    forget_bruh_waits_of, list_reply, pick_role, plan_bruh_message, plan_message, read_reply,
    recipient_waiting_reply, resolve_thread, same_turn, Answer, BruhOutgoing, BruhWait, Created,
    Delivery, DeliveryState, Outgoing, Recipient, ThreadAccess, ThreadCard, ThreadLine,
    ThreadOperation, ThreadReply, ThreadRequest, BRUH_WAIT_POLL_MS,
};
use gpui::{Context, Entity, Task, Window};

/// A tool call held until `recipient` has answered `prompt`.
pub(super) struct ThreadWait {
    request_id: String,
    /// The thread whose turn waits.
    caller: ThreadId,
    recipient: String,
    /// The delivered prompt, header included: what names the turn to wait
    /// for among the recipient's other turns.
    prompt: String,
}

/// The held `message_bruh` calls, and whether a loop reads them.
#[derive(Default)]
pub(super) struct BruhWaits {
    pub(super) waits: Vec<BruhWait>,
    polling: bool,
    /// A check is in flight; one at a time, so a page read earlier never
    /// lands after a newer one.
    checking: bool,
    /// A check was asked for during the one in flight: run once more.
    recheck: bool,
}

#[cfg(test)]
thread_local! {
    /// Every answer handed to the broker, for tests: no turn waits there.
    static RESOLVED: std::cell::RefCell<Vec<(String, ThreadReply)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The answers handed to the broker since the last call.
#[cfg(test)]
pub(super) fn take_resolved_for_test() -> Vec<(String, ThreadReply)> {
    RESOLVED.with(|resolved| std::mem::take(&mut *resolved.borrow_mut()))
}

/// One `message_thread` call's arguments.
#[derive(Clone, Copy)]
struct Outbound<'a> {
    thread_id: Option<&'a str>,
    title: Option<&'a str>,
    message: &'a str,
    /// Name of the role a new thread should start with.
    role: Option<&'a str>,
    wait: bool,
}

/// One `message_bruh` call's arguments.
#[derive(Clone, Copy)]
struct BruhCall<'a> {
    name_or_id: &'a str,
    message: &'a str,
    wait: bool,
    /// Set by the broker: the calling turn runs with Full access.
    caller_full_access: bool,
}

/// What the app does with one request.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ThreadAnswer {
    /// Answer the tool call now.
    Now(ThreadReply),
    /// Hold the tool call until `recipient` has answered `prompt`.
    Later { recipient: String, prompt: String },
    /// A task answers the tool call through `resolve_thread_request`.
    Pending,
}

impl Workspace {
    /// Answer `request`, raised by a turn of `chat`, and hand the answer
    /// back to its waiting tool call, now or once the recipient has replied.
    pub(super) fn answer_thread_request(
        &mut self,
        chat: &Entity<ChatView>,
        request: &ThreadRequest,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let ThreadOperation::Whiteboard {
            turn_id,
            request: operation,
        } = &request.operation
        {
            let Some(project) = self.whiteboard_request_project(chat, cx) else {
                Self::resolve_thread_request(
                    &request.thread_id,
                    &request.id,
                    ThreadReply::refused(
                        "Attach a project folder before using whiteboard agent tools.",
                    ),
                    cx,
                );
                return;
            };
            let library = self.whiteboard_library(project, window, cx);
            let reply = library.update(cx, |library, cx| {
                library.answer(
                    operation.clone(),
                    bruhs_models::whiteboard::BoardRequester {
                        thread_id: request.thread_id.to_string(),
                        turn_id: turn_id.clone(),
                    },
                    cx,
                )
            });
            let thread_id = request.thread_id.clone();
            let id = request.id.clone();
            cx.spawn(async move |this, cx| {
                let reply = reply.await;
                let _ = this.update(cx, |_, cx| {
                    Self::resolve_thread_request(&thread_id, &id, reply, cx)
                });
            })
            .detach();
            return;
        }
        match self.thread_reply(chat, &request.operation, &request.id, window, cx) {
            ThreadAnswer::Pending => {}
            ThreadAnswer::Now(reply) => {
                Self::resolve_thread_request(&request.thread_id, &request.id, reply, cx)
            }
            ThreadAnswer::Later { recipient, prompt } => {
                self.thread_waits.push(ThreadWait {
                    request_id: request.id.clone(),
                    caller: request.thread_id.clone(),
                    recipient: recipient.clone(),
                    prompt,
                });
                // A message that could not start a turn has already ended.
                let recipient = self
                    .threads
                    .iter()
                    .find(|thread| thread.id == recipient)
                    .map(|thread| thread.chat.clone());
                if let Some(recipient) = recipient {
                    self.settle_thread_waits(&recipient, cx);
                }
            }
        }
    }

    fn resolve_thread_request(
        thread_id: &ThreadId,
        request_id: &str,
        reply: ThreadReply,
        cx: &Context<'_, Self>,
    ) {
        #[cfg(test)]
        RESOLVED.with(|resolved| {
            resolved
                .borrow_mut()
                .push((request_id.to_string(), reply.clone()));
        });
        let links = cx.global::<DesktopState>().app.thread_links().clone();
        if let Err(error) = links.resolve(thread_id, request_id, reply) {
            // The turn ended while this was answered; nobody is waiting.
            tracing::debug!("thread request answer was not delivered: {error}");
        }
    }

    /// `chat` changed: answer the calls waiting on a message it has now
    /// finished, and forget the calls its own ended turn was holding.
    pub(super) fn settle_thread_waits(
        &mut self,
        chat: &Entity<ChatView>,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.bruh_waits.waits.is_empty() && !chat.read(cx).is_streaming {
            // Its turn is over, so the broker already ended its calls.
            if let Some(thread) = self
                .threads
                .iter()
                .find(|thread| thread.chat.entity_id() == chat.entity_id())
            {
                forget_bruh_waits_of(&mut self.bruh_waits.waits, &thread.id);
            }
        }
        if self.thread_waits.is_empty() {
            return;
        }
        for (wait, reply) in self.due_thread_answers(chat, cx) {
            Self::resolve_thread_request(&wait.caller, &wait.request_id, reply, cx);
        }
    }

    /// Take the waits `chat` settles, each with its answer.
    fn due_thread_answers(
        &mut self,
        chat: &Entity<ChatView>,
        cx: &Context<'_, Self>,
    ) -> Vec<(ThreadWait, ThreadReply)> {
        let Some(id) = self
            .threads
            .iter()
            .find(|thread| thread.chat.entity_id() == chat.entity_id())
            .map(|thread| thread.id.clone())
        else {
            return Vec::new();
        };
        let view = chat.read(cx);
        if !view.is_streaming {
            // Its turn is over, so the broker already ended its calls.
            self.thread_waits.retain(|wait| wait.caller.as_str() != id);
        }
        let ids: Vec<&str> = self
            .threads
            .iter()
            .map(|thread| thread.id.as_str())
            .collect();
        let mut due = Vec::new();
        let mut waiting = Vec::new();
        for wait in std::mem::take(&mut self.thread_waits) {
            let answer = (wait.recipient == id)
                .then(|| view.thread_message_answer(&wait.prompt))
                .flatten();
            match answer {
                Some(answer) => {
                    let answer = match &answer {
                        ThreadMessageAnswer::Replied(text) => Answer::Replied(text),
                        ThreadMessageAnswer::Stopped => Answer::Stopped,
                        ThreadMessageAnswer::Failed(error) => Answer::Failed(error),
                        ThreadMessageAnswer::Removed => Answer::Removed,
                    };
                    let reply = answer_reply(&id, &view.thread_title, &ids, answer);
                    due.push((wait, reply));
                }
                None => waiting.push(wait),
            }
        }
        self.thread_waits = waiting;
        due
    }

    /// Thread `id` is being deleted: end the calls waiting on it, and forget
    /// the ones it was holding.
    pub(super) fn end_thread_waits_on(&mut self, id: &str, cx: &Context<'_, Self>) {
        forget_bruh_waits_of(&mut self.bruh_waits.waits, id);
        if self.thread_waits.is_empty() {
            return;
        }
        let ids: Vec<&str> = self
            .threads
            .iter()
            .map(|thread| thread.id.as_str())
            .collect();
        let title = self
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .map(|thread| thread.chat.read(cx).thread_title.clone())
            .unwrap_or_default();
        let reply = answer_reply(id, &title, &ids, Answer::Removed);
        let (ended, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.thread_waits)
            .into_iter()
            .filter(|wait| wait.caller.as_str() != id)
            .partition(|wait| wait.recipient == id);
        self.thread_waits = kept;
        for wait in ended {
            Self::resolve_thread_request(&wait.caller, &wait.request_id, reply.clone(), cx);
        }
    }

    /// What the app does with `operation`, asked by the agent of `chat`.
    pub(super) fn thread_reply(
        &mut self,
        chat: &Entity<ChatView>,
        operation: &ThreadOperation,
        request_id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> ThreadAnswer {
        if chat.read(cx).thread_access == ThreadAccess::Off {
            return ThreadAnswer::Now(ThreadReply::refused(
                "Thread messaging is off. Enable it in the thread menu before sending a turn.",
            ));
        }
        let Some(caller) = self
            .threads
            .iter()
            .find(|thread| thread.chat.entity_id() == chat.entity_id())
            .map(|thread| thread.id.clone())
        else {
            return ThreadAnswer::Now(ThreadReply::refused(
                "This thread no longer exists in the app.",
            ));
        };
        match operation {
            ThreadOperation::Whiteboard { .. } => ThreadAnswer::Now(ThreadReply::refused(
                "Whiteboard requests require their turn-scoped UI route.",
            )),
            ThreadOperation::List => ThreadAnswer::Now(self.thread_list_reply(&caller, cx)),
            ThreadOperation::Read { thread_id, limit } => {
                ThreadAnswer::Now(self.thread_read_reply(thread_id, *limit, cx))
            }
            ThreadOperation::Message {
                thread_id,
                title,
                message,
                wait,
                role,
            } => self.thread_message_reply(
                &caller,
                &Outbound {
                    thread_id: thread_id.as_deref(),
                    title: title.as_deref(),
                    message,
                    role: role.as_deref(),
                    wait: *wait,
                },
                window,
                cx,
            ),
            ThreadOperation::MessageBruh {
                name_or_id,
                message,
                wait,
                caller_full_access,
            } => self.bruh_message_reply(
                &caller,
                &BruhCall {
                    name_or_id,
                    message,
                    wait: *wait,
                    caller_full_access: *caller_full_access,
                },
                request_id,
                cx,
            ),
        }
    }

    fn thread_list_reply(&self, caller: &str, cx: &Context<'_, Self>) -> ThreadReply {
        let mut recent: Vec<_> = self.threads.iter().collect();
        recent.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at_ms));
        let cards: Vec<ThreadCard<'_>> = recent
            .into_iter()
            .map(|thread| {
                let chat = thread.chat.read(cx);
                ThreadCard {
                    id: &thread.id,
                    title: &chat.thread_title,
                    project: Some(thread.project_name.as_str())
                        .filter(|name| !name.trim().is_empty()),
                    running: chat.is_streaming,
                    queued: chat.prompt_queue.for_thread(&thread.id).len(),
                    model: Some(chat.model_id.as_str()),
                    // A thread whose role was deleted reads as having none.
                    role: chat
                        .role
                        .as_deref()
                        .and_then(|id| self.roles.find(id))
                        .map(|role| role.name.as_str()),
                }
            })
            .collect();
        // Roles as they run in the caller's project.
        let project = self
            .threads
            .iter()
            .find(|thread| thread.id == caller)
            .map(|thread| thread.project_name.as_str())
            .unwrap_or_default();
        list_reply(
            &cards,
            caller,
            &self.roles.resolved(project),
            self.reactive_automations.read(cx).crew(),
        )
    }

    fn thread_read_reply(
        &self,
        reference: &str,
        limit: Option<u32>,
        cx: &Context<'_, Self>,
    ) -> ThreadReply {
        let ids: Vec<&str> = self
            .threads
            .iter()
            .map(|thread| thread.id.as_str())
            .collect();
        let id = match resolve_thread(reference, &ids) {
            Ok(id) => id,
            Err(refusal) => return refusal,
        };
        let Some(thread) = self.threads.iter().find(|thread| thread.id == id) else {
            return ThreadReply::refused("No thread has that id.");
        };
        let chat = thread.chat.read(cx);
        // The reply still being written is not a settled message.
        let settled = if chat.is_streaming
            && chat
                .messages
                .last()
                .is_some_and(|message| message.role == MessageRole::Assistant)
        {
            &chat.messages[..chat.messages.len() - 1]
        } else {
            &chat.messages[..]
        };
        let lines: Vec<ThreadLine<'_>> = settled
            .iter()
            .map(|message| ThreadLine {
                from_user: message.role == MessageRole::User,
                text: &message.content,
            })
            .collect();
        read_reply(&chat.thread_title, chat.is_streaming, &lines, limit)
    }

    fn thread_message_reply(
        &mut self,
        caller: &str,
        outbound: &Outbound<'_>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> ThreadAnswer {
        let Outbound {
            thread_id,
            title,
            message,
            role: wanted_role,
            wait: wants_wait,
        } = *outbound;
        let Some(sender) = self.threads.iter().find(|thread| thread.id == caller) else {
            return ThreadAnswer::Now(ThreadReply::refused(
                "Not sent: this thread no longer exists in the app.",
            ));
        };
        let sender_chat = sender.chat.read(cx);
        // The prompt of the turn that is sending.
        let prompt = sender_chat
            .messages
            .iter()
            .rev()
            .find(|message| message.role == MessageRole::User)
            .map(|message| message.content.to_string())
            .unwrap_or_default();
        let sender_title = sender_chat.thread_title.clone();
        let place = (
            sender.project_name.clone(),
            sender.project_path.clone(),
            sender_chat.model_id.clone(),
            sender_chat.worktree_path.clone(),
            sender_chat.run_locked,
            sender.branch.clone(),
        );
        // The role a new thread starts with, as it runs in this project.
        let role = match pick_role(&self.roles, &sender.project_name, wanted_role) {
            Ok(role) => role,
            Err(refusal) => return ThreadAnswer::Now(refusal),
        };
        let ids: Vec<String> = self
            .threads
            .iter()
            .map(|thread| thread.id.clone())
            .collect();
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();

        // A wait needs a recipient that can answer inside this call: one
        // that is not itself waiting (that could never finish), and whose
        // queue is not paused (that would hold the call until the user
        // resumes it).
        let mut wait = wants_wait;
        if let Some(known) = thread_id
            .filter(|_| wants_wait)
            .and_then(|reference| resolve_thread(reference, &id_refs).ok())
            .and_then(|id| self.threads.iter().find(|thread| thread.id == id))
        {
            let chat = known.chat.read(cx);
            if self
                .thread_waits
                .iter()
                .any(|held| held.caller.as_str() == known.id)
            {
                return ThreadAnswer::Now(recipient_waiting_reply(
                    &known.id,
                    &chat.thread_title,
                    &id_refs,
                ));
            }
            wait = !chat.queue_held;
        }

        let Delivery { recipient, prompt } = match plan_message(&Outgoing {
            caller_id: caller,
            caller_title: &sender_title,
            caller_prompt: &prompt,
            ids: &id_refs,
            thread_id,
            title,
            message,
            wait,
            max_hops: self.thread_hops,
        }) {
            Ok(delivery) => delivery,
            Err(refusal) => return ThreadAnswer::Now(refusal),
        };
        let (id, created) = match recipient {
            Recipient::Existing(id) => (id, false),
            Recipient::New { title } => {
                // Runs where the sender runs: same project and worktree, and
                // the role's model or else the sender's. It joins the
                // sidebar without taking the view.
                let (project_name, project_path, model_id, worktree_path, run_locked, branch) =
                    place;
                let model_id = role
                    .as_ref()
                    .and_then(|role| role.model.clone())
                    .unwrap_or(model_id);
                let role_id = role.as_ref().map(|role| role.id.clone());
                let mut thread = Self::create_thread_with_title(
                    project_name,
                    project_path,
                    model_id,
                    self.permission_mode,
                    &title,
                    window,
                    cx,
                );
                thread.branch = branch;
                // Before the prefs are stamped: they resolve the role.
                thread.chat.update(cx, |chat, _| {
                    chat.role = role_id;
                    chat.thread_access = ThreadAccess::Message;
                    chat.worktree_path = worktree_path;
                    chat.run_locked = run_locked;
                });
                self.stamp_chat_run_prefs(&thread.chat, cx);
                let id = thread.id.clone();
                self.threads.push(thread);
                (id, true)
            }
        };
        let Some(recipient) = self.threads.iter().find(|thread| thread.id == id) else {
            return ThreadAnswer::Now(ThreadReply::refused(
                "Not sent: that thread no longer exists.",
            ));
        };
        let chat = recipient.chat.clone();
        let started = chat.update(cx, |chat, cx| chat.accept_thread_message(&prompt, cx));
        self.persist_and_notify(cx);
        if wait {
            return ThreadAnswer::Later {
                recipient: id,
                prompt,
            };
        }
        let title = chat.read(cx).thread_title.clone();
        let mut all: Vec<&str> = id_refs;
        if created {
            all.push(&id);
        }
        let state = match (started, wants_wait) {
            (true, _) => DeliveryState::Started,
            (false, true) => DeliveryState::QueuedNotAwaited,
            (false, false) => DeliveryState::Queued,
        };
        let started_thread = created.then(|| Created {
            role: role.as_ref().map(|role| role.name.as_str()),
        });
        ThreadAnswer::Now(delivered_reply(&id, &title, &all, started_thread, state))
    }

    /// Send a `message_bruh` to the bruh's chat. A task answers the call
    /// once the service took it, or holds it for the bruh's reply.
    fn bruh_message_reply(
        &mut self,
        caller: &str,
        call: &BruhCall<'_>,
        request_id: &str,
        cx: &mut Context<'_, Self>,
    ) -> ThreadAnswer {
        let BruhCall {
            name_or_id,
            message,
            wait,
            caller_full_access,
        } = *call;
        let panel = self.reactive_automations.clone();
        if let Some(reason) = bruh_service_refusal(panel.read(cx).crew_protocol()) {
            return ThreadAnswer::Now(ThreadReply::refused(reason));
        }
        let (Ok(caller_id), Some(sender)) = (
            ThreadId::try_from(caller),
            self.threads.iter().find(|thread| thread.id == caller),
        ) else {
            return ThreadAnswer::Now(ThreadReply::refused(
                "Not sent: this thread no longer exists in the app.",
            ));
        };
        let sender_chat = sender.chat.read(cx);
        let turn = sender_chat.streaming_turn();
        // The prompt of the turn that is sending.
        let prompt = sender_chat
            .messages
            .iter()
            .rev()
            .find(|message| message.role == MessageRole::User)
            .map(|message| message.content.as_str())
            .unwrap_or_default();
        let ids: Vec<&str> = self
            .threads
            .iter()
            .map(|thread| thread.id.as_str())
            .collect();
        let plan = match plan_bruh_message(
            &BruhOutgoing {
                caller_id: caller,
                caller_title: &sender_chat.thread_title,
                caller_prompt: prompt,
                ids: &ids,
                name_or_id,
                message,
                wait,
                max_hops: self.thread_hops,
                caller_full_access,
            },
            panel.read(cx).crew(),
        ) {
            Ok(plan) => plan,
            Err(refusal) => return ThreadAnswer::Now(refusal),
        };
        let run_id = bruhs_models::Uuid::new_v4().to_string();
        let sending = panel.update(cx, |panel, cx| {
            panel.send_now(
                ReactiveCommand::Chat {
                    agent_id: plan.agent_id.clone(),
                    message: plan.prompt,
                    run_id: Some(run_id.clone()),
                },
                cx,
            )
        });
        let request_id = request_id.to_string();
        cx.spawn(async move |this, cx| {
            let sent = sending.await;
            let _ = this.update(cx, |this, cx| match sent {
                Err(error) => Self::resolve_thread_request(
                    &caller_id,
                    &request_id,
                    ThreadReply::refused(format!("Not sent: {error}")),
                    cx,
                ),
                Ok(()) if !wait => Self::resolve_thread_request(
                    &caller_id,
                    &request_id,
                    bruh_sent_reply(&plan.name),
                    cx,
                ),
                // The turn ended during the send, or another began, so the
                // broker has ended the call already, as it does for thread
                // waits.
                Ok(()) if !same_turn(turn, this.caller_turn(&caller_id, cx)) => {}
                Ok(()) => {
                    this.bruh_waits.waits.push(BruhWait {
                        request_id,
                        caller: caller_id,
                        agent_id: plan.agent_id,
                        name: plan.name,
                        run_id,
                        seen: false,
                    });
                    this.poll_bruh_waits(cx);
                }
            });
        })
        .detach();
        ThreadAnswer::Pending
    }

    /// The turn `caller` is streaming, if any.
    fn caller_turn(&self, caller: &ThreadId, cx: &Context<'_, Self>) -> Option<u64> {
        self.threads
            .iter()
            .find(|thread| thread.id == caller.as_str())
            .and_then(|thread| thread.chat.read(cx).streaming_turn())
    }

    /// Read the held bruh runs every [`BRUH_WAIT_POLL_MS`] while any wait.
    fn poll_bruh_waits(&mut self, cx: &mut Context<'_, Self>) {
        if self.bruh_waits.polling {
            return;
        }
        self.bruh_waits.polling = true;
        let every = std::time::Duration::from_millis(u64::from(BRUH_WAIT_POLL_MS));
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(every).await;
            let waiting = this
                .update(cx, |this, cx| {
                    if this.bruh_waits.waits.is_empty() {
                        this.bruh_waits.polling = false;
                        return false;
                    }
                    this.check_bruh_waits(cx);
                    true
                })
                .unwrap_or(false);
            if !waiting {
                break;
            }
        })
        .detach();
    }

    /// Read the newest runs of each bruh a call waits on, and answer the
    /// calls whose wait is over. One check runs at a time; one asked for
    /// meanwhile runs once more after it.
    pub(super) fn check_bruh_waits(&mut self, cx: &mut Context<'_, Self>) {
        if self.bruh_waits.waits.is_empty() {
            return;
        }
        if self.bruh_waits.checking {
            self.bruh_waits.recheck = true;
            return;
        }
        self.bruh_waits.checking = true;
        self.bruh_waits.recheck = false;
        let mut agents: Vec<String> = self
            .bruh_waits
            .waits
            .iter()
            .map(|wait| wait.agent_id.clone())
            .collect();
        agents.sort();
        agents.dedup();
        // Tests never reach a server: they settle waits with their own pages.
        let reading: Task<Vec<(String, Vec<ReactiveRun>)>> = if cfg!(test) {
            Task::ready(Vec::new())
        } else {
            let client = self.reactive_automations.read(cx).client();
            crate::app_state::spawn_tokio(cx, async move {
                let mut pages = Vec::new();
                for agent_id in agents {
                    match client.agent_runs(&agent_id, None).await {
                        Ok(runs) => pages.push((agent_id, runs)),
                        // Read again on the next tick.
                        Err(error) => tracing::debug!("bruh runs could not be read: {error}"),
                    }
                }
                pages
            })
        };
        cx.spawn(async move |this, cx| {
            let pages = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.settle_bruh_waits(&pages, cx);
                this.bruh_waits.checking = false;
                if std::mem::take(&mut this.bruh_waits.recheck) {
                    this.check_bruh_waits(cx);
                }
            });
        })
        .detach();
    }

    /// Answer the held bruh calls whose wait `pages` shows is over.
    fn settle_bruh_waits(
        &mut self,
        pages: &[(String, Vec<ReactiveRun>)],
        cx: &mut Context<'_, Self>,
    ) {
        let due = due_bruh_answers(
            &mut self.bruh_waits.waits,
            self.reactive_automations.read(cx).crew(),
            pages,
        );
        for (wait, reply) in due {
            Self::resolve_thread_request(&wait.caller, &wait.request_id, reply, cx);
        }
    }
}

#[cfg(test)]
mod tests;
