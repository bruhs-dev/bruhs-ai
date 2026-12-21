use super::*;

impl Browse {
    pub(in crate::dock::inbox::browse) fn operation_controls(
        &self,
        parts: &mut Vec<View<Action>>,
        narrow: bool,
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
        let mut controls = vec![
            button(
                "mail-sync",
                "Sync Gmail",
                action(Command::Sync(ServiceProvider::Gmail)),
            )
            .enabled(enabled),
            button(
                "mail-sync-outlook",
                "Sync Outlook",
                action(Command::Sync(ServiceProvider::Outlook)),
            )
            .enabled(enabled),
        ];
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
        parts.push(row(controls).gap(4).height(32));
        if !options.is_empty() {
            parts.push(row(options).gap(4).height(32));
        }
    }
}
