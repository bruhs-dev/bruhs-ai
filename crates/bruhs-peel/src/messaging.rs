use super::{Action, Context, Sidebar, ThreadStart};
use crate::chat::ThreadCall;
use bruhs_models::thread_link::{
    answer_reply, delivered_reply, list_reply, pick_role, plan_message, read_reply,
    recipient_waiting_reply, resolve_thread, Answer, Created, DeliveryState, Outgoing, Recipient,
    ThreadAccess, ThreadCard, ThreadOperation, ThreadReply, MAX_HOPS,
};

pub(crate) enum Ended {
    Replied(String),
    Failed(String),
    Stopped,
}

#[derive(PartialEq, Eq)]
enum Awaited {
    Placement,
    Turn(u64),
}

struct Wait {
    caller: u64,
    recipient: u64,
    awaited: Awaited,
    call: ThreadCall,
}

#[derive(Default)]
pub(crate) struct Waits(Vec<Wait>);

impl Waits {
    pub(crate) fn launched(&mut self, key: u64, generation: u64) {
        for wait in &mut self.0 {
            if wait.recipient == key && wait.awaited == Awaited::Placement {
                wait.awaited = Awaited::Turn(generation);
            }
        }
    }
}

impl Sidebar {
    pub(crate) fn toggle_messaging(&mut self, key: u64, cx: &mut Context<Action>) {
        if self.live.is_none() {
            return;
        }
        let Some(id) = self.ids.get(usize::try_from(key).unwrap_or(usize::MAX)) else {
            return;
        };
        let Some(thread) = self.threads.get_mut(id) else {
            return;
        };
        thread.access = if thread.access == ThreadAccess::Off {
            cx.announce("Thread messaging on");
            ThreadAccess::Message
        } else {
            cx.announce("Thread messaging off");
            ThreadAccess::Off
        };
        #[cfg(target_os = "macos")]
        if thread.access == ThreadAccess::Off {
            self.revoke_board_call(key);
        }
        self.refresh();
        self.schedule_checkpoint(cx, false);
    }

