use super::{first::Job, Action, Context, Sidebar, Titles};
use crate::{snapshot::StoredMessage, EpochMs};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub(super) expected: String,
    first_message: String,
    pub(super) failures: u8,
    pub(super) retry_at_ms: i64,
}

fn message_key(message: &StoredMessage) -> String {
    let (text, files) = message.title_input();
    let mut hash = Sha256::new();
    let mut add = |s: &str| {
        hash.update((s.len() as u64).to_le_bytes());
        hash.update(s.as_bytes());
    };
    add(bruhs_models::logic::composer_text::without_uploaded_file_labels(text, files));
    for file in files {
        add(&file.name);
        add(&file.path);
    }
    format!("{:x}", hash.finalize())
}

impl Pending {
    pub(super) fn new(message: &StoredMessage, expected: String) -> Self {
        Self {
            expected,
            first_message: message_key(message),
            failures: 0,
            retry_at_ms: 0,
        }
    }
}

impl Sidebar {
    pub(crate) fn pending_titles(&self) -> BTreeMap<String, Pending> {
        self.titles
            .jobs()
            .filter_map(|job| {
                let (_, record) = job.initial.as_ref()?;
                let thread = self.threads.get(&job.id)?;
                job.current(thread)
                    .then(|| (job.id.clone(), record.clone()))
            })
            .collect()
    }

    pub(crate) fn restore_titles(&mut self, saved: BTreeMap<String, &serde_json::value::RawValue>) {
        let now = Instant::now();
        let epoch = EpochMs::now().as_millis();
        for (id, raw) in saved {
            let Ok(record) = serde_json::from_str::<Pending>(raw.get()) else {
                continue;
            };
            let Some(thread) = self.threads.get(&id) else {
                continue;
            };
            if record.failures > 2 || thread.title != record.expected {
                continue;
            }
            let Some(first) = thread.reply.first_user_message() else {
                continue;
            };
            if record.first_message != message_key(first) {
                continue;
            }
            let remaining = record.retry_at_ms.saturating_sub(epoch).clamp(0, 4_000);
            let job = Job {
                id,
                initial: Some((Arc::downgrade(first), record)),
            };
            if remaining == 0 {
                self.titles.waiting.push_back(job);
            } else {
                self.titles
                    .delayed
                    .push_back((now + Duration::from_millis(remaining.cast_unsigned()), job));
            }
        }
        self.titles
            .delayed
            .make_contiguous()
            .sort_by_key(|(at, _)| *at);
    }

    pub(crate) fn resume_titles(&mut self, cx: &mut Context<Action>) {
        if self.titles.available()
            && (!self.titles.delayed.is_empty() || !self.titles.waiting.is_empty())
        {
            self.titles.resume(Instant::now(), cx);
            self.start_title(cx);
            self.refresh();
        }
    }
}

impl Titles {
    pub(super) fn jobs(&self) -> impl Iterator<Item = &Job> {
        self.running
            .iter()
            .chain(&self.waiting)
            .chain(self.delayed.iter().map(|(_, job)| job))
    }
}
