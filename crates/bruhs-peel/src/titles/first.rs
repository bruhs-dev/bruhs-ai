use super::{Action, Context, Event, Sidebar, GENERAL};
use crate::{snapshot::StoredMessage, Thread};
use bruhs_models::logic::{attachments::UploadedFile, sidebar::apply_title_instructions};
use std::sync::{Arc, Weak};

impl Thread {
    pub(crate) fn begin_turn(
        &mut self,
        text: String,
        files: Vec<UploadedFile>,
        cx: &mut Context<Action>,
    ) {
        let placeholder = self.title == GENERAL
            || self
                .reply
                .fork()
                .is_some_and(|fork| self.title.strip_suffix(" fork") == Some(fork.title.as_str()));
        if placeholder && self.reply.first_user_message().is_none() {
            cx.emit(Action::Title(Event::First(self.key)));
        }
        self.reply.begin(text, files);
    }
}

impl super::TitleRequest {
    /// Derive the offline title from the first user message and the saved title rules.
    pub fn local_title(&self, instructions: &str) -> String {
        let first = self
            .turns
            .iter()
            .find(|turn| turn.from_user)
            .map_or("", |turn| turn.text.as_str());
        local_title(&self.title, first, instructions)
    }
}

fn local_title(current: &str, prompt: &str, instructions: &str) -> String {
    let line = prompt.trim().lines().next().unwrap_or_default().trim();
    let mut chars = line.chars();
    let mut title: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        title.push('…');
    }
    apply_title_instructions(
        if title.is_empty() { current } else { &title },
        instructions,
    )
}

impl Sidebar {
    pub(super) fn name_first_turn(&mut self, key: u64, cx: &mut Context<Action>) {
        let Some(id) = self.ids.get(usize::try_from(key).unwrap_or(usize::MAX)) else {
            return;
        };
        let Some(thread) = self.threads.get(id).filter(|t| t.key == key) else {
            return;
        };
        let Some(first) = thread.reply.first_user_message() else {
            return;
        };
        let global = self.titles.instructions.trim();
        let instructions = self
            .titles
            .scoped
            .get(self.project_name(thread))
            .map_or_else(
                || global.to_owned(),
                |local| format!("{global}\n{}", local.trim()),
            );
        let title = local_title(&thread.title, first.title_input().0, &instructions);
        if self.titles.available() && !self.titles.pending(id) {
            self.titles.waiting.push_back(Job {
                id: id.clone(),
                initial: Some((
                    Arc::downgrade(first),
                    super::Pending::new(first, title.clone()),
                )),
            });
        }
        if title != thread.title {
            self.threads.get_mut(id).expect("existing thread").title = title;
            self.schedule_checkpoint(cx, false);
        }
        self.start_title(cx);
        self.refresh();
    }
}

pub(super) struct Job {
    pub(super) id: String,
    pub(super) initial: Option<(Weak<StoredMessage>, super::Pending)>,
}

impl Job {
    pub(super) fn current(&self, thread: &Thread) -> bool {
        self.initial.as_ref().is_none_or(|(message, record)| {
            thread.title == record.expected
                && thread
                    .reply
                    .first_user_message()
                    .is_some_and(|first| message.ptr_eq(&Arc::downgrade(first)))
        })
    }

    pub(super) fn turns(&self, thread: &Thread) -> Vec<super::TitleTurn> {
        if self.initial.is_none() {
            return thread.reply.title_turns();
        }
        let first = thread
            .reply
            .first_user_message()
            .expect("current first prompt");
        let (text, files) = first.title_input();
        vec![super::TitleTurn {
            from_user: true,
            text: text.to_owned(),
            files: files.to_vec(),
        }]
    }
}

impl crate::snapshot::ForkContext {
    pub(super) fn title_text(&self) -> impl Iterator<Item = (bool, &str)> {
        use bruhs_models::{agent::Role, logic::portable::PortablePart};
        self.history.iter().filter_map(|message| {
            let from_user = match message.role {
                Role::User => true,
                Role::Assistant => false,
                Role::Tool => return None,
            };
            let text = message.parts.iter().find_map(|part| match part {
                PortablePart::Text(text) => Some(text.as_str()),
                _ => None,
            })?;
            (!text.trim().is_empty()).then_some((from_user, text))
        })
    }
}

impl super::Titles {
    pub(super) fn defer(&mut self, mut job: Job, cx: &mut Context<Action>) {
        let Some((_, record)) = &mut job.initial else {
            return;
        };
        let Some(&seconds) = [2, 4].get(usize::from(record.failures)) else {
            return;
        };
        record.failures += 1;
        record.retry_at_ms = crate::EpochMs::now()
            .as_millis()
            .saturating_add(i64::try_from(seconds * 1000).unwrap_or(4000));
        let now = std::time::Instant::now();
        let deadline = now + std::time::Duration::from_secs(seconds);
        let index = self.delayed.partition_point(|(at, _)| *at <= deadline);
        self.delayed.insert(index, (deadline, job));
        if index == 0 {
            self.schedule_next(now, cx);
        }
    }

    fn schedule_next(&self, now: std::time::Instant, cx: &mut Context<Action>) {
        if let Some((deadline, _)) = self.delayed.front() {
            cx.after(
                "retry-first-title",
                deadline.saturating_duration_since(now),
                Action::Title(Event::Resume(*deadline)),
            );
        }
    }

    pub(super) fn resume(&mut self, deadline: std::time::Instant, cx: &mut Context<Action>) {
        let now = std::time::Instant::now().max(deadline);
        let ready = self.delayed.partition_point(|(at, _)| *at <= now);
        self.waiting
            .extend(self.delayed.drain(..ready).map(|(_, job)| job));
        self.schedule_next(now, cx);
    }
}
