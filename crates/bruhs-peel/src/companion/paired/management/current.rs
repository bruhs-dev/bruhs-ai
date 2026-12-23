use super::*;
use crate::companion::pages::Tab;
use bruhs_models::EpochMs;

impl Page {
    pub(in crate::companion::paired) fn current(host: &Computer) -> Option<Box<Self>> {
        host.manage.as_ref()?;
        let mut page = Self::new(std::slice::from_ref(host));
        page.step = Step::Options(0);
        Some(Box::new(page))
    }

    pub(in crate::companion) fn close_review(&mut self) {
        self.step = Step::Options(0);
        self.token = Arc::new(());
    }

    pub(in crate::companion) fn can_revoke(&self) -> bool {
        self.targets[0].revoke
    }

    pub(in crate::companion) fn reviewing(&self) -> Option<Removal> {
        match self.step {
            Step::Review(_, kind) => Some(kind),
            _ => None,
        }
    }

    pub(in crate::companion) fn review(&self, kind: Removal) -> Action {
        self.press(Button::Review(kind))
    }

    pub(in crate::companion) fn confirm(&self) -> Action {
        self.press(Button::Confirm)
    }

    pub(in crate::companion) fn cancel(&self) -> Action {
        self.press(Button::Cancel)
    }

    pub(in crate::companion::paired) fn edit_current(
        inbox: &mut Inbox,
        edit: Edit,
        cx: &mut Context<Action>,
    ) -> Option<Box<Self>> {
        if !inbox.foreground
            || inbox.commands.busy()
            || !inbox.pages.sharing
            || inbox.pages.tab != Tab::Settings
            || inbox.opened().is_some()
        {
            return None;
        }
        let connection = inbox.pages.connection.as_ref()?;
        let page = inbox.pages.management.as_mut()?;
        let kind = match &edit.0 {
            Message::Press(_, Button::Review(kind)) => Some(*kind),
            Message::Press(_, Button::Confirm) => page.reviewing(),
            Message::Press(_, Button::Cancel) => None,
            _ => return None,
        };
        if kind == Some(Removal::Revoke)
            && (!page.can_revoke()
                || connection.device.revoked
                || connection.device.expires_at_ms <= EpochMs::now().as_millis()
                || inbox.outbox.as_ref().is_some_and(|q| q.offline))
        {
            return None;
        }
        page.update(edit, true, cx);
        if matches!(page.step, Step::Pending(_) | Step::Failed(..)) {
            inbox.pages.management.take()
        } else {
            None
        }
    }
}
