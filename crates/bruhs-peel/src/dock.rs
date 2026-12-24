use super::{appearance, details::ChatWidth, icons, Action, Sidebar};
use peel::{
    button, column, heading, label, list_box, row, spacer, Context, ControlStyle, Dialog, Item,
    Key, Rect, Rows, View,
};
mod agenda;
mod keys;
use keys::Keys;
mod apps;
pub(crate) mod automations;
pub(crate) mod boards;
mod capture;
mod crew;
mod dispatch;
pub(crate) mod inbox;
pub(crate) mod library;
mod life;
pub(crate) mod move_in;
pub(crate) mod recording;
pub(crate) mod search;
mod workbench;
mod workspace_edit;
pub(crate) use agenda::{Agenda, DayPlanReceipt};
pub(crate) mod keyboard;
pub(crate) mod settings;
pub(crate) mod tasks;
pub(crate) mod usage;
pub(crate) use tasks::{Checkout, CheckoutList, Project as TaskProject, Task};
pub(crate) use usage::Load;

#[derive(Clone)]
pub(super) enum Event {
    Apps,
    Dispatch(dispatch::Command),
    OpenSearch,
    Workbench(workbench::Edit),
    OpenCrew,
    AgentsTab(Page),
    Crew(crew::Edit),
    Automation(automations::Edit),
    Capture(capture::Edit),
    Recording(recording::Edit),
    Search(search::Edit),
    Chat,
    Pick(u64),
    Library(library::Edit),
    Life(life::Edit),
    Boards(boards::Edit),
    Settings(Key),
    Preferences(settings::Edit),
    Voice(settings::voice::Edit),
    Runtimes(settings::providers::Change),
    Keyboard(keyboard::Edit),
    Width(ChatWidth),
    #[cfg(target_os = "macos")]
    Zoom(settings::zoom::Change),
    Usage(Key),
    Report(usage::Edit),
    Inbox(inbox::Edit),
    Import(crate::chat::thread_import::Edit),
    MoveIn(move_in::Edit),
    Task(tasks::Edit),
    PlanDay,
    Agenda(agenda::Edit),
    Close,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Overlay {
    #[default]
    Closed,
    Inbox(Key),
    Apps,
    Settings(Key),
    Archived(Key),
    Keyboard(Key),
    Usage(Key),
}

#[derive(Default)]
pub(super) struct Dock {
    pub(crate) automations: automations::Automations,
    crew: crew::Crew,
    workbench: workbench::Workbench,
    capture: Option<capture::Form>,
    capture_id: u64,
    pub(crate) search: search::Search,
    pub(crate) library: library::Library,
    pub(crate) life: life::Life,
    pub(crate) boards: boards::Boards,
    pub(crate) phone: crate::phone::Status,
    pub(crate) host: Option<crate::phone::Service>,
    overlay: Overlay,
    history: bruhs_models::logic::pages::PageHistory,
    pub page: Page,
    pub agenda: Agenda,
    pub board: tasks::Board,
    pub usage: usage::Usage,
    pub inbox: inbox::Inbox,
    pub(crate) imports: crate::chat::thread_import::Picker,
    pub(crate) move_in: move_in::Picker,
    pub(crate) diagnostics: settings::diagnostics::Monitor,
    pub(crate) runtimes: settings::providers::Runtimes,
    pub(crate) about: Option<settings::About>,
    pub(crate) keymap: Option<std::sync::Arc<dyn keyboard::KeymapFile>>,
    keymap_sync: keyboard::KeymapSync,
    pub(crate) shortcut_links: keyboard::linked::Links,
    settings: settings::Settings,
    #[cfg(target_os = "macos")]
    agent_alerts: settings::notifications::agents::State,
    keyboard: Option<keyboard::Keyboard>,
    pub(crate) voice: settings::voice::Voice,
    pub(crate) recording: recording::Recorder,
    pub(crate) plugins: settings::plugins::State,
    pub(crate) devices: Option<std::sync::Arc<dyn settings::devices::Host>>,
    pub(crate) labs: settings::labs::State,
    pub(crate) simlock_hosts: bool,
    pub(crate) simlock_configured: bool,
    pub(crate) maintenance: settings::maintenance::State,
    pub(crate) vault: settings::vault::State,
    pub(crate) environments: settings::environments::State,
    pub(crate) backup: settings::backup::State,
    pub(crate) meetings: settings::meetings::Capture,
    pub(crate) code: settings::code::Code,
    pub(crate) trusted: settings::trusted::Folders,
    pub(crate) roles: settings::roles::Editor,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Chat,
    Search,
    Crew,
    Automations,
    Workbench,
    Terminal,
    Inbox,
    Tasks,
    Calendar,
    Meetings,
    Knowledge,
    People,
    Life,
    Boards,
}
impl Page {
    pub fn away(self) -> bool {
        self != Self::Chat
    }
    pub fn agenda(self) -> bool {
        matches!(self, Self::Calendar | Self::Meetings)
    }
    pub fn focus(self) -> Key {
        match self {
            Self::Workbench => "workbench-refresh",
            Self::Crew => "crew-refresh",
            Self::Automations => "automation-reload",
            Self::Search => "search-query",
            Self::Chat => "draft",
            Self::Terminal => "terminal",
            Self::Inbox => "mail-refresh",
            Self::Knowledge | Self::People => "library-reload",
            Self::Tasks => "task-new",
            Self::Life => "life-refresh",
            Self::Boards => "board-chat",
            _ => "agenda-new",
        }
    }
}
impl Dock {
    pub(super) fn modal_backdrop(&self) -> (peel::Rgb, u8) {
        if self.board.mode_open() {
            (appearance::theme().window, 0)
        } else if self.search.inspecting() {
            (appearance::theme().window, 255)
        } else {
            appearance::controls().modal_backdrop()
        }
    }

