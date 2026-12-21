use super::{Action, Command, Context, Event, Key, Sidebar};
use crate::panel::{self, PullTarget};
use bruhs_models::{
    agent::AgentProvider,
    ids::validate_id,
    logic::app_link::{self, PromptRepository, PromptShareContext},
};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Targets {
    owner: u64,
    pull: Option<Arc<PullTarget>>,
    repository: Option<(PromptRepository, String)>,
    resume: Option<String>,
    editor_generation: Option<u64>,
    terminal_generation: Option<u64>,
}

impl Targets {
    pub(super) fn include(&mut self, app: &Sidebar, command: Command) -> bool {
        let thread = &app.threads[&app.current];
        self.owner = thread.key;
        match command {
            Command::ContinueInWorkbench => app.can_continue_workbench(),
            Command::CopyThreadLink => app.can_link_thread(),
            Command::CopyThreadMarkdown => true,
            Command::CopyPromptLink => !thread.draft.trim().is_empty(),
            Command::CopyPromptLinkWithContext => {
                self.repository = app.prompt_repository();
                self.repository.is_some()
            }
            Command::CopyResumeCommand => {
                self.resume = app.resume_command();
                self.resume.is_some()
            }
            Command::CopyPullLink | Command::CopyPullNumber => {
                self.pull = app.visible_pull_target().cloned();
                self.pull.is_some()
            }
            Command::OpenSystemTerminal => {
                self.terminal_generation = app.system_terminal_generation();
                self.terminal_generation.is_some()
            }
            Command::OpenInEditor => {
                self.editor_generation = app.folder_editor_generation();
                self.editor_generation.is_some()
            }
            _ => false,
        }
    }

    pub(super) fn run(
        self,
        app: &mut Sidebar,
        command: Command,
        restore: Key,
        cx: &mut Context<Action>,
    ) {
        cx.focus(restore);
        if app.dock.page.away() || self.owner != app.threads[&app.current].key {
            return;
        }
        match command {
            Command::CopyPullLink | Command::CopyPullNumber => {
                if self
                    .pull
                    .zip(app.visible_pull_target())
                    .is_some_and(|(old, current)| Arc::ptr_eq(&old, current))
                {
                    cx.emit(Action::Panel(panel::Event::CopyPull {
                        link: command == Command::CopyPullLink,
                    }));
                }
            }
            Command::ContinueInWorkbench => app.review_workbench(restore, cx),
            Command::OpenSystemTerminal => {
                if self
                    .terminal_generation
                    .is_some_and(|id| Some(id) == app.system_terminal_generation())
                {
                    app.open_system_terminal(restore, cx);
                }
            }
            Command::OpenInEditor => {
                if self
                    .editor_generation
                    .is_some_and(|id| Some(id) == app.folder_editor_generation())
                {
                    if let Some(action) = app.folder_editor_shortcut(Some(restore)) {
                        cx.emit(action);
                    }
                }
            }
            Command::CopyPromptLinkWithContext if self.repository != app.prompt_repository() => {}
            Command::CopyResumeCommand if self.resume != app.resume_command() => {}
            _ => app.copy_thread(command, cx),
        }
    }
}

impl Sidebar {
    fn can_link_thread(&self) -> bool {
        validate_id(&self.current).is_ok() && self.current.trim() == self.current
    }

    fn prompt_repository(&self) -> Option<(PromptRepository, String)> {
        let thread = &self.threads[&self.current];
        if thread.draft.trim().is_empty() || self.live.as_ref()?.missing_project(thread) {
            return None;
        }
        Some((
            self.folders.prompt_repository(thread)?.clone(),
            thread.model.id.clone(),
        ))
    }

    pub(crate) fn thread_copy_shortcut(&self, command: &str) -> Option<Action> {
        let command = match command {
            "thread.copyLink" => Command::CopyThreadLink,
            "thread.copyResumeCommand" => Command::CopyResumeCommand,
            "thread.copyMarkdown" => Command::CopyThreadMarkdown,
            _ => return None,
        };
        Some(Action::Navigate(Event::Copy(
            self.threads[&self.current].key,
            command,
        )))
    }

    pub(super) fn copy_thread(&mut self, command: Command, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        let (text, success) = match command {
            Command::CopyThreadLink if self.can_link_thread() => (
                Ok(app_link::thread_link(&self.current)),
                "Thread link copied",
            ),
            Command::CopyThreadMarkdown => (
                Ok(thread.reply.thread_markdown(&thread.title)),
                "Thread copied as Markdown",
            ),
            Command::CopyPromptLink => (
                app_link::hosted_prompt_link(&thread.draft),
                "Prompt link copied",
            ),
            Command::CopyPromptLinkWithContext => {
                let Some((repository, model)) = self.prompt_repository() else {
                    return;
                };
                let context = PromptShareContext {
                    repository: &repository,
                    provider: AgentProvider::for_model(&model),
                    model: &model,
                };
                (
                    app_link::hosted_prompt_link_with_context(&thread.draft, context),
                    "Prompt link copied",
                )
            }
            Command::CopyResumeCommand => {
                let Some(text) = self.resume_command() else {
                    return self.chat_feedback("No session to resume", cx);
                };
                (Ok(text), "Resume command copied")
            }
            _ => return,
        };
        match text {
            Ok(text) if cx.copy_text(&text) => self.chat_feedback(success, cx),
            Ok(_) => self.chat_feedback("Couldn’t copy to the clipboard.", cx),
            Err(error) => self.chat_feedback(&error.to_string(), cx),
        }
    }
}
