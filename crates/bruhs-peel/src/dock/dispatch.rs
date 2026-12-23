use super::*;
use crate::KeyContext;
use peel::{Shortcut, ShortcutFocus, ShortcutKey};

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Open(Page),
    History(bool),
    Composer,
    NewTask,
    Workbench(Key),
    Stop(u64),
}

impl Sidebar {
    pub(crate) fn command_for(&self, key: Shortcut, ctx: &KeyContext) -> Option<&str> {
        self.keybindings.map.modified(
            key.key.name(&mut [0; 4])?,
            key.primary,
            key.shift,
            key.alt,
            ctx,
        )
    }

    pub(crate) fn shortcut_command(
        &self,
        key: Shortcut,
        focus: Option<ShortcutFocus>,
    ) -> Option<&str> {
        let ctx = self.binding_context(focus.map(|f| f.key), focus.is_some_and(|f| f.accepts_text));
        self.command_for(key, &ctx)
    }

    pub(crate) fn usage_character(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        if !self.dock.usage_keys_live() {
            return None;
        }
        let ctx = self.binding_context(focus, false);
        self.dock
            .usage_key(self.keybindings.map.unmodified(ch, &ctx)?)
    }

    pub(crate) fn usage_shortcut(
        &self,
        key: Shortcut,
        focus: Option<ShortcutFocus>,
    ) -> Option<Action> {
        if !self.dock.usage_keys_live() || focus.is_some_and(|f| f.accepts_text) {
            return None;
        }
        let command = self.shortcut_command(key, focus).or_else(|| {
            if !key.primary || key.alt {
                return None;
            }
            let digit = match key.key {
                ShortcutKey::Character('!') => '1',
                ShortcutKey::Character('@') => '2',
                ShortcutKey::Character('#') => '3',
                ShortcutKey::Character('$') => '4',
                _ => return None,
            };
            self.shortcut_command(Shortcut::character(digit, true, false), focus)
        })?;
        self.dock.usage_key(command)
    }

    pub(crate) fn page_character(&self, ch: char, focus: Option<Key>) -> Option<Action> {
        let ctx = self.binding_context(focus, false);
        let command = self.keybindings.map.unmodified(ch, &ctx)?;
        if !cfg!(target_os = "macos") {
            return self.page_command(command, focus, &ctx);
        }
        if ctx.terminal_focus
            || ctx.preview_focus
            || ctx.model_picker_open
            || self.picker.is_some()
            || self.menu.is_some()
            || self.dock.open()
            || self.panel.choosing_editor()
            || self.snooze.open()
            || self.details_modal()
            || self
                .dictation()
                .is_some_and(crate::chat::Dictation::visible)
        {
            return None;
        }
        self.bound_action(command, focus, &ctx)
    }

    pub(crate) fn page_command(
        &self,
        command: &str,
        focus: Option<Key>,
        ctx: &KeyContext,
    ) -> Option<Action> {
        if ctx.calendar_page_open {
            if let Some(action) = Self::calendar_key(command) {
                return Some(action);
            }
        }
        let page = self.dock.page;
        let cmd = match command {
            "view.inbox" if self.inbox_available() && page != Page::Inbox => {
                Command::Open(Page::Inbox)
            }
            "view.knowledge" if self.dock.library.available() && page != Page::Knowledge => {
                Command::Open(Page::Knowledge)
            }
            "navigation.back" if !ctx.terminal_focus && self.dock.history.can_back() => {
                Command::History(true)
            }
            "navigation.forward" if !ctx.terminal_focus && self.dock.history.can_forward() => {
                Command::History(false)
            }
            "task.new" if page == Page::Tasks && !ctx.editable_focus => Command::NewTask,
            "composer.focus" if page == Page::Chat && !ctx.editable_focus => Command::Composer,
            "thread.continueInWorkbench" if self.can_continue_workbench() => {
                Command::Workbench(focus.unwrap_or("draft"))
            }
            "agents.stopAll" if ctx.turn_running || self.can_review_stop() => {
                Command::Stop(self.threads[&self.current].key)
            }
            _ => return None,
        };
        Some(action(Event::Dispatch(cmd)))
    }

    pub(crate) fn visit_page(&mut self) {
        self.dock.history.visit(self.dock.page.history_key());
    }

    pub(crate) fn record_page_change(&mut self, previous: Page, cx: &mut Context<Action>) {
        if previous != self.dock.page {
            self.visit_page();
            cx.cancel(crew::STOP_REVIEW);
            if previous == Page::Automations {
                self.dock.automations.leave_conversation(cx);
            }
            #[cfg(target_os = "macos")]
            if previous == Page::Crew {
                self.dock.crew.reset_computer(cx);
            }
        }
    }

    fn step_history(&mut self, back: bool, cx: &mut Context<Action>) {
        let mut routes = self.destinations();
        let history = &mut self.dock.history;
        let Some(name) = (if back {
            history.back()
        } else {
            history.forward()
        }) else {
            return;
        };
        if let Some((_, _, page)) = routes.find(|(_, label, _)| *label == name) {
            self.open_destination(page, cx);
        } else if back {
            history.forward();
        } else {
            history.back();
        }
    }

    pub(super) fn dispatch_command(&mut self, command: Command, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        match command {
            Command::Open(page) => self.open_destination(page, cx),
            Command::History(back) => self.step_history(back, cx),
            Command::Composer => cx.focus("draft"),
            Command::NewTask => self.open_task_create(cx),
            Command::Workbench(restore) => self.review_workbench(restore, cx),
            Command::Stop(owner) if owner == self.threads[&self.current].key => {
                if self.live.as_ref().is_some_and(|live| live.working(owner)) {
                    cx.emit(Action::Composer(crate::chat::ComposerCommand::Stop));
                }
                self.review_crew_stop(owner, cx);
            }
            Command::Stop(_) => {}
        }
    }
}
