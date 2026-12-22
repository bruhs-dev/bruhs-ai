use super::{Action, Context, Conversation, Live, Sidebar, Thread};
use crate::{appearance, dock, model_picker};
use bruhs_models::logic::commands::{SlashCommand, SLASH_COMMANDS};
use peel::{button, column, label, row, ControlStyle, Dialog, Key, Rect, View};

#[derive(Default)]
pub(crate) struct State {
    menu: Option<Menu>,
    dialog: Option<Popup>,
}

impl State {
    pub(crate) fn dialog_closed(&self) -> bool {
        self.dialog.is_none()
    }
}

struct Popup {
    owner: u64,
    command: Command,
    generation: u64,
    draft: String,
}

struct Menu {
    owner: u64,
    draft: String,
    items: Vec<(Command, &'static SlashCommand)>,
    selected: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Clear,
    Help,
    Model,
    Settings,
    Role,
}

impl Command {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "/clear" => Some(Self::Clear),
            "/help" => Some(Self::Help),
            "/model" => Some(Self::Model),
            "/settings" => Some(Self::Settings),
            "/role" => Some(Self::Role),
            _ => None,
        }
    }

    fn icon(self) -> &'static [u8] {
        use bruhs_ui::icons;
        let path = match self {
            Self::Clear => icons::ROTATE_CCW,
            Self::Help => icons::HELP_CIRCLE,
            Self::Model => icons::BRAIN,
            Self::Settings => icons::SETTINGS,
            Self::Role => icons::USERS,
        };
        appearance::icon(path, "").bytes
    }

    fn key(self) -> Key {
        match self {
            Self::Clear => "slash-clear",
            Self::Help => "slash-help",
            Self::Model => "slash-model",
            Self::Settings => "slash-settings",
            Self::Role => "slash-role",
        }
    }
}

fn commands() -> impl Iterator<Item = (Command, &'static SlashCommand)> {
    SLASH_COMMANDS
        .iter()
        .filter_map(|item| Some((Command::parse(item.name)?, item)))
}

fn exact(text: &str) -> Option<Command> {
    let text = text.trim();
    if !text.starts_with('/') {
        return None;
    }
    commands()
        .find(|(_, item)| text.eq_ignore_ascii_case(item.name))
        .map(|(cmd, _)| cmd)
}

#[derive(Clone)]
pub(crate) enum Event {
    Step(bool),
    Dismiss,
    Pick(u64, Command),
    Close,
    Confirm(u64),
}

fn action(event: Event) -> Action {
    Action::Slash(event)
}

impl Live {
    fn command_block(&self, thread: &Thread, command: Command) -> Option<&'static str> {
        if !thread.chips.is_empty()
            || self
                .conversations
                .get(&thread.key)
                .is_some_and(Conversation::editing)
        {
            return Some("Finish editing before using a command.");
        }
        match command {
            Command::Clear if !self.phone_model_idle(thread.key) => {
                Some("Finish the reply and empty the queue before clearing this chat.")
            }
            Command::Model if self.missing_project(thread) => {
                Some("Choose a project folder before changing models.")
            }
            _ => None,
        }
    }

    pub(super) fn command_notice(&self, thread: &Thread) -> Option<&'static str> {
        let command = exact(&thread.draft)
            .or_else(|| super::roles::drafts_role_command(thread).then_some(Command::Role))?;
        self.command_block(thread, command)
    }
}

impl Sidebar {
    pub(crate) fn local_button(&self, height: u16) -> Option<(View<Action>, u16)> {
        let thread = &self.threads[&self.current];
        let command = self.selected_command()?;
        let enabled = self.live.as_ref()?.command_block(thread, command).is_none();
        Some(super::send_button::text_button(
            "Run",
            "Run command",
            height,
            enabled,
            56,
        ))
    }

