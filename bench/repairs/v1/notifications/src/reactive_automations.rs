use crate::{notifications::NotificationForm, NotificationSettings};

pub struct ReactiveAutomations {
    pub notify_form: Option<NotificationForm>,
}

impl ReactiveAutomations {
    pub fn refresh(&mut self, settings: Option<&NotificationSettings>) {
        if self
            .notify_form
            .as_ref()
            .is_some_and(|form| !form.dirty && Some(&form.base) != settings)
        {
            self.notify_form = None;
        }
    }
}
