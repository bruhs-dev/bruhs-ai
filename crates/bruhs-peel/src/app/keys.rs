use super::*;
impl Sidebar {
    pub(crate) fn bound_action(
        &self,
        command: &str,
        focus: Option<Key>,
        ctx: &KeyContext,
    ) -> Option<Action> {
        if let Some(action) = self.workspace_focus_key(command, focus) {
            return Some(action);
        }
        if let Some(action) = self.page_command(command, focus, ctx) {
            return Some(action);
        }
        if self.dock.page.away()
            && !matches!(
                command,
                "command.palette"
                    | "search.open"
                    | "thread.import"
                    | "capture.open"
                    | "calendar.planDay"
                    | "chat.new"
                    | "sidebar.toggle"
                    | "settings.open"
                    | "thread.previous"
                    | "thread.next"
            )
            && !(self.dock.page == dock::Page::Terminal && command == "terminal.toggle")
            && !command.starts_with("thread.jump.")
        {
            return None;
        }
        match command {
            "mention.file"
                if self.live.is_some() && !self.prompts.is_open() && self.slash.dialog_closed() =>
            {
                Some(Action::Mention(chat::mentions::Event::Start))
            }
            "search.open" => Some(Action::Dock(dock::Event::OpenSearch)),
            "thread.import" if self.can_import_thread() => Some(self.import_thread(focus)),
            "capture.open" if self.can_capture() => Some(self.capture_shortcut(focus)),
            "calendar.planDay" => Some(Action::Dock(dock::Event::PlanDay)),
            "settings.open" => Some(Action::Dock(dock::Event::Settings(
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "command.palette" => Some(Action::Navigate(navigation::Event::Open(
                navigation::Page::Commands,
                focus.unwrap_or(self.dock.page.focus()),
            ))),
            "snapshot.capture"
                if self
                    .live
                    .as_ref()
                    .and_then(|live| live.store.as_ref())
                    .is_some_and(chat::FileStore::can_capture) =>
            {
                Some(Action::Files(chat::FileEvent::Capture))
            }
            "draft.stash" if ctx.composer_focus => Some(Action::Prompt(prompts::Command::Stash)),
            "model.picker" => Some(model_picker::open(false)),
            "workspace.menu" | "worktree.previous" => self.placement_shortcut(command),
            "branch.menu" => self.branch_shortcut(),
            "project.openInEditor" => self.folder_editor_shortcut(focus),
            "effort.menu" => self.effort_shortcut(focus),
            "thread.undo" if self.undo_shelf.is_some() => Some(Action::UndoShelf),
            "thread.pin" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Pin,
            )),
            "thread.settle" => Some(Action::Shelf(
                self.threads[&self.current].key,
                shelf::Change::Settle,
            )),
            "thread.copyLink" | "thread.copyResumeCommand" | "thread.copyMarkdown" => {
                self.thread_copy_shortcut(command)
            }
            "pull.copyLink" | "pull.copyNumber" if self.panel.available() => {
                Some(Action::Panel(panel::Event::CopyPull {
                    link: command == "pull.copyLink",
                }))
            }
            "rightPanel.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(None)))
            }
            "rightPanel.close" if self.panel.open => Some(Action::Panel(panel::Event::Close)),
            "chat.find" => self
                .panel
                .find_action(focus)
                .or_else(|| self.thread_find_action(focus)),
            "preview.toggle" if self.panel.available() => Some(Action::Panel(
                panel::Event::Toggle(Some(panel::Tool::Preview)),
            )),
            "diff.toggle" if self.panel.available() => {
                Some(Action::Panel(panel::Event::Toggle(Some(panel::Tool::Diff))))
            }
            "tasks.toggle" if self.panel.available() => Some(Action::Panel(panel::Event::Toggle(
                Some(panel::Tool::Tasks),
            ))),
            "terminal.toggle" if self.terminal.available() => {
                Some(Action::Terminal(terminal::Event::Toggle))
            }
            "sidebar.toggle" => Some(Action::ToggleSidebar),
            "chat.new" => Some(Action::NewThread {
                inherit_project: true,
            }),
            "thread.previous" => Some(Action::Step(-1)),
            "thread.next" => Some(Action::Step(1)),
            command => {
                let [digit @ b'1'..=b'9'] = command.strip_prefix("thread.jump.")?.as_bytes() else {
                    return None;
                };
                let row = self.thread_rows().nth(usize::from(digit - b'1'))?;
                Some(Action::Open(row.id))
            }
        }
    }
}