    pub(crate) fn slash_edited(&mut self) {
        let thread = &self.threads[&self.current];
        self.slash.menu = None;
        let Some(live) = &self.live else { return };
        let draft = &thread.draft;
        let Some(query) = draft.strip_prefix('/') else {
            return;
        };
        if !commands().any(|(_, item)| item.name.len() >= draft.len()) {
            return;
        }
        let query = query.to_ascii_lowercase();
        let items: Vec<_> = commands()
            .filter(|(cmd, item)| {
                item.name[1..].contains(&query) && live.command_block(thread, *cmd).is_none()
            })
            .collect();
        if !items.is_empty() {
            self.slash.menu = Some(Menu {
                owner: thread.key,
                draft: draft.clone(),
                items,
                selected: 0,
            });
        }
    }

    pub(crate) fn slash_open(&self) -> bool {
        self.slash_menu().is_some()
    }

    fn slash_menu(&self) -> Option<&Menu> {
        let menu = self.slash.menu.as_ref()?;
        let thread = &self.threads[&self.current];
        (menu.owner == thread.key && menu.draft == thread.draft && !self.prompts.is_open())
            .then_some(menu)
    }

    fn selected_command(&self) -> Option<Command> {
        self.slash_menu()
            .map(|menu| menu.items[menu.selected].0)
            .or_else(|| exact(&self.threads[&self.current].draft))
    }

    pub(crate) fn slash_cancel(&self, key: Key) -> Option<Action> {
        (key == "draft" && self.slash_menu().is_some()).then_some(action(Event::Dismiss))
    }

    pub(crate) fn slash_input(&self, input: View<Action>) -> View<Action> {
        if self.slash_menu().is_none() {
            return input;
        }
        input.on_arrows(action(Event::Step(false)), action(Event::Step(true)))
    }

    pub(crate) fn with_suggestions(
        &self,
        draft: View<Action>,
        height: u16,
        compact: bool,
    ) -> (View<Action>, u16) {
        let Some(menu) = self.slash_menu() else {
            return (draft, 0);
        };
        let theme = appearance::theme();
        let row_height = if compact { 38 } else { 30 };
        let items: Vec<_> = menu
            .items
            .iter()
            .copied()
            .enumerate()
            .map(|(i, (cmd, item))| {
                let selected = i == menu.selected;
                let name = if compact {
                    format!("{}  {}", item.name, item.description)
                } else {
                    format!("{:<12}{}", item.name, item.description)
                };
                let fill = if selected {
                    theme.selection
                } else {
                    theme.surface
                };
                button(cmd.key(), &name, action(Event::Pick(menu.owner, cmd)))
                    .control_style(ControlStyle {
                        leading: true,
                        svg: Some(cmd.icon()),
                        svg_size: Some(14),
                        svg_spacing: 8,
                        text_padding: Some((10, 0)),
                        text: if selected {
                            peel::TextStyle {
                                foreground: theme.heading.foreground,
                                ..appearance::small_action()
                            }
                        } else {
                            appearance::small_label()
                        },
                        accessibility_label: Some(if selected {
                            format!("{name}, selected")
                        } else {
                            name
                        }),
                        ..Default::default()
                    })
                    .height(row_height)
                    .background(fill)
                    .corner_radius(7)
            })
            .collect();
        let menu_height = 12 + row_height * u16::try_from(items.len()).expect("built-in commands");
        let suggestions = column(items)
            .gap(0)
            .padding(6)
            .height(menu_height)
            .background(theme.surface)
            .corner_radius(12);
        (
            column([suggestions, draft])
                .gap(6)
                .height(menu_height + 6 + height),
            menu_height + 6,
        )
    }

    pub(super) fn submit_local(&mut self, cx: &mut Context<Action>) -> bool {
        let Some(command) = self.selected_command() else {
            return false;
        };
        self.run_local(command, cx);
        true
    }

