use super::{Task, TaskDetails};
use bruhs_models::{
    time::{format_relative_ms, RelativeTimeStyle},
    EpochMs,
};
use peel::Item;
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(in crate::panel) struct Presentation {
    pub(in crate::panel) details: Arc<HashMap<String, TaskDetails>>,
    pub(super) compact: bool,
    rendered_at: EpochMs,
    refresh_at: Option<i64>,
}

impl Presentation {
    pub(super) fn needs_update(&self, width: u16, now: EpochMs) -> bool {
        self.compact != (width < 360)
            || now < self.rendered_at
            || self.refresh_at.is_some_and(|next| now.as_millis() >= next)
    }

    pub(super) fn start(&mut self, width: u16, now: EpochMs) {
        self.compact = width < 360;
        self.rendered_at = now;
        self.refresh_at = None;
    }

    pub(super) fn row(&mut self, id: u64, task: &Task) -> Item {
        let mut item = Item::new(id, task.label.as_str());
        let status = if let Some((kind, status)) = task.status.split_once(" · ") {
            item = item.leading(kind);
            status
        } else {
            &task.status
        };
        item = item.detail(status);
        if let Some(info) = self.details.get(&task.id) {
            if let Some(caption) = &info.subtitle {
                item = item.footer(caption.as_str(), None);
            }
            if let Some(at) = info.timestamp {
                let now = self.rendered_at;
                let elapsed = now.millis_since(at).max(0);
                let unit = if elapsed < 3_600_000 {
                    60_000
                } else if elapsed < 86_400_000 {
                    3_600_000
                } else {
                    86_400_000
                };
                let next = at.as_millis() + (elapsed / unit + 1) * unit;
                self.refresh_at = Some(self.refresh_at.map_or(next, |current| current.min(next)));
                item = item.trailing(format_relative_ms(at, now, RelativeTimeStyle::CompactDays));
            }
        }
        item
    }
}
