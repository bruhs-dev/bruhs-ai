use super::{Action, Context, Event, Key, Sidebar, Workspace};
use peel::{Shortcut, ShortcutFocus};

#[derive(Clone, Copy, PartialEq)]
enum Area {
    Sidebar,
    Content,
    Composer,
    Details,
    Panel,
    Terminal,
    SettingsNav,
    SettingsContent,
}

const CHAT: &[Area] = &[
    Area::Sidebar,
    Area::Content,
    Area::Composer,
    Area::Details,
    Area::Panel,
    Area::Terminal,
];
const TERMINAL: &[Area] = &[Area::Sidebar, Area::Content, Area::Terminal];
const PAGE: &[Area] = &[Area::Sidebar, Area::Content];
const SETTINGS: &[Area] = &[Area::SettingsNav, Area::SettingsContent];

#[derive(Default)]
pub(crate) struct AreaFocus {
    previous: [Option<Key>; 8],
}

impl Area {
    fn of(key: Key, settings: bool) -> Self {
        if settings {
            return match key {
                "settings-search"
                | "settings-show-search"
                | "settings-results"
                | "settings-clear-search"
                | "settings-appearance"
                | "settings-notifications"
                | "settings-plugins"
                | "settings-inbox"
                | "settings-about"
                | "settings-keyboard"
                | "settings-archive"
                | "settings-diagnostics"
                | "settings-sharing"
                | "settings-worktrees"
                | "settings-source-control"
                | "settings-projects"
                | "settings-browser"
                | "settings-devices"
                | "settings-scheduled"
                | "settings-voice"
                | "settings-providers" => Self::SettingsNav,
                _ => Self::SettingsContent,
            };
        }
        match key {
            "filter" | "threads" | "palette" | "scope" | "new" | "rename" | "undo-shelf"
            | "apps" | "settings" | "usage" => Self::Sidebar,
            "draft" | "send" | "attach" | "dictate" | "model" | "effort" | "queue" => {
                Self::Composer
            }
            "panel-toggle" | "terminal-toggle" | "terminal-chat" | "details-toggle" => {
                Self::Content
            }
            "crew-list" | "crew-new-bruh" | "crew-new-room" | "crew-stop-all" => Self::Sidebar,
            _ if key.starts_with("automation-tab-") => Self::Sidebar,
            _ if key.starts_with("search-filter-") => Self::Sidebar,
            "terminal" => Self::Terminal,
            _ if key.starts_with("terminal-") => Self::Terminal,
            _ if key.starts_with("detail-") => Self::Details,
            "files-mode" | "databases-mode" => Self::Panel,
            _ if key.starts_with("panel-")
                || key.starts_with("api-")
                || key.starts_with("database-")
                || key.starts_with("preview-")
                || key.starts_with("pull-") =>
            {
                Self::Panel
            }
            _ => Self::Content,
        }
    }

    fn defaults(self, page: Workspace) -> &'static [Key] {
        match self {
            Self::Sidebar if page == Workspace::Crew => &["crew-list", "crew-new-bruh", "palette"],
            Self::Content if page == Workspace::Crew => {
                &["crew-write", "crew-memory", "crew-refresh"]
            }
            Self::Sidebar if page == Workspace::Automations => &[
                "automation-tab-local",
                "automation-tab-scheduled",
                "palette",
            ],
            Self::Content if page == Workspace::Automations => {
                &["automation-list", "automation-back", "automation-reload"]
            }
            Self::Sidebar if page == Workspace::Search => &["search-filter-all", "palette"],
            Self::Content if page == Workspace::Search => &["search-query", "search-return"],
            Self::Sidebar => &["filter", "threads", "palette"],
            Self::Content if page == Workspace::Workbench => {
                &["workbench-refresh", "workbench-chat"]
            }
            Self::Content if page == Workspace::Terminal => &["terminal-chat", "toggle", "back"],
            Self::Content if !page.away() => &["reply", "toggle", "back"],
            Self::Content => &["toggle", "back"],
            Self::Composer => &["draft"],
            Self::Details => &[
                "detail-open-editor",
                "detail-pull",
                "detail-new-side-chat",
                "detail-children",
            ],
            Self::Panel => &["panel-close"],
            Self::Terminal => &["terminal", "terminal-new"],
            Self::SettingsNav => &[
                "settings-search",
                "settings-show-search",
                "settings-appearance",
            ],
            Self::SettingsContent => &["settings-close"],
        }
    }
}

impl Sidebar {
    pub(crate) fn settings_focus_key(
        &self,
        shortcut: Shortcut,
        focus: Option<ShortcutFocus>,
    ) -> Option<Action> {
        self.dock.settings_find(true)?;
        let key = focus.map(|f| f.key);
        let ctx = self.binding_context(key, focus.is_some_and(|f| f.accepts_text));
        let command = self.keybindings.map.modified(
            shortcut.key.name(&mut [0; 4])?,
            shortcut.primary,
            shortcut.shift,
            shortcut.alt,
            &ctx,
        )?;
        self.workspace_focus_key(command, key)
    }

    pub(crate) fn workspace_focus_key(&self, command: &str, key: Option<Key>) -> Option<Action> {
        let backwards = match command {
            "crew.focus" if !self.dock.open() && self.crew_available() => {
                return Some(Action::Dock(crate::dock::Event::OpenCrew))
            }
            "workspace.focusNext" => false,
            "workspace.focusPrevious" => true,
            _ => return None,
        };
        Some(Action::Navigate(Event::Focus(key, backwards)))
    }

    pub(super) fn step_focus(
        &mut self,
        focus: Option<Key>,
        backwards: bool,
        cx: &mut Context<Action>,
    ) {
        let settings = self.dock.open();
        let page = self.dock.page;
        let regions = if settings {
            SETTINGS
        } else if page == Workspace::Terminal {
            TERMINAL
        } else if page.away() {
            PAGE
        } else {
            CHAT
        };
        let mut index = focus
            .and_then(|key| {
                let area = Area::of(key, settings);
                let index = regions.iter().position(|a| *a == area)?;
                self.area_focus.previous[area as usize] = Some(key);
                Some(index)
            })
            .unwrap_or(if backwards { 0 } else { regions.len() - 1 });
        let mut candidates = Vec::new();
        let step = if backwards { regions.len() - 1 } else { 1 };
        for _ in regions {
            index = (index + step) % regions.len();
            let area = regions[index];
            candidates.extend(self.area_focus.previous[area as usize]);
            if area == Area::Content && page.away() && page != Workspace::Terminal {
                candidates.push(page.focus());
            }
            candidates.extend_from_slice(area.defaults(page));
        }
        cx.focus_first_available(candidates);
    }
}
