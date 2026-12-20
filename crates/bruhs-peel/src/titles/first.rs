use super::{Action, Context, Event, Sidebar, GENERAL};
use crate::Thread;
use bruhs_models::logic::{attachments::UploadedFile, sidebar::apply_title_instructions};

impl Thread {
    pub(crate) fn begin_turn(
        &mut self,
        text: String,
        files: Vec<UploadedFile>,
        cx: &mut Context<Action>,
    ) {
        let placeholder = self.title == GENERAL
            || self
                .reply
                .fork()
                .is_some_and(|fork| self.title.strip_suffix(" fork") == Some(fork.title.as_str()));
        if placeholder && self.reply.first_user_prompt().is_none() {
            cx.emit(Action::Title(Event::First(self.key)));
        }
        self.reply.begin(text, files);
    }
}

impl super::TitleRequest {
    /// Derive the offline title from the first user message and the saved title rules.
    pub fn local_title(&self, instructions: &str) -> String {
        let first = self
            .turns
            .iter()
            .find(|turn| turn.from_user)
            .map_or("", |turn| turn.text.as_str());
        local_title(&self.title, first, instructions)
    }
}

fn local_title(current: &str, prompt: &str, instructions: &str) -> String {
    let line = prompt.trim().lines().next().unwrap_or_default().trim();
    let mut chars = line.chars();
    let mut title: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        title.push('…');
    }
    apply_title_instructions(
        if title.is_empty() { current } else { &title },
        instructions,
    )
}

impl Sidebar {
    pub(super) fn name_first_turn(&mut self, key: u64, cx: &mut Context<Action>) {
        let Some(id) = self.ids.get(usize::try_from(key).unwrap_or(usize::MAX)) else {
            return;
        };
        let Some(thread) = self.threads.get(id).filter(|t| t.key == key) else {
            return;
        };
        let Some(first) = thread.reply.first_user_prompt() else {
            return;
        };
        let global = self.titles.instructions.trim();
        let instructions = self
            .titles
            .scoped
            .get(self.project_name(thread))
            .map_or_else(
                || global.to_owned(),
                |local| format!("{global}\n{}", local.trim()),
            );
        let title = local_title(&thread.title, first, &instructions);
        if title != thread.title {
            self.threads.get_mut(id).expect("existing thread").title = title;
            self.schedule_checkpoint(cx, false);
            self.refresh();
        }
    }
}
