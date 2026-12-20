use crate::{chat::Live, Sidebar, Thread};
use bruhs_models::{mobile::*, secrets::review_text, Uuid};

pub(super) fn label(text: &str, budget: usize) -> String {
    let prefix = text_slice(text, 0, budget)
        .expect("label budget fits a character")
        .0;
    let visible = review_text(prefix);
    text_slice(&visible, 0, budget)
        .expect("label budget fits a character")
        .0
        .to_owned()
}

struct Visible<'a> {
    id: &'a str,
    thread: &'a Thread,
    project: &'a str,
    live: &'a Live,
    queued: usize,
}

impl Visible<'_> {
    fn summary(&self) -> MobileThread {
        let key = self.thread.key;
        let needs_answer = self.live.needs_answer(key);
        let state = if needs_answer || self.live.secret_pending(key) {
            MobileThreadState::LaptopAction
        } else if self.live.waiting(key) {
            MobileThreadState::NeedsApproval
        } else if self.live.working(key) {
            MobileThreadState::Running
        } else {
            MobileThreadState::Idle
        };
        MobileThread {
            id: self.id.to_owned(),
            project: label(self.project, 512),
            title: label(&self.thread.title, 512),
            model: label(&self.thread.model.id, 256),
            branch: String::new(),
            updated_at_ms: self.thread.updated_at_ms,
            context: None,
            last_turn: self.thread.reply.phone_last_turn(),
            state,
            needs_answer,
        }
    }

    fn snapshot(&self, before: Option<usize>, scopes: &MobileScopes) -> Option<MobileReadReply> {
        let history = &self.thread.reply;
        let end = before.unwrap_or(history.phone_len());
        if end > history.phone_len() {
            return None;
        }
        let thread = self.summary();
        let mut page = MobileThreadSnapshot {
            model: thread.model.clone(),
            thread,
            messages: Vec::new(),
            next_before: None,
            permission: None,
            question: None,
            queued_prompts: self.queued,
            laptop_action_required: self.live.waiting(self.thread.key),
        };
        if page.laptop_action_required {
            self.live.phone_review(self.thread.key, scopes, &mut page);
        }
        let mut envelope = MobileReadReply::Thread(Box::new(page));
        let mut used = serde_json::to_vec(&envelope).ok()?.len() + 20;
        if used + 1024 > RESPONSE_BYTES {
            let MobileReadReply::Thread(page) = &mut envelope else {
                unreachable!()
            };
            page.permission = None;
            page.question = None;
            page.laptop_action_required = true;
            used = serde_json::to_vec(&envelope).ok()?.len() + 20;
        }
        let MobileReadReply::Thread(mut page) = envelope else {
            unreachable!()
        };
        for index in (0..end).rev().take(PAGE_SIZE) {
            let budget = TEXT_BYTES.min(RESPONSE_BYTES.saturating_sub(used + 512) / 6);
            if budget == 0 {
                break;
            }
            let row = history.phone_row(index, budget)?;
            used += serde_json::to_vec(&row).ok()?.len() + 1;
            if used > RESPONSE_BYTES {
                break;
            }
            page.messages.push(row);
        }
        if end > 0 && page.messages.is_empty() {
            return None;
        }
        page.messages.reverse();
        page.next_before = page.messages.first().map(|m| m.index).filter(|i| *i > 0);
        Some(MobileReadReply::Thread(page))
    }
}

impl Sidebar {
    pub(crate) fn phone_visible(&self, id: &str) -> bool {
        self.phone_visible_for(id, None)
    }

    pub(crate) fn phone_visible_for(&self, id: &str, projects: Option<&super::Projects>) -> bool {
        self.phone_thread(id, projects).is_some()
    }

    fn phone_thread<'a>(
        &'a self,
        id: &'a str,
        projects: Option<&super::Projects>,
    ) -> Option<Visible<'a>> {
        let live = self.live.as_ref()?;
        let thread = self.threads.get(id)?;
        let project = if let Some(index) = thread.project {
            let project = self.projects.get(index)?;
            if project.name.trim().is_empty() || project.path != thread.reply.project_path() {
                return None;
            }
            project.name.as_str()
        } else if projects?.owns(id, thread) {
            "Scratch"
        } else {
            return None;
        };
        let (imported, queued) = live.phone_state(thread.key);
        if imported
            || Uuid::parse_str(id).is_err()
            || !std::path::Path::new(thread.reply.project_path()).is_absolute()
            || live.missing_project(thread)
            || !thread.reply.phone_eligible()
        {
            return None;
        }
        Some(Visible {
            id,
            thread,
            project,
            live,
            queued,
        })
    }

    #[cfg(test)]
    fn phone_read(&self, read: &MobileRead) -> Option<MobileReadReply> {
        self.phone_read_scoped(read, &MobileScopes::default())
    }

    #[cfg(test)]
    pub(crate) fn phone_read_scoped(
        &self,
        read: &MobileRead,
        scopes: &MobileScopes,
    ) -> Option<MobileReadReply> {
        self.phone_read_for(read, scopes, None)
    }

    pub(crate) fn phone_read_for(
        &self,
        read: &MobileRead,
        scopes: &MobileScopes,
        projects: Option<&super::Projects>,
    ) -> Option<MobileReadReply> {
        match read {
            MobileRead::Threads { offset } => {
                let mut used = 128;
                let mut threads = Vec::new();
                let mut next_offset = None;
                for visible in self
                    .ids
                    .iter()
                    .filter_map(|id| self.phone_thread(id, projects))
                    .skip(*offset)
                {
                    let row = visible.summary();
                    used += serde_json::to_vec(&row).ok()?.len() + 1;
                    if threads.len() == PAGE_SIZE || used > RESPONSE_BYTES {
                        if threads.is_empty() {
                            return None;
                        }
                        next_offset = Some(offset.checked_add(threads.len())?);
                        break;
                    }
                    threads.push(row);
                }
                Some(MobileReadReply::Threads(MobileThreadPage {
                    threads,
                    next_offset,
                }))
            }
            MobileRead::Thread { thread_id, before } => self
                .phone_thread(thread_id, projects)?
                .snapshot(*before, scopes),
            MobileRead::Message {
                thread_id,
                index,
                reference,
                offset,
                revision,
            } => {
                let history = &self.phone_thread(thread_id, projects)?.thread.reply;
                history
                    .phone_text(*index, reference, *offset, revision.as_deref())
                    .map(MobileReadReply::Text)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