    pub(super) fn archived(&self) -> bool {
        matches!(self.overlay, Overlay::Archived(_))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn inline_escape(&self) -> Option<Action> {
        self.profile_escape()
            .or_else(|| self.library.inline_escape())
    }
    pub fn open(&self) -> bool {
        self.overlay != Overlay::Closed
            || self.capture.is_some()
            || self.search.inspecting()
            || self.recording.reviewing()
            || self.workbench.reviewing()
            || self.imports.open()
            || self.move_in.open()
            || self.crew.editing()
            || self.automations.editing()
            || self.agenda.editing()
            || self.board.editing()
            || self.library.editing()
            || (self.page == Page::Inbox && self.inbox.local_dialog_open())
            || self.boards.editing()
    }
    pub(crate) fn overlay_open(&self) -> bool {
        self.overlay != Overlay::Closed
    }
    pub fn apps(&self) -> bool {
        self.overlay == Overlay::Apps
    }
}

fn project_folder(thread: &crate::Thread) -> Option<&str> {
    let path = thread.reply.project_path();
    (thread.project.is_some() && std::path::Path::new(path).is_absolute()).then_some(path)
}

fn action(event: Event) -> Action {
    Action::Dock(event)
}

impl Sidebar {
    pub(super) fn workspace_view(&self, compact: bool, bounds: Rect) -> Option<View<Action>> {
        Some(match self.dock.page {
            Page::Chat => return None,
            Page::Workbench => self.workbench_view(compact),
            Page::Crew => self.crew_view(compact, bounds),
            Page::Automations => self.automation_view(compact, bounds),
            Page::Search => self.search_view(compact),
            Page::Terminal => self.terminal_page(compact, bounds),
            Page::Tasks => self.tasks_view(compact, bounds),
            Page::Life => self.life_view(compact, bounds),
            Page::Inbox => self.inbox_view(compact, bounds),
            Page::Boards => self.board_shell(compact, bounds),
            Page::Knowledge | Page::People => self.library_view(compact, bounds),
            Page::Meetings => self
                .saved_meeting_page(compact, bounds)
                .unwrap_or_else(|| self.agenda_view(compact, bounds)),
            Page::Calendar => self.agenda_view(compact, bounds),
        })
    }

