pub mod meetings_hub;
pub mod scheduling;

#[derive(Clone, Debug, PartialEq)]
pub struct CalendarEvent {
    pub id: u32,
    pub calendar_id: u32,
    pub title: String,
    pub notes: Option<String>,
    pub start_at_ms: i64,
    pub end_at_ms: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

pub fn locally_edited(event: &CalendarEvent, synced: i64) -> bool {
    event.updated_at > synced
}
