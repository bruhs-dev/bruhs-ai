use super::*;
use bruhs_models::mobile::MobileScope;

impl Inbox {
    pub(super) fn thread_header(&self, thread: &MobileThread, bounds: Rect) -> Vec<View<Action>> {
        if self.phone_layout() {
            return self.phone_header(thread, bounds);
        }
        let connected = self.pages.connection.is_some();
        let mut actions = vec![button(
            "back",
            if connected { "Back" } else { "Threads" },
            Action::Back,
        )
        .height(44)
        .enabled(!self.commands.busy())];
        if self.reader.is_some() {
            actions.push(
                button(
                    "refresh",
                    if self.reading {
                        "Loading…"
                    } else {
                        "Refresh"
                    },
                    Action::Refresh,
                )
                .height(44)
                .enabled(!self.reading && !self.commands.busy()),
            );
        }
        if self.pages.allowed(MobileScope::Diff) {
            actions.push(
                button(
                    "view-diff",
                    "View diff",
                    Action::Changes(changes::Change::Show),
                )
                .height(44)
                .enabled(!self.commands.busy()),
            );
        }
        let mut detail = vec![
            row(actions).height(44),
            heading("title", &thread.title).height(32),
        ];
        if self.offers_terminal() && !self.terminal_in_options() {
            detail.push(self.terminal_button());
        }
        if connected {
            let parts = [
                thread.project.as_str(),
                thread.branch.as_str(),
                thread.model.as_str(),
                Status::of(thread).label(),
            ];
            let summary = parts
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            detail.push(label("status", summary).height(32));
        } else {
            detail.extend([
                label("status", Status::of(thread).label()),
                label("project", &thread.project),
                label("branch", &thread.branch),
                label("model", &thread.model),
            ]);
        }
        if !self.read_only
            || self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.save_pin.is_some())
        {
            let pinned = self.pinned.contains(&thread.id);
            detail
                .push(button("pin", if pinned { "Unpin" } else { "Pin" }, Action::Pin).height(44));
        }
        let project = button("project-only", "Project threads", Action::OnlyProject)
            .height(44)
            .enabled(!self.commands.busy());
        if self.pages.allowed(MobileScope::Prompt)
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.saved.is_some())
            && matches!(self.history, Some(History::Ready(_)))
        {
            let options = button(
                "thread-options",
                "Thread options",
                Action::Prompts(prompts::Edit::Options),
            )
            .height(44)
            .enabled(!self.commands.busy());
            detail.push(row([project, options]).height(44));
        } else {
            detail.push(project);
        }
        detail
    }

    pub(super) fn composer(
        &self,
        thread: &MobileThread,
        detail: &mut Vec<View<Action>>,
        bounds: Rect,
    ) {
        if !self.pages.allowed(MobileScope::Prompt) {
            if let Some(notice) = self.commands.notice {
                detail.push(label("command-notice", notice).height(48));
            }
            if let Some(key) = self.opened.filter(|_| self.has_read_only_footer()) {
                detail.push(self.access_footer(key));
            }
            return;
        }
        let Some(drafts) = self
            .pages
            .connection
            .as_ref()
            .and_then(|c| c.drafts.as_ref())
        else {
            return;
        };
        if !matches!(self.history, Some(History::Ready(_))) {
            return;
        }
        let value = drafts.values.get(&thread.id).map_or("", String::as_str);
        let enabled = self
            .pages
            .connection
            .as_ref()
            .is_some_and(|c| c.submit.is_some());
        let notice = if let Some(error) = self.draft_errors.get(&thread.id) {
            Some(*error)
        } else if self.media_error.is_some() {
            self.media_error
        } else if enabled {
            self.commands.notice
        } else {
            Some("Draft only. Sending is unavailable in the reader.")
        };
        if let Some(notice) = notice {
            detail.push(label("draft-mode", notice).height(48));
        }
        if self.phone_layout() {
            detail.push(self.phone_composer(thread, value, enabled, bounds));
            return;
        }
        if enabled {
            detail.push(self.command_controls(thread, value));
        }
        detail.push(
            editor(
                "message",
                "Message Bruhs",
                self.keys[&thread.id],
                value,
                Action::Draft,
            )
            .height(76),
        );
    }
}
