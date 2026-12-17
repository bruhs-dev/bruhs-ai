//! Prompts are scoped to the paired computer. Saving is independent of sending.
use super::*;
use bruhs_models::mobile::{MobileScope, RESPONSE_BYTES};

type Save = Arc<dyn Fn(&[String], &[String]) -> Result<(), paired::Failure> + Send + Sync>;

#[derive(Clone)]
pub struct Saved {
    values: Vec<String>,
    save: Save,
}

impl Saved {
    pub fn new(values: Vec<String>, save: Save) -> Self {
        Self { values, save }
    }
}

#[derive(Clone, Copy)]
pub enum Edit {
    Options,
    Saved,
    Save,
    Remove,
    Select(u64),
    Close,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Panel {
    #[default]
    Closed,
    Options,
    Insert,
    Remove,
}

#[derive(Default)]
pub(super) struct Prompts {
    panel: Panel,
    error: Option<&'static str>,
}

impl Inbox {
    fn prompt_draft(&self) -> Option<&str> {
        let id = &self.opened()?.id;
        let drafts = self.pages.connection.as_ref()?.drafts.as_ref()?;
        Some(drafts.values.get(id).map_or("", String::as_str))
    }

    pub(super) fn prompts_view(&self) -> Option<View<Action>> {
        let panel = self.prompts.panel;
        if panel == Panel::Closed {
            return None;
        }
        let saved = self.pages.connection.as_ref()?.saved.as_ref()?;
        let draft = self.prompt_draft()?.trim();
        let mut items =
            vec![button("close-panel", "Close panel", Action::Prompts(Edit::Close)).height(44)];
        if panel == Panel::Options {
            items.push(heading("panel-title", "Thread options"));
            items.push(button("project-only", "Project threads", Action::OnlyProject).height(44));
            if self.phone_layout() {
                items.push(
                    button("refresh", "Refresh", Action::Refresh)
                        .height(44)
                        .enabled(!self.reading),
                );
                items.push(
                    button(
                        "disconnect",
                        "Disconnect",
                        Action::Connection(paired::Event::Disconnect),
                    )
                    .height(44),
                );
            }
            if self.offers_terminal() {
                items.push(self.terminal_button());
            }
            items.push(
                button(
                    "saved-prompts",
                    "Saved prompts",
                    Action::Prompts(Edit::Saved),
                )
                .height(44),
            );
        } else {
            items.push(heading("panel-title", "Saved prompts").height(44));
            if saved.values.is_empty() {
                items.push(label(
                    "empty-prompts",
                    "Save a draft to reuse it in chats on this computer.",
                ));
            } else {
                let removing = panel == Panel::Remove;
                let verb = if removing { "Remove" } else { "Insert" };
                let rows = Rows::new((0u64..).zip(&saved.values).map(|(id, item)| {
                    let snippet: String = item.chars().take(80).collect();
                    Item::new(id, format!("{verb} {snippet}"))
                }))
                .expect("unique prompt indices");
                items.push(list_box("prompt-list", "Prompts", rows, |key| {
                    Action::Prompts(Edit::Select(key))
                }));
                items.push(
                    button(
                        "remove-saved",
                        if removing {
                            "Cancel removal"
                        } else {
                            "Remove saved prompt"
                        },
                        Action::Prompts(if removing { Edit::Saved } else { Edit::Remove }),
                    )
                    .height(44),
                );
            }
            let present = saved.values.iter().any(|s| s == draft);
            items.push(
                button(
                    "save-draft",
                    if present {
                        "Draft saved"
                    } else {
                        "Save current draft"
                    },
                    Action::Prompts(Edit::Save),
                )
                .height(44)
                .enabled(!present && !draft.is_empty()),
            );
        }
        if let Some(error) = self.prompts.error {
            items.push(label("prompt-error", error).height(60));
        }
        Some(column(items).padding(16))
    }

    pub(super) fn prompts_edit(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if self.commands.busy() || !self.pages.allowed(MobileScope::Prompt) {
            return;
        }
        if matches!(edit, Edit::Options) {
            self.stop_media(cx);
        }
        self.prompts.error = None;
        let Some(draft) = self.prompt_draft().map(str::to_owned) else {
            return;
        };
        let Some(saved) = self
            .pages
            .connection
            .as_mut()
            .and_then(|c| c.saved.as_mut())
        else {
            return;
        };
        let next = match edit {
            Edit::Options => {
                self.commands.cancel_loading(cx);
                self.prompts.panel = Panel::Options;
                return;
            }
            Edit::Saved => {
                self.prompts.panel = Panel::Insert;
                return;
            }
            Edit::Remove => {
                self.prompts.panel = Panel::Remove;
                return;
            }
            Edit::Close => {
                self.prompts.panel = Panel::Closed;
                return;
            }
            Edit::Save => {
                let text = draft.trim();
                if text.is_empty() || saved.values.iter().any(|s| s == text) {
                    return;
                }
                let mut next = saved.values.clone();
                next.insert(0, text.to_owned());
                next
            }
            Edit::Select(key) => {
                let Ok(index) = usize::try_from(key) else {
                    return;
                };
                let Some(text) = saved.values.get(index) else {
                    return;
                };
                if self.prompts.panel == Panel::Insert {
                    let separator = if draft.is_empty() { "" } else { "\n\n" };
                    let combined = format!("{draft}{separator}{text}");
                    if combined.len() > RESPONSE_BYTES {
                        self.prompts.error = Some("This would exceed the 32 KiB prompt limit.");
                        return;
                    }
                    self.prompts.panel = Panel::Closed;
                    cx.emit(Action::Draft(combined));
                    cx.focus("message");
                    return;
                }
                if self.prompts.panel != Panel::Remove {
                    return;
                }
                let mut next = saved.values.clone();
                next.remove(index);
                next
            }
        };
        match (saved.save)(&saved.values, &next) {
            Ok(()) => {
                saved.values = next;
                self.prompts.panel = Panel::Insert;
            }
            Err(paired::Failure::Access) => cx.emit(Action::Connection(paired::Event::Failed(
                paired::Failure::Access,
            ))),
            Err(_) => self.prompts.error = Some("Couldn’t update saved prompts."),
        }
    }
}
