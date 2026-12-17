use crate::{NotificationSettings, QuietHours};

pub struct NotificationForm {
    pub base: NotificationSettings,
    pub dirty: bool,
    pub system_notify: bool,
    pub system_ask: bool,
    pub quiet: bool,
    pub start: String,
    pub end: String,
    pub time_zone: String,
}

impl NotificationForm {
    pub fn open(base: NotificationSettings) -> Self {
        let (start, end, time_zone) = base.quiet_hours.as_ref().map_or_else(
            || ("22:00".into(), "07:00".into(), "UTC".into()),
            |q| (q.start.clone(), q.end.clone(), q.time_zone.clone()),
        );
        Self {
            system_notify: base.system_notify,
            system_ask: base.system_ask,
            quiet: base.quiet_hours.is_some(),
            base,
            dirty: false,
            start,
            end,
            time_zone,
        }
    }

    pub fn toggle_updates(&mut self) {
        self.system_notify = !self.system_notify;
        self.dirty = true;
    }

    pub fn settings(&self) -> NotificationSettings {
        NotificationSettings {
            system_notify: self.system_notify,
            system_ask: self.system_ask,
            quiet_hours: self.quiet.then(|| QuietHours {
                start: self.start.trim().to_string(),
                end: self.end.trim().to_string(),
                time_zone: self.time_zone.trim().to_string(),
            }),
        }
    }

    pub fn can_save(&self, busy: bool) -> bool {
        !busy
    }
}