    pub(super) fn dock_back(&self, compact: bool) -> View<Action> {
        let back = if compact {
            button("back", "Threads", Action::Back)
        } else {
            button(
                "toggle",
                if self.visible {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                Action::ToggleSidebar,
            )
        };
        let room = self.panel.bounds.width - f64::from(self.title_inset);
        let text_min = if self.dock.page == Page::Meetings {
            300.
        } else {
            360.
        };
        let (back, width) = if compact && (!cfg!(target_os = "macos") || room >= text_min) {
            (back, 82)
        } else {
            let style = ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[3])),
                    ..appearance::small_label()
                },
                ..Default::default()
            };
            let icon = appearance::icon(icons::PANEL_LEFT, "").bytes;
            (back.control_style(style).icon(icon), 32)
        };
        let back = back.width(width);
        let group = if self.title_inset > 0 && (compact || !self.visible) {
            row([spacer().width(self.title_inset), back])
                .gap(0)
                .width(self.title_inset + width)
        } else {
            back
        };
        if compact && cfg!(target_os = "macos") {
            group.no_shrink()
        } else {
            group
        }
    }

    pub(super) fn dock(&self, compact: bool) -> View<Action> {
        let (caption, icon) = match self.dock.page {
            Page::Workbench => ("Workbench", icons::ACTIVITY),
            Page::Crew => ("Crew", icons::USERS),
            Page::Automations => ("Workflows", icons::BOT),
            Page::Search => ("Search", icons::SEARCH),
            Page::Knowledge => ("Knowledge", icons::BOOK_OPEN),
            Page::People => ("People", icons::USERS),
            Page::Life => ("Life", icons::ACTIVITY),
            Page::Boards if cfg!(target_os = "macos") && self.dock.library.available() => {
                ("Knowledge", icons::BOOK_OPEN)
            }
            Page::Boards => ("Whiteboard", icons::PEN_LINE),
            Page::Tasks => ("Tasks", icons::LIST_CHECKS),
            Page::Inbox => ("Inbox", icons::INBOX),
            Page::Chat => ("Chat", icons::MESSAGE_SQUARE),
            Page::Terminal => ("Terminal", icons::TERMINAL),
            _ => ("Agenda", icons::CALENDAR),
        };
        let dock = &self.components(compact, false).dock;
        let size = dock.height;
        let theme = appearance::theme();
        let apps = button("apps", caption, action(Event::Apps))
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: theme.body.foreground,
                    ..appearance::small_action()
                },
                svg: Some(appearance::icon(icon, "").bytes),
                svg_spacing: 4,
                text_padding: Some((9, 0)),
                accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                border: Some(appearance::overlay(
                    theme.selection,
                    peel::Rgb::from_hex(appearance::prose().palette.surface[3]),
                    75,
                )),
                radius: 8,
                accessibility_label: Some(format!("{caption}, switch app")),
                leading: true,
                ..Default::default()
            })
            .background(theme.selection)
            .corner_radius(8);
        let utility = |key, title, path, event, label_width| {
            button(key, title, action(event))
                .icon(appearance::icon(path, "").bytes)
                .width(if cfg!(target_os = "macos") {
                    size
                } else {
                    label_width
                })
        };
        let usage = utility(
            "usage",
            &dock.usage,
            icons::GAUGE,
            Event::Usage("usage"),
            68,
        );
        let settings = utility(
            "settings",
            &dock.settings,
            icons::SETTINGS,
            Event::Settings("settings"),
            84,
        );
        let (first, second) = if dock.settings_first {
            (settings, usage)
        } else {
            (usage, settings)
        };
        row([
            apps,
            spacer().width(dock.gap),
            first,
            spacer().width(2),
            second,
            spacer().width(u16::from(compact)),
        ])
        .gap(0)
        .height(size)
    }

    pub(super) fn dock_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if self.dock.move_in.open() {
            return self.move_in_dialog(bounds);
        }
        let theme = appearance::theme();
        let (title, body, width, height) = match self.dock.overlay {
            Overlay::Closed => {
                if let Some(dialog) = self.dock.imports.dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(dialog) = self.dock.workbench.dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(dialog) = self.dock.crew.dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(dialog) = self.dock.automations.dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(dialog) = self.dock.recording.dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(dialog) = self.dock.search.record_dialog(bounds) {
                    return Some(dialog);
                }
                if let Some(form) = &self.dock.capture {
                    return Some(form.dialog(bounds));
                }
                return self
                    .dock
                    .board
                    .dialog(bounds)
                    .or_else(|| {
                        self.dock.agenda.dialog(
                            bounds,
                            self.local_writable()
                                || self.dock.library.source.is_none()
                                || self.workspace_copy.is_some(),
                            self,
                        )
                    })
                    .or_else(|| self.dock.library.dialog(bounds))
                    .or_else(|| self.dock.inbox.local_dialog(bounds))
                    .or_else(|| self.dock.boards.dialog(bounds));
            }
            Overlay::Apps => return Some(self.app_picker(bounds)),
            Overlay::Settings(_)
            | Overlay::Archived(_)
            | Overlay::Keyboard(_)
            | Overlay::Inbox(_) => return Some(self.settings_dialog(bounds)),
            Overlay::Usage(_) => {
                if let Some(dialog) = self.dock.usage.wide_dialog(bounds) {
                    return Some(dialog);
                }
                ("Usage", self.dock.usage.view(bounds.width), 720., 560.)
            }
        };
        let width = (bounds.width - 24.).clamp(0., width);
        let height = (bounds.height - 24.).clamp(0., height);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column([
                row([
                    heading("dock-title", title).height(20),
                    button("usage-close", "Close", action(Event::Close))
                        .enabled(self.dock.usage.can_close())
                        .width(70),
                ])
                .height(36)
                .center_items(),
                body,
            ])
            .padding(16)
            .background(theme.surface)
            .corner_radius(14),
            dismiss: self.dock.usage.dismiss(),
        })
    }

    fn enter_tasks(&mut self, cx: &mut Context<Action>) {
        self.dock.agenda.drawer = false;
        self.details = None;
        self.dock.page = Page::Tasks;
        self.arm_task_dates(cx);
        self.compact_detail = true;
        cx.focus("task-new");
    }
    pub(super) fn workspace_cancel(&self) -> Option<Action> {
        match self.dock.page {
            Page::Inbox => self.dock.inbox.cancel_reader(),
            Page::Crew => self.dock.crew.cancel(),
            Page::Automations => self.dock.automations.cancel(),
            Page::Search => self.search_cancel(),
            Page::Meetings => self.cancel_saved_meeting(),
            _ => self.library_cancel(),
        }
    }
    pub(super) fn workspace_action(&mut self, event: Event, cx: &mut Context<Action>) {
        if self.dock.library.inline_locked()
            && matches!(
                event,
                Event::Apps
                    | Event::Chat
                    | Event::Pick(_)
                    | Event::OpenCrew
                    | Event::OpenSearch
                    | Event::Settings(_)
                    | Event::Usage(_)
                    | Event::Inbox(inbox::Edit::Open(_))
            )
        {
            cx.announce("Save or discard your changes first.");
            return;
        }
        #[cfg(target_os = "macos")]
        if self.dock.page == Page::Crew
            && matches!(
                event,
                Event::Chat | Event::Apps | Event::AgentsTab(_) | Event::OpenSearch
            )
            && !self.leave_profile(cx)
        {
            return;
        }
        let archived = self.dock.archived();
        match event {
            Event::Dispatch(key) => self.dispatch_command(key, cx),
            Event::OpenCrew => self.focus_crew(cx),
            Event::AgentsTab(page) => self.switch_agents(page, cx),
            Event::Crew(change) => self.crew_event(change, cx),
            Event::Automation(change) => self.automation_event(change, cx),
            Event::Workbench(change) => self.workbench_event(change, cx),
            Event::OpenSearch => self.open_search(cx),
            Event::Recording(edit) => self.recording_event(edit, cx),
            Event::Capture(edit) => self.capture_event(edit, cx),
            Event::Search(edit) => self.search_event(edit, cx),
            Event::Apps => {
                self.dock.overlay = Overlay::Apps;
                cx.focus("apps-list");
            }
            Event::Chat => {
                self.compact_detail = true;
                self.dock.page = Page::Chat;
                cx.focus("draft");
            }
            Event::Pick(id) => self.pick_app(id, cx),
            Event::Library(edit) => self.library_event(edit, cx),
            Event::Life(edit) => self.life_event(edit, cx),
            Event::Boards(edit) => self.board_event(edit, cx),
            Event::Settings(key) => self.show_appearance(key, cx),
            Event::Preferences(edit) => self.edit_settings(edit, cx),
            Event::Voice(edit) => self.voice_event(edit, cx),
            Event::Runtimes(change) => self.runtime_event(change, cx),
            Event::Keyboard(edit) => self.keyboard_event(edit, cx),
            #[cfg(target_os = "macos")]
            Event::Zoom(change) => self.change_zoom(change, cx),
            Event::Width(width) => {
                self.layout.width = width;
                if let Some(copy) = &mut self.workspace_copy {
                    copy.save_width(width, cx);
                }
                self.schedule_checkpoint(cx, false);
            }
            Event::Usage(key) => {
                self.dock.overlay = Overlay::Usage(key);
                self.dock.usage.refresh(cx);
                cx.focus("usage-close");
            }
            Event::Inbox(edit) => self.edit_inbox(edit, cx),
            Event::Import(edit) => self.import_event(edit, cx),
            Event::MoveIn(edit) => self.move_in_event(edit, cx),
            Event::Report(edit) => self.dock.usage.update(edit, cx),
            Event::Task(edit) => self.edit_task(edit, cx),
            Event::PlanDay => self.plan_my_day(cx),
            Event::Agenda(edit) => self.edit_agenda(edit, cx),
            Event::Close => {
                self.dock.settings.leave_about(cx);
                let key = match std::mem::take(&mut self.dock.overlay) {
                    Overlay::Apps if self.dock.page == Page::Chat && self.panel.overlay => {
                        "panel-close"
                    }
                    Overlay::Apps
                        if self.compact_detail
                            && self.panel.bounds.width
                                < bruhs_models::logic::layout::SM_BREAKPOINT =>
                    {
                        self.dock.page.focus()
                    }
                    Overlay::Apps => "apps",
                    Overlay::Settings(key) | Overlay::Archived(key) | Overlay::Keyboard(key) => key,
                    Overlay::Inbox(key) => {
                        if self.dock.inbox.back(cx) {
                            self.dock.overlay = Overlay::Inbox(key);
                            return;
                        }
                        key
                    }
                    Overlay::Usage(key) => {
                        if !self.dock.usage.can_close() {
                            self.dock.overlay = Overlay::Usage(key);
                            return;
                        }
                        self.dock.usage.close(cx);
                        key
                    }
                    Overlay::Closed => return,
                };
                cx.focus(
                    if key == "calendar-connect" && self.dock.inbox.has_calendars() {
                        "calendar-accounts"
                    } else {
                        key
                    },
                );
            }
        }
        if !matches!(self.dock.overlay, Overlay::Keyboard(_)) {
            self.dock.keyboard = None;
        }
        if !matches!(self.dock.overlay, Overlay::Settings(_)) {
            self.dock.settings.browser = None;
            self.dock.settings.environments = None;
            self.dock.settings.devices = None;
            self.dock.settings.plugins = None;
        }
        self.dock.stop_diagnostics_if_hidden(cx);
        if !matches!(self.dock.overlay, Overlay::Settings(_)) || !self.dock.settings.voice {
            self.dock.voice.leave(cx);
        }
        if archived && !self.dock.archived() {
            self.archive.close();
        }
    }
}
