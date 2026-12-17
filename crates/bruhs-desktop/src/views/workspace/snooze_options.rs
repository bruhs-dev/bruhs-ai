use super::*;
pub(super) use bruhs_ui::snooze::{Choice, MAX_OPTIONS};

impl Workspace {
    pub(super) fn snooze_choices(&self, path: &str) -> Option<&[Choice]> {
        self.project_defaults
            .get(path)
            .and_then(|p| p.snooze_choices.as_deref())
            .or(self.snooze_options.as_deref())
    }
}
