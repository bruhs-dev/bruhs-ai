use crate::{scheduling::SchedulingConflict, CalendarEvent};
use std::collections::BTreeMap;

pub struct MeetingsHub {
    pub google_events: Vec<CalendarEvent>,
    pub completed_syncs: BTreeMap<u32, i64>,
    pub search_revision: u64,
}

impl MeetingsHub {
    pub fn accept_remote_event(&mut self, conflict: &SchedulingConflict, now_ms: i64) {
        if let Some(event) = self
            .google_events
            .iter_mut()
            .find(|event| event.id == conflict.event_id)
        {
            conflict.apply_remote(event, now_ms);
        }
    }
}
