use super::*;

impl Browse {
    pub(in crate::dock::inbox::browse) fn scrolling_actions(&self) -> bool {
        self.document.is_some()
            && self.request.is_none()
            && self.triage.confirming.is_none()
            && self.triage.pending.is_none()
            && self.triage.notice.is_none()
    }

    pub(in crate::dock::inbox::browse) fn sync_status(&self) -> &'static str {
        if matches!(self.triage.pending, Some(Pending::Sync(_))) {
            "Syncing mail…"
        } else if self.mailbox().is_some() {
            "Saved mail"
        } else {
            "Choose an account"
        }
    }

    pub(in crate::dock::inbox::browse) fn sync_actions(&self, actions: &mut Vec<View<Action>>) {
        let enabled = self.snapshot.is_some()
            && self.triage.pending.is_none()
            && self.request.is_none()
            && self.triage.confirming.is_none();
        for (key, title, provider) in [
            ("mail-sync", "Sync Gmail", ServiceProvider::Gmail),
            (
                "mail-sync-outlook",
                "Sync Outlook",
                ServiceProvider::Outlook,
            ),
        ] {
            actions.push(
                button(
                    key,
                    title,
                    change(Change::Manage(self.scope(), Command::Sync(provider))),
                )
                .enabled(enabled)
                .control_style(chrome::plain()),
            );
        }
    }

    pub(in crate::dock::inbox::browse) fn operation_controls(
        &self,
        parts: &mut Vec<View<Action>>,
        narrow: bool,
        wide: bool,
    ) {
        if let Some(notice) = &self.triage.notice {
            parts.push(message("mail-notice", notice).height(if narrow { 56 } else { 36 }));
        }
        if self.snapshot.is_none() {
            return;
        }
        let action = |command| change(Change::Manage(self.scope(), command));
        if let (Some(token), Some(account)) = (self.triage.confirming, self.mailbox()) {
            let name = if account.account_label.is_empty() {
                account.provider.name()
            } else {
                &account.account_label
            };
            parts.push(message("mail-question",format!("Remove saved mail and drafts for {name} from this computer? Nothing will be deleted in Gmail or Outlook.")).height(if narrow { 78 } else { 44 }));
            parts.push(
                row([
                    button("mail-keep", "Cancel", action(Command::Cancel)),
                    button(
                        "mail-confirm",
                        "Confirm remove",
                        action(Command::Remove(token)),
                    ),
                ])
                .height(32),
            );
            return;
        }
        if let Some(Pending::Sync(sync)) = &self.triage.pending {
            parts.push(
                row([
                    button("mail-stop", "Stop sync", action(Command::Stop))
                        .enabled(!sync.stop)
                        .width(104),
                    spacer(),
                ])
                .height(32),
            );
            return;
        }
        let enabled = self.triage.pending.is_none() && self.request.is_none();
        let mut controls = vec![];
        if !wide {
            self.sync_actions(&mut controls);
        }
        if self.mailbox().is_some() {
            controls.push(
                button("mail-restart", "Restart sync", action(Command::Restart)).enabled(enabled),
            );
        }
        let mut options = vec![];
        if let Some(schedule) = self.schedule() {
            let checked = match &self.triage.pending {
                Some(Pending::Automatic {
                    mailbox, requested, ..
                }) if *mailbox == schedule.mailbox_id => *requested,
                _ => schedule.automatic,
            };
            options.push(
                button(
                    "mail-automatic",
                    if checked {
                        "Auto-check on"
                    } else {
                        "Auto-check off"
                    },
                    action(Command::Automatic(!checked)),
                )
                .checked(checked)
                .accessibility("Check for new mail automatically")
                .enabled(enabled),
            );
        }
        if self.removable() {
            options.push(
                button("mail-remove", "Remove saved mail", action(Command::Ask)).enabled(enabled),
            );
        }
        if !narrow {
            controls.append(&mut options);
        }
        if !controls.is_empty() {
            parts.push(row(controls).gap(4).height(32));
        }
        if !options.is_empty() {
            parts.push(row(options).gap(4).height(32));
        }
    }
}
