//! Prompts are scoped to the paired computer. Saving is independent of sending.
use super::*;
use bruhs_models::mobile::{MobileScope, RESPONSE_BYTES};
use phone::display;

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

    fn rows(&self, removing: bool) -> Rows {
        let verb = if removing { "Remove" } else { "Insert" };
        Rows::new((0u64..).zip(&self.values).map(|(id, item)| {
            let snippet: String = item.chars().take(80).collect();
            Item::new(id, format!("{verb} {snippet}"))
        }))
        .expect("unique prompt indices")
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

    pub(super) fn options_open(&self) -> bool {
        self.prompts.panel == Panel::Options
    }

    pub(super) fn prompts_view(&self, bounds: Rect) -> Option<View<Action>> {
        let panel = self.prompts.panel;
        if panel == Panel::Closed {
            return None;
        }
        if !self.pages.allowed(MobileScope::Prompt) {
            return None;
        }
        let saved = self.pages.connection.as_ref()?.saved.as_ref();
        let draft = self.prompt_draft()?.trim();
        if self.phone_layout() {
            return self.phone_panel(bounds, saved, draft);
        }
        let mut items =
            vec![button("close-panel", "Close panel", Action::Prompts(Edit::Close)).height(44)];
        if panel == Panel::Options {
            items.push(heading("panel-title", "Thread options"));
            items.push(button("project-only", "Project threads", Action::OnlyProject).height(44));
            if self.offers_terminal() {
                items.push(self.terminal_button());
            }
            if saved.is_some() {
                items.push(
                    button(
                        "saved-prompts",
                        "Saved prompts",
                        Action::Prompts(Edit::Saved),
                    )
                    .height(44),
                );
            }
        } else {
            let saved = saved?;
            items.push(heading("panel-title", "Saved prompts").height(44));
            if saved.values.is_empty() {
                items.push(label(
                    "empty-prompts",
                    "Save a draft to reuse it in chats on this computer.",
                ));
            } else {
                let removing = panel == Panel::Remove;
                let rows = saved.rows(removing);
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
        self.prompts.error = None;
        let Some(draft) = self.prompt_draft() else {
            return;
        };
        if matches!(edit, Edit::Close) || (matches!(edit, Edit::Options) && self.options_open()) {
            self.prompts.panel = Panel::Closed;
            cx.focus("thread-options");
            return;
        }
        if matches!(edit, Edit::Options) {
            self.stop_media(cx);
            self.commands.cancel_loading(cx);
            self.prompts.panel = Panel::Options;
            cx.focus("close-panel");
            return;
        }
        let draft = draft.to_owned();
        let Some(saved) = self
            .pages
            .connection
            .as_mut()
            .and_then(|c| c.saved.as_mut())
        else {
            return;
        };
        let next = match edit {
            Edit::Options | Edit::Close => return,
            Edit::Saved => {
                self.prompts.panel = Panel::Insert;
                return;
            }
            Edit::Remove => {
                self.prompts.panel = Panel::Remove;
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

impl Inbox {
    fn phone_panel(
        &self,
        bounds: Rect,
        saved: Option<&Saved>,
        draft: &str,
    ) -> Option<View<Action>> {
        let theme = crate::appearance::theme_for(self.mode);
        let ink = theme.heading.foreground.unwrap_or(theme.window);
        let text = TextStyle {
            size: display(14),
            ..theme.body
        };
        let height = (text.size * 2).max(44);
        let room = (bounds.width.min(760.) - 42.).max(1.);
        let title = if self.options_open() {
            "Thread options"
        } else {
            "Saved prompts"
        };
        let mut items = Vec::new();
        let action = |key, title: &str, edit, active: bool| {
            let mut style = crate::appearance::outline(&theme, theme.surface);
            style.text = text;
            if !active {
                style.text.foreground = Some(crate::appearance::overlay(theme.surface, ink, 55));
            }
            style.wrap_label = true;
            let h = conversation::review_lines(title, room - 20., text.size, 4) * display(20) + 10;
            button(key, title, Action::Prompts(edit))
                .height(h.max(height))
                .enabled(active)
                .control_style(style)
        };
        if self.options_open() {
            let menu = |key, title: &str, image, edit| {
                let h =
                    conversation::review_lines(title, room - 40., text.size, 4) * display(20) + 10;
                button(key, title, edit)
                    .height(h.max(height))
                    .control_style(ControlStyle {
                        text,
                        image: Some(image),
                        svg_spacing: 8,
                        leading: true,
                        wrap_label: true,
                        ..Default::default()
                    })
            };
            if saved.is_some() {
                items.push(menu(
                    "saved-prompts",
                    "Saved prompts",
                    asset!("bookmark"),
                    Action::Prompts(Edit::Saved),
                ));
            }
            if self.offers_terminal() {
                items.push(menu(
                    "view-terminal",
                    "View active terminal",
                    asset!("square-terminal"),
                    Action::Terminal(pages::terminal::Edit::Open),
                ));
            }
            let mut tools = vec![self.icon_action(
                "project-only",
                "Project threads",
                asset!("folder"),
                Action::OnlyProject,
            )];
            if self.pages.connection.as_ref()?.device_inputs.is_some() {
                tools.push(
                    self.icon_action("refresh", "Refresh", asset!("refresh-cw"), Action::Refresh)
                        .enabled(!self.reading),
                );
            }
            tools.push(spacer());
            tools.push(
                button(
                    "disconnect",
                    "Disconnect",
                    Action::Connection(paired::Event::Disconnect),
                )
                .height(height)
                .width(crate::appearance::small_action_width("Disconnect", phone::scaled(13)) + 12)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: phone::scaled(13),
                        ..theme.secondary
                    },
                    ..Default::default()
                }),
            );
            items.push(row(tools).gap(4).height(height).center_items());
        } else {
            let saved = saved?;
            if saved.values.is_empty() {
                let empty = "Save a draft to reuse it in chats on this computer.";
                let lines = conversation::review_lines(empty, room, text.size, 8);
                items.push(
                    label("empty-prompts", empty)
                        .height(lines * display(20))
                        .control_style(ControlStyle {
                            text,
                            ..Default::default()
                        }),
                );
            } else {
                let removing = self.prompts.panel == Panel::Remove;
                let rows = saved
                    .rows(removing)
                    .with_cells(height, move |item, _| {
                        let snippet = item.label.strip_prefix("Insert ").unwrap_or(&item.label);
                        row([label("prompt", snippet)
                            .height(height)
                            .control_style(ControlStyle {
                                text,
                                cell_lines: Some(1),
                                ..Default::default()
                            })])
                        .padding_xy(8, 0)
                        .background(theme.surface)
                    })
                    .with_full_width_cells()
                    .with_dynamic_type_limit(100);
                let count = u16::try_from(saved.values.len().min(4)).expect("bounded prompts");
                items.push(
                    list_box("prompt-list", "Prompts", rows, |key| {
                        Action::Prompts(Edit::Select(key))
                    })
                    .height(height * count)
                    .without_default_selection(),
                );
                items.push(action(
                    "remove-saved",
                    if removing {
                        "Cancel removal"
                    } else {
                        "Remove saved prompt"
                    },
                    if removing { Edit::Saved } else { Edit::Remove },
                    true,
                ));
            }
            let present = saved.values.iter().any(|value| value == draft);
            items.push(action(
                "save-draft",
                if present {
                    "Draft saved"
                } else {
                    "Save current draft"
                },
                Edit::Save,
                !present && !draft.is_empty(),
            ));
        }
        if let Some(error) = self.prompts.error {
            let lines = conversation::review_lines(error, room, text.size, 8);
            items.push(
                label("prompt-error", error)
                    .height(lines * display(20))
                    .control_style(ControlStyle {
                        text,
                        ..Default::default()
                    }),
            );
        }
        Some(self.phone_tray(bounds, title, Action::Prompts(Edit::Close), items))
    }

    pub(super) fn phone_tray(
        &self,
        bounds: Rect,
        title: &'static str,
        close: Action,
        mut items: Vec<View<Action>>,
    ) -> View<Action> {
        let (heading_key, close_key, panel_key) = match close {
            Action::Command(_) => ("models-heading", "close-models", "model-panel"),
            _ => ("panel-title", "close-panel", "prompt-panel"),
        };
        let theme = crate::appearance::theme_for(self.mode);
        let ink = theme.heading.foreground.unwrap_or(theme.window);
        let room = (bounds.width.min(760.) - 42.).max(1.);
        let h =
            (conversation::review_lines(title, room - 48., display(14), 3) * display(20)).max(44);
        items.insert(
            0,
            row([
                heading(heading_key, title)
                    .height(h)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: display(14),
                            ..theme.heading
                        },
                        ..Default::default()
                    }),
                self.icon_action(close_key, "Close panel", asset!("x"), close),
            ])
            .gap(4)
            .height(h)
            .center_items(),
        );
        let content = column(items)
            .gap(4)
            .padding(8)
            .background(theme.surface)
            .corner_radius(13);
        let panel = column([content])
            .padding(1)
            .corner_radius(14)
            .background(crate::appearance::overlay(theme.surface, ink, 8));
        column([panel])
            .padding_xy(12, 4)
            .scroll_y_fit(panel_key)
            .scroll_label(title)
    }
}
