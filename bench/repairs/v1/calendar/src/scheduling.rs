use crate::CalendarEvent;

pub struct SchedulingConflict {
    pub event_id: u32,
    pub remote_start_at_ms: i64,
    pub remote_end_at_ms: i64,
    pub remote: Option<RemoteEventDetail>,
}

pub struct RemoteEventDetail {
    pub title: String,
    pub notes: Option<String>,
}

impl SchedulingConflict {
    pub fn detected(remote: &CalendarEvent) -> Self {
        Self {
            event_id: remote.id,
            remote_start_at_ms: remote.start_at_ms,
            remote_end_at_ms: remote.end_at_ms,
            remote: Some(RemoteEventDetail {
                title: remote.title.clone(),
                notes: remote.notes.clone(),
            }),
        }
    }

    pub fn apply_remote(&self, event: &mut CalendarEvent, now_ms: i64) {
        event.start_at_ms = self.remote_start_at_ms;
        event.end_at_ms = self.remote_end_at_ms;
        if let Some(remote) = &self.remote {
            event.title.clone_from(&remote.title);
            event.notes.clone_from(&remote.notes);
        }
        event.updated_at = now_ms;
    }
}