    fn ordered_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&String> = self.active_ids().collect();
        ids.sort_by_key(|id| std::cmp::Reverse(self.threads[*id].updated_at_ms));
        ids.into_iter().map(String::as_str).collect()
    }

    pub(crate) fn answer_thread_call(
        &mut self,
        key: u64,
        call: ThreadCall,
        cx: &mut Context<Action>,
    ) {
        let off = self
            .threads
            .get(self.id(key))
            .is_none_or(|thread| thread.access == ThreadAccess::Off);
        #[cfg(target_os = "macos")]
        let off = (off
            || self
                .live
                .as_ref()
                .is_some_and(|live| live.board_only_turn(key)))
            && !matches!(&call.operation, ThreadOperation::Whiteboard { .. });
        if off {
            (call.answer)(ThreadReply::refused(
                "Thread messaging is off. Enable it in the thread menu before sending a turn.",
            ));
            return;
        }
        let reply = match &call.operation {
            ThreadOperation::List => Some(self.list_threads(key)),
            ThreadOperation::Read { thread_id, limit } => Some(self.read_thread(thread_id, *limit)),
            ThreadOperation::Message {
                thread_id,
                title,
                message,
                wait,
                role,
            } => {
                let message = Message {
                    thread_id: thread_id.as_deref(),
                    title: title.as_deref(),
                    message,
                    wait: *wait,
                    role: role.as_deref(),
                };
                match self.send_thread_message(key, &message, cx) {
                    Ok(Sent::Now(reply)) | Err(reply) => Some(reply),
                    Ok(Sent::Wait(recipient, awaited)) => {
                        self.thread_waits.0.push(Wait {
                            caller: key,
                            recipient,
                            awaited,
                            call,
                        });
                        return;
                    }
                }
            }
            ThreadOperation::MessageBruh { .. } => Some(ThreadReply::refused(
                "Bruhs are not available in this window. Message a thread instead.",
            )),
            #[cfg(target_os = "macos")]
            ThreadOperation::Whiteboard { .. } => {
                self.answer_board_request(key, call, cx);
                return;
            }
            #[cfg(not(target_os = "macos"))]
            ThreadOperation::Whiteboard { .. } => Some(ThreadReply::refused(
                "Whiteboard tools are not available in this window yet.",
            )),
        };
        if let Some(reply) = reply {
            (call.answer)(reply);
        }
    }

    fn list_threads(&self, key: u64) -> ThreadReply {
        let live = self.live.as_ref();
        let ids = self.ordered_ids();
        let cards: Vec<ThreadCard<'_>> = ids
            .iter()
            .map(|id| {
                let thread = &self.threads[*id];
                let project = self.project_name(thread);
                ThreadCard {
                    id,
                    title: &thread.title,
                    project: (!project.is_empty()).then_some(project),
                    running: live.is_some_and(|l| l.working(thread.key)),
                    queued: live.map_or(0, |l| l.queued(thread.key)),
                    model: thread.reply.answer_model(&thread.model.id),
                    role: live.and_then(|l| l.resolved_role_name(thread.key)),
                }
            })
            .collect();
        let project = self
            .threads
            .get(self.id(key))
            .map_or("", |caller| self.project_name(caller));
        let roles = live
            .map(|l| l.roles.book.resolved(project))
            .unwrap_or_default();
        list_reply(&cards, self.id(key), &roles, &[])
    }

    fn read_thread(&self, reference: &str, limit: Option<u32>) -> ThreadReply {
        let ids = self.ordered_ids();
        let id = match resolve_thread(reference, &ids) {
            Ok(id) => id,
            Err(reply) => return reply,
        };
        let thread = &self.threads[id];
        let running = self.live.as_ref().is_some_and(|l| l.working(thread.key));
        read_reply(&thread.title, running, &thread.reply.thread_lines(), limit)
    }

    fn send_thread_message(
        &mut self,
        key: u64,
        message: &Message<'_>,
        cx: &mut Context<Action>,
    ) -> Result<Sent, ThreadReply> {
        let caller_id = self.id(key).to_owned();
        let caller = &self.threads[&caller_id];
        let book = &self.live.as_ref().expect("live chat").roles.book;
        let role = pick_role(book, self.project_name(caller), message.role)?;
        let ids = self.ordered_ids();
        let existing = match message.thread_id {
            Some(reference) => Some(resolve_thread(reference, &ids)?.to_owned()),
            None => None,
        };
        let live = self.live.as_ref().expect("live chat");
        let recipient_key = existing.as_ref().map(|id| self.threads[id].key);
        if message.wait {
            if let Some(recipient) = recipient_key {
                if self.thread_waits.0.iter().any(|w| w.caller == recipient) {
                    let id = existing.as_deref().unwrap_or_default();
                    return Err(recipient_waiting_reply(id, &self.threads[id].title, &ids));
                }
            }
        }
        let ready = match &existing {
            Some(id) => {
                let thread = &self.threads[id];
                live.idle(thread.key) && live.can_send(thread)
            }
            None => live.can_send(caller),
        };
        let wait = message.wait && ready;
        let delivery = plan_message(&Outgoing {
            caller_id: &caller_id,
            caller_title: &caller.title,
            caller_prompt: caller.reply.last_prompt(),
            ids: &ids,
            thread_id: existing.as_deref(),
            title: message.title,
            message: message.message,
            wait,
            max_hops: MAX_HOPS,
        })?;
        let (recipient, created) = match delivery.recipient {
            Recipient::Existing(id) => (id, None),
            Recipient::New { title } => {
                let project = caller.project;
                let place = caller.reply.place().clone();
                let branch = caller.reply.branch().map(str::to_owned);
                let model = match role.as_ref().and_then(|role| role.model.clone()) {
                    Some(model) => crate::model_picker::Selection::new(model),
                    None => caller.model.clone(),
                };
                let key = self.insert_thread(project, ThreadStart::New, model, cx);
                let id = self.id(key).to_owned();
                let thread = self.threads.get_mut(&id).expect("new thread");
                thread.title = title;
                thread.access = ThreadAccess::Message;
                thread.access_override = None;
                if let Some(path) = place.worktree {
                    thread.reply.place_on(path, branch);
                    if place.settings_root.is_some() {
                        thread.reply.place_mut().settings_root = place.settings_root;
                    }
                } else if place.locked {
                    thread.reply.place_mut().lock();
                }
                self.assign_role(key, role.clone());
                (id, Some(()))
            }
        };
        let live = self.live.as_mut().expect("live chat");
        let thread = self.threads.get_mut(&recipient).expect("recipient thread");
        let recipient_key = thread.key;
        let settings = &self.dock.code.worktrees;
        let running = live.deliver_or_queue(&recipient, thread, delivery.prompt, settings, cx);
        let started = if running {
            Some(Awaited::Turn(live.generation(recipient_key)))
        } else if ready && live.places.placing(recipient_key) {
            Some(Awaited::Placement)
        } else {
            None
        };
        self.refresh_shelves();
        self.schedule_checkpoint(cx, false);
        let state = match started {
            Some(awaited) if wait => return Ok(Sent::Wait(recipient_key, awaited)),
            Some(_) => DeliveryState::Started,
            None if message.wait => DeliveryState::QueuedNotAwaited,
            None => DeliveryState::Queued,
        };
        let ids = self.ordered_ids();
        let created = created.map(|()| Created {
            role: role.as_ref().map(|role| role.name.as_str()),
        });
        Ok(Sent::Now(delivered_reply(
            &recipient,
            &self.threads[&recipient].title,
            &ids,
            created,
            state,
        )))
    }

    pub(crate) fn settle_thread_waits(&mut self, key: u64, generation: u64, ended: Ended) {
        self.thread_waits.0.retain(|w| w.caller != key);
        let answer = match &ended {
            Ended::Replied(text) => Answer::Replied(text),
            Ended::Failed(error) => Answer::Failed(error),
            Ended::Stopped => Answer::Stopped,
        };
        self.answer_waits(key, Awaited::Turn(generation), answer);
    }

    pub(crate) fn placement_aborted(&mut self, key: u64, error: Option<&str>) {
        self.answer_waits(
            key,
            Awaited::Placement,
            error.map_or(Answer::Removed, Answer::Failed),
        );
    }

    fn answer_waits(&mut self, key: u64, awaited: Awaited, answer: Answer<'_>) {
        let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.thread_waits.0)
            .into_iter()
            .partition(|w| w.recipient == key && w.awaited == awaited);
        self.thread_waits.0 = rest;
        if done.is_empty() {
            return;
        }
        let id = usize::try_from(key)
            .ok()
            .and_then(|index| self.ids.get(index))
            .map_or("", String::as_str);
        let ids = self.ordered_ids();
        let title = self.threads.get(id).map_or("", |t| t.title.as_str());
        for wait in done {
            (wait.call.answer)(answer_reply(id, title, &ids, answer));
        }
    }
}

enum Sent {
    Now(ThreadReply),
    Wait(u64, Awaited),
}

struct Message<'a> {
    thread_id: Option<&'a str>,
    title: Option<&'a str>,
    message: &'a str,
    wait: bool,
    role: Option<&'a str>,
}
