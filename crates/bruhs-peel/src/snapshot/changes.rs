use super::{History, Role, StoredMessage};
use crate::{appearance, panel::Event, Action};
use bruhs_ui::diff::{changed_file_count, changed_files, turn_label, ChangedFile, FILE_PREVIEW};
use peel::{TextAction, TextBuffer};
use std::{cell::OnceCell, rc::Rc, sync::Arc};

pub(super) type Links = Rc<[TextAction<Action>]>;

pub(super) fn retain_review_links(
    previous: &[TextAction<Action>],
    next: &mut [TextAction<Action>],
) {
    fn target(link: &TextAction<Action>) -> Option<(u64, usize, &str)> {
        match link.action {
            Action::Panel(Event::OpenDiff(thread, message)) => Some((thread, message, &link.name)),
            _ => None,
        }
    }

    let old = previous.iter().filter(|link| target(link).is_some());
    let new = next.iter_mut().filter(|link| target(link).is_some());
    for (before, after) in old.zip(new) {
        if target(before) == target(after) {
            let mut retained = before.clone();
            retained.utf16 = after.utf16.clone();
            *after = retained;
        }
    }
}

pub(crate) struct Change {
    pub message: usize,
    prompt: Option<usize>,
    pub label: String,
    pub files: usize,
    summary: OnceCell<Vec<ChangedFile>>,
}

impl History {
    pub(crate) fn record_branch(&mut self, branch: &str) {
        if self.branch.as_deref() != Some(branch) {
            self.branch = Some(Arc::from(branch));
        }
    }

    pub(crate) fn changes(&self) -> &[Change] {
        self.changes.get_or_init(|| {
            let mut turns = Vec::new();
            let mut user = None;
            for (message, item) in self.messages.iter().enumerate() {
                match Role::parse_lossy(&item.role) {
                    Role::User => user = Some(message),
                    Role::Tool => {}
                    Role::Assistant => {
                        let files = changed_file_count(&item.tool_calls, self.root.as_deref());
                        if files != 0 {
                            let prompt = user.take();
                            turns.push(Change {
                                summary: OnceCell::new(),
                                message,
                                prompt,
                                label: turn_label(prompt.map_or("", |i| &self.messages[i].content)),
                                files,
                            });
                        }
                    }
                }
            }
            turns
        })
    }

    pub(crate) fn substantial_change(&self) -> Option<usize> {
        let last = self.messages.last()?;
        if last.streaming || last.stopped || last.error.is_some() || last.tool_calls.is_empty() {
            return None;
        }
        let turn = self.changes().last()?;
        if turn.message + 1 != self.messages.len() {
            return None;
        }
        let substantial = turn.files >= 3
            || turn.files_for(self).iter().fold(0usize, |count, file| {
                count
                    .saturating_add(file.additions)
                    .saturating_add(file.deletions)
            }) >= 50;
        substantial.then_some(turn.message)
    }

    pub(crate) fn change_prompt(&self, turn: &Change) -> &str {
        turn.prompt.map_or("", |i| &self.messages[i].content)
    }

    pub(crate) fn change_source(&self, index: usize) -> Arc<StoredMessage> {
        self.messages[index].data.clone()
    }

    pub(super) fn refresh_changes(&mut self) {
        let Some(turns) = self.changes.get_mut() else {
            return;
        };
        let [.., prompt, answer] = self.messages.as_slice() else {
            return;
        };
        let message = self.messages.len() - 1;
        if turns.last().is_some_and(|t| t.message == message) {
            turns.pop();
        }
        let files = changed_file_count(&answer.tool_calls, self.root.as_deref());
        if files > 0 {
            turns.push(Change {
                summary: OnceCell::new(),
                message,
                prompt: Some(message - 1),
                label: turn_label(&prompt.content),
                files,
            });
        }
    }
}

impl StoredMessage {
    pub(crate) fn edits(&self) -> &[bruhs_models::logic::transcript::ToolCall] {
        &self.tool_calls
    }
}

#[derive(Clone, Copy)]
pub(crate) enum CardAction {
    Fold,
    More,
}

#[derive(Default)]
pub(super) struct Card {
    open: Option<bool>,
    all: bool,
}

