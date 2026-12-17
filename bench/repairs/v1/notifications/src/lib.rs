pub mod notifications;
pub mod reactive_automations;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuietHours {
    pub start: String,
    pub end: String,
    pub time_zone: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationSettings {
    pub system_notify: bool,
    pub system_ask: bool,
    pub quiet_hours: Option<QuietHours>,
}