    fn run_local(&mut self, command: Command, cx: &mut Context<Action>) {
        let thread = self.threads.get_mut(&self.current).expect("active chat");
        let Some(live) = &self.live else { return };
        if live.command_block(thread, command).is_some() {
            return;
        }
        self.slash.menu = None;
        if command != Command::Clear {
            thread.draft.clear();
        }
        match command {
            Command::Model => cx.emit(model_picker::open(false)),
            Command::Settings => cx.emit(Action::Dock(dock::Event::Settings("draft"))),
            Command::Role => self.apply_role("", cx),
            Command::Clear | Command::Help => {
                self.slash.dialog = Some(Popup {
                    owner: thread.key,
                    command,
                    generation: live
                        .conversations
                        .get(&thread.key)
                        .map_or(0, |state| state.generation),
                    draft: thread.draft.clone(),
                });
                cx.focus("slash-close");
            }
        }
    }

    pub(crate) fn slash_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Step(down) => {
                if let Some(menu) = self.slash.menu.as_mut() {
                    let count = menu.items.len();
                    menu.selected = (menu.selected + if down { 1 } else { count - 1 }) % count;
                }
            }
            Event::Dismiss => self.slash.menu = None,
            Event::Pick(key, command) => {
                if self.slash_menu().is_some_and(|menu| {
                    menu.owner == key && menu.items.iter().any(|(cmd, _)| *cmd == command)
                }) {
                    self.run_local(command, cx);
                }
            }
            Event::Close => {
                self.slash.dialog = None;
                cx.focus("draft");
            }
            Event::Confirm(key) => {
                let Some(popup) = self
                    .slash
                    .dialog
                    .take_if(|popup| popup.owner == key && popup.command == Command::Clear)
                else {
                    return;
                };
                cx.focus("draft");
                let thread = self.threads.get_mut(&self.current).expect("active chat");
                let Some(live) = &mut self.live else { return };
                if thread.key != key
                    || thread.draft != popup.draft
                    || live.command_block(thread, Command::Clear).is_some()
                    || live
                        .conversations
                        .get(&key)
                        .map_or(0, |state| state.generation)
                        != popup.generation
                {
                    return;
                }
                let state = live.conversations.entry(key).or_default();
                *state = Conversation {
                    generation: state.generation,
                    import_history: true,
                    ..Default::default()
                };
                thread.reply.clear();
                thread.draft.clear();
                self.retry_diff(cx);
                self.refresh_shelves();
            }
        }
    }

    pub(crate) fn slash_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let popup = self.slash.dialog.as_ref()?;
        let owner = popup.owner;
        let command = popup.command;
        let theme = appearance::theme();
        let close = action(Event::Close);
        let clear = command == Command::Clear;
        let mut rows = vec![label(
            "slash-title",
            if clear {
                "Clear conversation?"
            } else {
                "Chat commands"
            },
        )
        .control_style(ControlStyle {
            text: theme.heading,
            ..Default::default()
        })
        .height(24)];
        if clear {
            rows.push(label("slash-warning", "Remove this chat’s messages and start with fresh context. This can’t be undone.")
                .control_style(ControlStyle {text:theme.body, wrap_label:true, ..Default::default()}).height(66));
            rows.push(
                row([
                    button("slash-close", "Cancel", close.clone()),
                    appearance::destructive(
                        "slash-confirm",
                        "Clear chat",
                        action(Event::Confirm(owner)),
                    ),
                ])
                .height(36),
            );
        } else {
            rows.extend(commands().map(|(cmd, item)| {
                label(cmd.key(), format!("{:<12}{}", item.name, item.description)).height(24)
            }));
            rows.push(
                label(
                    "slash-hint",
                    "Use ↑ and ↓ to choose, Return to run, or Esc to dismiss.",
                )
                .control_style(ControlStyle {
                    text: theme.body,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(44),
            );
            rows.push(button("slash-close", "Close", close.clone()).height(34));
        }
        let width = (bounds.width - 16.).clamp(0., 420.);
        let height = (bounds.height - 16.).clamp(0., if clear { 174. } else { 278. });
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(rows)
                .gap(8)
                .padding(16)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: close,
        })
    }
}