impl History {
    pub(crate) fn actions(&self) -> Rc<[TextAction<Action>]> {
        self.actions.get().cloned().unwrap_or_default()
    }

    pub(crate) fn toggle_card(&mut self, index: usize, action: CardAction) {
        let latest = self
            .messages
            .iter()
            .rposition(|m| Role::parse_lossy(&m.role) == Role::Assistant);
        let Some(message) = self.messages.get_mut(index) else {
            return;
        };
        let card = &mut message.card;
        match action {
            CardAction::Fold => card.open = Some(!card.open.unwrap_or(latest == Some(index))),
            CardAction::More => {
                card.open = Some(true);
                card.all = !card.all;
            }
        }
        self.invalidate();
    }
}

impl Change {
    fn files_for(&self, history: &History) -> &[ChangedFile] {
        self.summary.get_or_init(|| {
            changed_files(
                &history.messages[self.message].tool_calls,
                history.root.as_deref(),
            )
        })
    }

    pub(super) fn append_card(
        &self,
        history: &History,
        owner: u64,
        latest: bool,
        text: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
    ) {
        let message = &history.messages[self.message];
        let card = &message.card;
        let files = self.files_for(history);
        let open = card.open.unwrap_or(latest);
        let title = format!(
            "{} changed file{}",
            self.files,
            if self.files == 1 { "" } else { "s" }
        );
        let action = |kind| Event::Card(owner, self.message, kind);
        let review = || Event::OpenDiff(owner, self.message);
        let link = |text: &TextBuffer, start: usize, name: String, event| {
            TextAction::new(
                start..text.snapshot().utf16_len(),
                name,
                Action::Panel(event),
            )
        };
        let theme = appearance::theme();
        let base = peel::TextStyle {
            background: Some(theme.surface),
            ..appearance::small_label()
        };
        let ink = |rgb| peel::TextStyle {
            foreground: Some(rgb),
            ..base
        };
        let primary = peel::TextStyle {
            foreground: theme.body.foreground,
            ..base
        };
        let counts = |text: &mut TextBuffer, plus: usize, minus: usize| {
            text.push_styled(
                &format!("  +{plus}"),
                ink(appearance::fruit(0x7fcc6e, 0x245521)),
            );
            text.push_styled(&format!(" −{minus}"), ink(appearance::danger_text()));
        };
        text.push("\n\n");
        text.set_paragraph(Some(peel::Paragraph {
            line_height: 28,
            ..Default::default()
        }));
        let start = text.snapshot().utf16_len();
        text.push_styled(if open { "  ⌄  " } else { "  ›  " }, base);
        text.push_styled(&title, primary);
        counts(
            text,
            files.iter().map(|f| f.additions).sum(),
            files.iter().map(|f| f.deletions).sum(),
        );
        actions.push(link(text, start, title, action(CardAction::Fold)));
        text.push_styled("    ", base);
        let at = text.snapshot().utf16_len();
        text.push_styled("Open diff", primary);
        actions.push(link(text, at, "Open diff".into(), review()));
        if open {
            for file in files
                .iter()
                .take(if card.all { files.len() } else { FILE_PREVIEW })
            {
                text.push_styled("\n", base);
                let at = text.snapshot().utf16_len();
                text.push_styled(
                    if file.added { "  A  " } else { "  M  " },
                    ink(if file.added {
                        appearance::fruit(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924)
                    } else {
                        appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707)
                    }),
                );
                let path = file.path.replace(['\r', '\n'], " ");
                let split = path.rfind('/').map_or(0, |i| i + 1);
                text.push_styled(&path[..split], base);
                text.push_styled(&path[split..], primary);
                counts(text, file.additions, file.deletions);
                actions.push(link(text, at, format!("Open diff for {path}"), review()));
            }
            if files.len() > FILE_PREVIEW {
                let label = if card.all {
                    "Show fewer files".into()
                } else {
                    format!("Show {} more", files.len() - FILE_PREVIEW)
                };
                text.push_styled("\n  ", base);
                let at = text.snapshot().utf16_len();
                text.push_styled(&label, primary);
                actions.push(link(text, at, label, action(CardAction::More)));
            }
        }
        text.set_paragraph(None);
    }
}
