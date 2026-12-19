mod about;
pub(crate) mod code;
pub(crate) mod diagnostics;
mod licenses;
mod notifications;
pub(crate) mod providers;
mod restore;
pub(super) use restore::button_while_customized as restore_button;
mod sharing;
pub(crate) mod voice;
use super::*;
use bruhs_models::logic::settings_search;
use peel::{input, Rgb, TextStyle};

const SEARCH: Key = "settings-search";
const RESULTS: Key = "settings-results";
const SHOW: Key = "settings-show-search";
const APPEARANCE: u64 = 1;
const CHAT_WIDTH: u64 = 2;
const INBOX: u64 = 3;
const ARCHIVED: u64 = 4;
const KEYBOARD: u64 = 5;
const DIAGNOSTICS: u64 = 6;
const SHARING: u64 = 7;
const HEADER_HEIGHT: u16 = 43;
const BREADCRUMB_LINE: u16 = 20;
const CRUMB_INSET: u16 = 18;
const CRUMB_ROOT_WIDTH: u16 = 69;
const CRUMB_GAP: u16 = 5;
const CRUMB_DROP: u16 = 5;
const CARET: u16 = 12;
const CLOSE_INSET: u16 = 11;
const PAGE_PADDING: u16 = 20;
const GROUP_LABEL_TOP: u16 = 14;
const GROUP_LABEL_LINE: u16 = 16;
const GROUP_LABEL_INSET: u16 = 6;
const SEARCH_HEIGHT: u16 = 30;
const SEARCH_RADIUS: u16 = 8;
const SEARCH_INSET: u16 = 8;
const SEARCH_ICON: u16 = 14;
const SEARCH_ICON_GAP: u16 = 6;
const SEARCH_TEXT: u16 = 13;
const SEARCH_TEXT_TOP: u16 = 6;
const LINK_INSET: u16 = 9;
const LINK_ICON_GAP: u16 = 5;
const KBD: u16 = 18;
const ABOUT: u64 = 8;
const LICENSES: u64 = 9;
const NOTIFICATIONS: u64 = 10;
const VOICE: u64 = 11;
const PROVIDERS: u64 = 12;
const PROJECTS: u64 = 13;
const SOURCE_CONTROL: u64 = 14;
const WORKTREES: u64 = 15;
const NOTICES: Key = "settings-notices";
const SITE: Key = "settings-site";

use std::sync::Arc;

/// A component and its original notices from the installed application.
#[derive(Clone)]
pub struct Component {
    pub name: String,
    pub version: Option<String>,
    pub bundle: String,
    pub license: String,
    pub source: Option<String>,
    pub texts: Vec<Arc<str>>,
}

/// Desktop services for the offline About page and user-activated links.
pub struct About {
    pub version: &'static str,
    pub load: fn() -> Result<Vec<Component>, String>,
    pub open: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

#[derive(Default)]
struct AboutPage {
    browser: Option<licenses::Browser>,
    failed: bool,
}

use crate::archive;
use bruhs_models::logic::sidebar::ARCHIVED_THREADS_TITLE;

#[derive(Clone)]
pub(crate) enum Edit {
    Find,
    Query(String),
    Clear,
    Collapse,
    Section(u64),
    OpenLicenses,
    RetryLicenses,
    Loaded(Result<Arc<Vec<Component>>, String>),
    Licenses(licenses::Change),
    Back,
    AboutBack,
    Web(String),
    Opened(bool),
    Diagnostics(diagnostics::Change),
    Sharing(sharing::Change),
    Restore,
    ConfirmRestore,
    CancelRestore,
    Notifications(notifications::Change),
    Code(Box<code::Change>),
}

fn edit(change: Edit) -> Action {
    action(Event::Preferences(change))
}

#[derive(Clone, Copy)]
struct Offered {
    about: bool,
    phone: bool,
    voice: bool,
    runtimes: bool,
    code: bool,
}

impl Offered {
    fn of(dock: &super::Dock) -> Self {
        Self {
            about: dock.about.is_some(),
            phone: dock.phone.available,
            voice: dock.voice.available(),
            runtimes: dock.runtimes.available(),
            code: dock.code.available(),
        }
    }

    fn has(self, id: u64) -> bool {
        match id {
            ABOUT | LICENSES => self.about,
            SHARING => self.phone,
            VOICE => self.voice,
            PROVIDERS => self.runtimes,
            SOURCE_CONTROL | WORKTREES => self.code,
            _ => true,
        }
    }
}

#[derive(Default)]
pub(super) struct Settings {
    pub(super) expanded: bool,
    query: String,
    results: Rows,
    about: Option<AboutPage>,
    diagnostics: bool,
    sharing: Option<sharing::Page>,
    providers: bool,
    restoring: bool,
    notifications: Option<notifications::Page>,
    pub(super) voice: bool,
    code: Option<code::Page>,
}

impl AboutPage {
    fn update(&mut self, change: Edit, service: &About, cx: &mut Context<Action>) {
        match change {
            Edit::OpenLicenses | Edit::RetryLicenses => {
                self.browser = Some(licenses::Browser::default());
                self.failed = false;
                let load = service.load;
                cx.latest(NOTICES, move || edit(Edit::Loaded(load().map(Arc::new))));
                cx.focus("licenses-about");
            }
            Edit::Licenses(event) => {
                if let Some(browser) = &mut self.browser {
                    self.failed = false;
                    browser.update(event, cx);
                }
            }
            Edit::Back | Edit::AboutBack => {
                self.failed = false;
                if matches!(change, Edit::Back)
                    && self.browser.as_mut().is_some_and(|b| b.escape(cx))
                {
                    return;
                }
                cx.cancel(NOTICES);
                self.browser = None;
                cx.focus("about-open-licenses");
            }
            Edit::Web(url) => {
                let open = service.open.clone();
                self.failed = false;
                cx.latest(SITE, move || edit(Edit::Opened(open(&url))));
            }
            Edit::Opened(ok) => self.failed = !ok,
            _ => {}
        }
    }
}

impl Settings {
    pub(super) fn leave_about(&mut self, cx: &mut Context<Action>) {
        if self.about.take().is_some() {
            cx.cancel(NOTICES);
            cx.cancel(SITE);
        }
    }

    fn search(
        &mut self,
        query: String,
        shortcuts: &keyboard::Shortcuts,
        offered: Offered,
        cx: &mut Context<Action>,
    ) {
        self.expanded = true;
        self.query = query;
        let query = settings_search::normalize_search(&self.query);
        if query.is_empty() {
            self.results = Rows::default();
            return;
        }
        let inbox = settings_search::inbox_keywords();
        let [projects, source, worktrees] = code::search_entries();
        let choices = [
            projects,
            source,
            worktrees,
            notifications::search_entry(),
            (
                ABOUT,
                "About",
                "About",
                "version report bug privacy policy design system source code",
            ),
            (
                LICENSES,
                "Open source licenses",
                "About",
                "third party notices copyright licenses licence",
            ),
            (
                DIAGNOSTICS,
                "Diagnostics",
                "Diagnostics",
                "resource usage cpu memory disk read write process tree",
            ),
            (
                CHAT_WIDTH,
                "Chat width",
                "Appearance",
                "comfortable wide full",
            ),
            (APPEARANCE, "Appearance", "Appearance", "display"),
            (
                PROVIDERS,
                providers::TITLE,
                providers::TITLE,
                "agents runtimes claude code codex cursor antigravity grok opencode enable disable health check refresh interval",
            ),
            (
                ARCHIVED,
                "Archive",
                ARCHIVED_THREADS_TITLE,
                "archived threads restore unarchive chats",
            ),
            (
                KEYBOARD,
                keyboard::TITLE,
                keyboard::TITLE,
                "keybindings shortcuts record hotkeys restore defaults reset",
            ),
            (INBOX, "Inbox", "Inbox", inbox.as_str()),
            (
                VOICE,
                voice::TITLE,
                voice::TITLE,
                "microphone dictation transcription whisper language dictionary cleanup filler words",
            ),
            (
                SHARING,
                sharing::TITLE,
                sharing::TITLE,
                "phone pairing mobile devices revoke same network read only project threads link",
            ),
        ];
        let mut hits: Vec<_> = choices
            .into_iter()
            .filter(|(id, ..)| offered.has(*id))
            .filter_map(|(id, title, section, keywords)| {
                let score = settings_search::rank(&query, title, None, [section; 2], keywords)?;
                Some((score, id, title.to_owned()))
            })
            .collect();
        shortcuts.settings_hits(&query, &mut hits);
        hits.sort_by_key(|hit| hit.0);
        self.results = Rows::new(hits.into_iter().map(|(_, id, title)| Item::new(id, title)))
            .expect("unique settings destinations");
        if let Some(hit) = self.results.items().first() {
            cx.select(RESULTS, hit.id);
        }
    }

    fn navigation(&self, compact: bool, dock: &Dock, height: f64) -> View<Action> {
        let inbox = matches!(dock.overlay, Overlay::Inbox(_));
        let archived = dock.archived();
        let keyboard = dock.keyboard.is_some();
        let phone = dock.phone.available;
        let theme = appearance::theme();
        let rail = compact && !self.expanded;
        let header = if rail {
            column([button(SHOW, "Search", edit(Edit::Find))
                .height(30)
                .width(72)
                .icon(appearance::icon(icons::SEARCH, "").bytes)])
            .center_items()
        } else {
            let mut field = input(SEARCH, "Search", &self.query, |s| edit(Edit::Query(s)))
                .select_on_focus()
                .height(SEARCH_HEIGHT - 2);
            if !self.query.is_empty() {
                field = field.on_cancel(edit(Edit::Clear));
            } else if compact {
                field = field.on_cancel(edit(Edit::Collapse));
            }
            if !self.results.items().is_empty() {
                field = field.navigates(RESULTS);
            }
            let mut parts = vec![search_box(field, self.query.is_empty())];
            if !self.query.is_empty() || compact {
                let (name, change) = if self.query.is_empty() {
                    ("Back", Edit::Collapse)
                } else {
                    ("Clear search", Edit::Clear)
                };
                parts.push(
                    button("settings-clear-search", name, edit(change))
                        .height(28)
                        .width(108)
                        .icon(appearance::icon(icons::CLOSE, "").bytes),
                );
            }
            row(parts).center_items().gap(4)
        };
        let mut content = Vec::new();
        if !self.query.trim().is_empty() {
            if self.results.items().is_empty() {
                content.push(label("settings-empty", "No settings found").height(32));
            } else {
                content.push(
                    list_box(
                        RESULTS,
                        "Settings search results",
                        self.results.clone(),
                        |id| edit(Edit::Section(id)),
                    )
                    .wrap_navigation(),
                );
            }
        } else {
            let palette = appearance::prose().palette;
            let link = |key, name, path, id, active| {
                let item = button(key, name, edit(Edit::Section(id)))
                    .height(36)
                    .focus_group("settings-sections");
                let mut style = ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(
                            palette.text[if active { 0 } else { 3 }],
                        )),
                        ..theme.body
                    },
                    ..Default::default()
                };
                let icon = appearance::icon(path, "").bytes;
                let item = if rail {
                    item.width(112).icon(icon)
                } else {
                    style.leading = true;
                    style.svg = Some(icon);
                    style.svg_size = Some(16);
                    style.svg_spacing = LINK_ICON_GAP;
                    style.text_padding = Some((LINK_INSET, 0));
                    item
                }
                .control_style(style);
                if active {
                    item.background(appearance::sidebar_selection())
                        .corner_radius(8)
                } else {
                    item
                }
            };
            content.push(link(
                notifications::LINK,
                notifications::TITLE,
                icons::BELL,
                NOTIFICATIONS,
                self.notifications.is_some() && !inbox,
            ));
            content.push(link(
                "settings-appearance",
                "Appearance",
                icons::PALETTE,
                APPEARANCE,
                !inbox
                    && !archived
                    && !keyboard
                    && !self.voice
                    && !self.diagnostics
                    && self.sharing.is_none()
                    && self.about.is_none()
                    && self.notifications.is_none()
                    && !self.providers
                    && self.code.is_none(),
            ));
            content.push(link(
                keyboard::LINK,
                keyboard::TITLE,
                icons::KEYBOARD,
                KEYBOARD,
                keyboard,
            ));
            if dock.voice.available() {
                content.push(link(
                    voice::LINK,
                    voice::TITLE,
                    icons::MIC,
                    VOICE,
                    self.voice,
                ));
            }
            let group = |key, title: &'static str| {
                column([
                    spacer().height(GROUP_LABEL_TOP),
                    label(key, title)
                        .height(GROUP_LABEL_LINE)
                        .control_style(ControlStyle {
                            text: appearance::sidebar_label(),
                            ..Default::default()
                        }),
                ])
                .gap(0)
                .padding_xy(GROUP_LABEL_INSET, 0)
                .height(GROUP_LABEL_TOP + GROUP_LABEL_LINE)
            };
            if dock.runtimes.available() {
                if !rail && height >= 410. {
                    content.push(group("settings-agents", "Agents"));
                }
                content.push(link(
                    providers::LINK,
                    providers::TITLE,
                    icons::BOT,
                    PROVIDERS,
                    self.providers,
                ));
            }
            if !rail && height >= 410. {
                content.push(group("settings-code", "Code"));
            }
            for page in [
                code::Page::Projects,
                code::Page::SourceControl,
                code::Page::Worktrees,
            ] {
                if Offered::of(dock).has(page.id()) {
                    content.push(link(
                        page.link(),
                        page.title(),
                        page.icon(),
                        page.id(),
                        self.code == Some(page) && !inbox,
                    ));
                }
            }
            if !rail && height >= 410. {
                content.push(group("settings-connections", "Connections"));
            }
            content.push(link("settings-inbox", "Inbox", icons::INBOX, INBOX, inbox));
            if phone {
                content.push(link(
                    sharing::LINK,
                    sharing::TITLE,
                    icons::SMARTPHONE,
                    SHARING,
                    self.sharing.is_some(),
                ));
            }
            if !rail && height >= 410. {
                content.push(group("settings-application", "Application"));
            }
            content.push(link(
                "settings-diagnostics",
                "Diagnostics",
                icons::ACTIVITY,
                DIAGNOSTICS,
                self.diagnostics,
            ));
            content.push(link(
                archive::LINK,
                "Archive",
                icons::ARCHIVE,
                ARCHIVED,
                archived,
            ));
            if dock.about.is_some() {
                content.push(link(
                    "settings-about",
                    "About",
                    icons::INFO,
                    ABOUT,
                    self.about.is_some(),
                ));
            }
        }
        let header = header.height(HEADER_HEIGHT).padding_xy(8, 6);
        let rule = spacer()
            .height(1)
            .background(appearance::pane_border(appearance::sidebar()));
        column([
            header,
            rule,
            column(content).padding(8).center_items().gap(2),
        ])
        .gap(0)
        .background(appearance::sidebar())
    }
}

fn lowered(crumb: View<Action>) -> View<Action> {
    column([spacer().height(CRUMB_DROP), crumb])
        .gap(0)
        .height(BREADCRUMB_LINE + CRUMB_DROP)
}

fn search_box(field: View<Action>, empty: bool) -> View<Action> {
    let palette = appearance::prose().palette;
    let (mut style, border) = appearance::sidebar_search();
    let fill = style.fill.unwrap_or(border);
    style.border = None;
    style.radius = 0;
    style.text.size = SEARCH_TEXT;
    style.text_padding = Some((0, SEARCH_TEXT_TOP));
    let icon = label("settings-search-icon", "")
        .control_style(ControlStyle {
            svg: Some(appearance::icon(icons::SEARCH, "").bytes),
            text: TextStyle {
                foreground: Some(Rgb::from_hex(palette.text[4])),
                ..TextStyle::default()
            },
            ..Default::default()
        })
        .width(SEARCH_ICON)
        .height(SEARCH_ICON);
    let mut parts = vec![
        spacer().width(SEARCH_INSET - 1),
        column([spacer().height((SEARCH_HEIGHT - 2 - SEARCH_ICON) / 2), icon])
            .gap(0)
            .width(SEARCH_ICON),
        spacer().width(SEARCH_ICON_GAP),
        field.control_style(style),
    ];
    if empty {
        let hint = appearance::controls().kbd("settings-search-hint", "/");
        parts.push(
            column([spacer().height((SEARCH_HEIGHT - 2 - KBD) / 2), hint])
                .gap(0)
                .width(bruhs_ui::controls::Controls::kbd_width("/")),
        );
    }
    parts.push(spacer().width(SEARCH_INSET - 1));
    column([row(parts)
        .gap(0)
        .background(fill)
        .corner_radius(SEARCH_RADIUS - 1)])
    .gap(0)
    .padding(1)
    .background(border)
    .corner_radius(SEARCH_RADIUS)
    .height(SEARCH_HEIGHT)
}

impl Dock {
    pub(crate) fn settings_find(&self, requested: bool) -> Option<Action> {
        (requested
            && !self.settings.restoring
            && !self
                .settings
                .notifications
                .as_ref()
                .is_some_and(|page| page.restoring)
            && matches!(
                self.overlay,
                Overlay::Settings(_)
                    | Overlay::Archived(_)
                    | Overlay::Keyboard(_)
                    | Overlay::Inbox(_)
            ))
        .then(|| edit(Edit::Find))
    }
}

impl Sidebar {
    pub(super) fn show_appearance(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings::default();
        self.dock.overlay = Overlay::Settings(origin);
        cx.focus(match self.layout.width {
            ChatWidth::Comfortable => "width-comfortable",
            ChatWidth::Wide => "width-wide",
            ChatWidth::Full => "width-full",
        });
    }

    pub(super) fn edit_settings(&mut self, change: Edit, cx: &mut Context<Action>) {
        let (origin, inbox) = match self.dock.overlay {
            Overlay::Settings(key) | Overlay::Archived(key) | Overlay::Keyboard(key) => {
                (key, false)
            }
            Overlay::Inbox(key) => (key, true),
            _ => return,
        };
        if let Edit::Notifications(event) = change {
            return self.notifications_edit(event, cx);
        }
        if let Edit::Code(event) = change {
            return self.code_edit(*event, cx);
        }
        let offered = Offered::of(&self.dock);
        let phone = &self.dock.phone;
        let settings = &mut self.dock.settings;
        if settings.restoring {
            match change {
                Edit::CancelRestore => {
                    settings.restoring = false;
                    cx.focus(restore::BUTTON);
                }
                Edit::ConfirmRestore => {
                    *settings = Settings::default();
                    self.restore_shortcuts(origin, cx);
                }
                _ => {}
            }
            return;
        }
        match change {
            Edit::Loaded(result) => {
                if let Some(browser) = settings
                    .about
                    .as_mut()
                    .and_then(|page| page.browser.as_mut())
                {
                    browser.loaded(result.map(Arc::unwrap_or_clone), !settings.expanded, cx);
                }
            }
            Edit::OpenLicenses
            | Edit::RetryLicenses
            | Edit::Licenses(_)
            | Edit::Back
            | Edit::AboutBack
            | Edit::Web(_)
            | Edit::Opened(_) => {
                if let (Some(page), Some(service)) = (&mut settings.about, &self.dock.about) {
                    page.update(change, service, cx);
                }
            }
            Edit::Restore => {
                if self
                    .dock
                    .keyboard
                    .as_ref()
                    .is_some_and(|page| page.cancel().is_none())
                {
                    settings.restoring = true;
                    cx.focus(restore::CANCEL);
                }
            }
            Edit::CancelRestore | Edit::ConfirmRestore | Edit::Notifications(_) | Edit::Code(_) => {
            }
            Edit::Sharing(event) => {
                if let Some(page) = &mut settings.sharing {
                    if phone.available && matches!(self.dock.overlay, Overlay::Settings(_)) {
                        page.update(event, phone, cx);
                        settings.expanded = false;
                        settings.query.clear();
                        settings.results = Rows::default();
                    }
                }
            }
            Edit::Diagnostics(event) => {
                if settings.diagnostics && matches!(self.dock.overlay, Overlay::Settings(_)) {
                    self.dock.diagnostics.update(event, cx);
                }
            }
            Edit::Find => {
                settings.expanded = true;
                cx.focus(SEARCH);
            }
            Edit::Clear => {
                settings.search(String::new(), &self.keybindings, offered, cx);
                cx.focus(SEARCH);
            }
            Edit::Collapse => {
                settings.expanded = false;
                cx.focus(SHOW);
            }
            Edit::Query(q) => settings.search(q, &self.keybindings, offered, cx),
            Edit::Section(id) => {
                if !settings.query.trim().is_empty() && settings.results.position(id).is_none() {
                    return;
                }
                if !offered.has(id) {
                    return;
                }
                settings.leave_about(cx);
                match id {
                    ABOUT | LICENSES => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        let mut page = AboutPage::default();
                        if id == LICENSES {
                            if let Some(service) = &self.dock.about {
                                page.update(Edit::OpenLicenses, service, cx);
                            }
                        } else {
                            cx.focus("settings-about");
                        }
                        *settings = Settings {
                            about: Some(page),
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                    }
                    SHARING if phone.available => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings {
                            sharing: Some(settings.sharing.take().unwrap_or_default()),
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        cx.focus(sharing::LINK);
                    }
                    NOTIFICATIONS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings {
                            notifications: Some(notifications::Page::default()),
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        cx.focus(notifications::LINK);
                    }
                    VOICE => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings {
                            voice: true,
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        self.dock.voice.open(cx);
                        cx.focus(voice::LINK);
                    }
                    PROVIDERS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_providers(origin, cx);
                    }
                    PROJECTS | SOURCE_CONTROL | WORKTREES => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        if let Some(page) = code::Page::from_id(id) {
                            self.open_code(page, origin, cx);
                        }
                    }
                    DIAGNOSTICS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings {
                            diagnostics: true,
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        self.dock.diagnostics.start(cx);
                        cx.focus("settings-diagnostics");
                    }
                    APPEARANCE | CHAT_WIDTH => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.show_appearance(origin, cx);
                        if id == APPEARANCE {
                            cx.focus("settings-appearance");
                        }
                    }
                    KEYBOARD | keyboard::COMMAND_BASE..
                        if id == KEYBOARD || settings.results.position(id).is_some() =>
                    {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings::default();
                        self.open_keyboard(origin, id, cx);
                    }
                    ARCHIVED => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings::default();
                        self.dock.overlay = Overlay::Archived(origin);
                        self.open_archive(cx);
                    }
                    INBOX => {
                        settings.diagnostics = false;
                        settings.sharing = None;
                        settings.notifications = None;
                        if inbox {
                            *settings = Settings::default();
                        } else {
                            self.edit_inbox(inbox::Edit::Open(origin), cx);
                        }
                        cx.focus("settings-inbox");
                    }
                    _ => {}
                }
            }
        }
    }

    fn appearance_settings(&self) -> View<Action> {
        let theme = appearance::theme();
        let buttons = [
            ("width-comfortable", "Comfortable", ChatWidth::Comfortable),
            ("width-wide", "Wide", ChatWidth::Wide),
            ("width-full", "Full", ChatWidth::Full),
        ]
        .map(|(key, name, width)| {
            let selected = width == self.layout.width;
            let title = if selected {
                format!("✓  {name}")
            } else {
                name.to_owned()
            };
            button(key, title, action(Event::Width(width)))
                .height(36)
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    ..Default::default()
                })
                .background(if selected {
                    theme.selection
                } else {
                    theme.surface
                })
                .corner_radius(8)
        });
        column([
            label("width-heading", "Chat width").height(28),
            column(buttons)
                .padding(8)
                .gap(4)
                .background(theme.surface)
                .corner_radius(12)
                .height(132),
        ])
        .gap(8)
    }

    pub(super) fn settings_dialog(&self, bounds: Rect) -> Dialog<Action> {
        let theme = appearance::theme();
        let compact = bounds.width < 768.;
        let inset: f64 = if compact { 24. } else { 40. };
        let vertical = if cfg!(target_os = "macos") {
            44.
        } else {
            inset
        };
        let width = (bounds.width - 2. * inset).clamp(0., 1280.);
        let height = (bounds.height - 2. * vertical).clamp(0., 960.);
        let inbox = matches!(self.dock.overlay, Overlay::Inbox(_));
        let settings = &self.dock.settings;
        if settings.restoring {
            return restore::prompt(bounds);
        }
        let alerts = settings.notifications.as_ref().filter(|_| !inbox);
        if alerts.is_some_and(|page| page.restoring) {
            return notifications::prompt(bounds, &self.device_changes());
        }
        let archived = self.dock.archived();
        let keyboard = self.dock.keyboard.as_ref();
        let phone = &self.dock.phone;
        let sharing = settings.sharing.as_ref().filter(|_| phone.available);
        let nav = settings.navigation(compact, &self.dock, height);
        let about = settings.about.as_ref().zip(self.dock.about.as_ref());
        let browsing = about.is_some_and(|(page, _)| page.browser.is_some());
        let voice_page = settings.voice && self.dock.voice.available();
        let close = if let Some(back) = keyboard.and_then(keyboard::Keyboard::cancel) {
            back
        } else if alerts.is_some_and(|page| page.choosing) {
            edit(Edit::Notifications(notifications::Change::Close))
        } else if settings.code.is_some() && self.dock.code.choosing() {
            code::change(code::Change::Dismiss)
        } else if let Some(back) = self.dock.voice.back().filter(|_| voice_page) {
            back
        } else if sharing.is_some_and(|page| page.confirming(phone)) {
            edit(Edit::Sharing(sharing::Change::Keep))
        } else if archived && self.archive_prompt() {
            Action::Archive(archive::Event::Back)
        } else {
            action(Event::Close)
        };
        let radius = bruhs_ui::tokens::DIALOG_RADIUS;
        let pane = radius - 1;
        let body = if compact && settings.expanded {
            nav.corner_radius(pane)
        } else {
            let title = if keyboard.is_some() {
                keyboard::TITLE
            } else if archived {
                "Archive"
            } else if inbox {
                "Inbox"
            } else if sharing.is_some() {
                sharing::TITLE
            } else if browsing {
                "Open source licenses"
            } else if about.is_some() {
                "About"
            } else if settings.diagnostics {
                "Diagnostics"
            } else if alerts.is_some() {
                notifications::TITLE
            } else if voice_page {
                voice::TITLE
            } else if settings.providers {
                providers::TITLE
            } else if let Some(page) = settings.code {
                page.title()
            } else {
                "Appearance"
            };
            let rail = if !compact {
                240
            } else if cfg!(target_os = "macos") {
                56
            } else {
                128
            };
            let palette = appearance::prose().palette;
            let crumb = |size, font, ink| TextStyle {
                font,
                size,
                foreground: Some(Rgb::from_hex(ink)),
                ..theme.body
            };
            let caret = label("settings-breadcrumb-caret", "")
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::CHEVRON_RIGHT, "").bytes),
                    text: crumb(CARET, theme.body.font, palette.text[4]),
                    ..Default::default()
                })
                .width(CARET)
                .height(CARET);
            let header = row([
                spacer().width(CRUMB_INSET),
                lowered(
                    label("settings-breadcrumb", "Settings")
                        .height(BREADCRUMB_LINE)
                        .control_style(ControlStyle {
                            text: crumb(13, appearance::prose().code, palette.text[3]),
                            ..Default::default()
                        }),
                )
                .width(CRUMB_ROOT_WIDTH),
                caret,
                spacer().width(CRUMB_GAP),
                lowered(
                    label("dock-title", title)
                        .height(BREADCRUMB_LINE)
                        .control_style(ControlStyle {
                            text: crumb(13, appearance::neon_medium(), palette.text[0]),
                            ..Default::default()
                        }),
                ),
                alerts.map_or_else(|| spacer().width(0), |_| self.restore_device_button()),
                button("settings-close", "Close", close.clone())
                    .height(28)
                    .width(68)
                    .icon(appearance::icon(icons::CLOSE, "").bytes),
                spacer().width(CLOSE_INSET),
            ])
            .center_items()
            .gap(0)
            .height(HEADER_HEIGHT);
            let rule = spacer()
                .height(1)
                .background(appearance::pane_border(theme.window));
            let padding = if height < 520. { 6 } else { PAGE_PADDING };
            let horizontal = if compact { 12 } else { 20 };
            let page_width =
                (width - 2. - f64::from(rail) - 2. * f64::from(horizontal)).clamp(0., 704.);
            let page_height = height - 2. - f64::from(HEADER_HEIGHT) - 1. - 2. * f64::from(padding);
            let page = if keyboard.is_some() {
                let area = height - 2. - f64::from(HEADER_HEIGHT) - 1.;
                self.keyboard_page(area, horizontal, padding)
            } else if archived {
                self.archive_view()
            } else if inbox {
                self.dock.inbox.view(page_height)
            } else if let Some(page) = sharing {
                page.view(phone, page_width, page_height)
            } else if let Some((page, service)) = about {
                let narrow = page_width < 440.;
                let content = if let Some(browser) = &page.browser {
                    browser.view(narrow)
                } else {
                    about::view(service.version, phone.available, narrow, page_height)
                };
                if page.failed {
                    column([
                        label("settings-web-error", "Couldn’t open the link.").height(24),
                        content,
                    ])
                } else {
                    content
                }
            } else if settings.diagnostics {
                self.dock.diagnostics.view()
            } else if let Some(page) = alerts {
                self.notifications_page(page)
            } else if voice_page {
                self.voice_page()
            } else if settings.providers {
                self.dock.runtimes.view(page_width)
            } else if let Some(page) = settings.code {
                self.code_page(page)
            } else {
                self.appearance_settings()
            };
            let body = if keyboard.is_some() {
                page
            } else {
                column([page.width(704)])
                    .center_items()
                    .padding_xy(horizontal, padding)
            };
            let main = column([header, rule, body])
                .gap(0)
                .background(theme.window)
                .corner_radius(pane)
                .square_sides(true, false);
            let nav = nav
                .width(rail - 1)
                .corner_radius(pane)
                .square_sides(false, true);
            let divider = spacer()
                .width(1)
                .background(appearance::pane_border(appearance::sidebar()));
            row([nav, divider, main]).gap(0)
        };
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([body])
                .gap(0)
                .padding(1)
                .background(appearance::modal_ring(theme.window))
                .corner_radius(radius),
            dismiss: if browsing { edit(Edit::Back) } else { close },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session, Shortcut};

    fn open(width: f64) -> Session<Sidebar> {
        let mut ui = Session::new(Sidebar::fixture(), width, 900.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.node("width-comfortable").is_some());
        ui
    }

    #[test]
    fn settings_sidebar_roles_follow_the_active_section_across_layouts() {
        use peel::{Control, Rgb};

        let workspace = serde_json::json!({
            "threads":[{"id":"a","title":"One","project_name":"","messages":[]}],
            "appearance":{"scheme":"dark"},
            "custom_themes":{"dark":"lake","themes":[{
                "bruhs-theme":1, "name":"Lake", "modes":{"dark":{
                    "sidebar":"#112233", "sidebar-selection":"#274465", "sidebar-label":"#bde2ff",
                    "text":"#ffffff", "text-secondary":"#accadd"
                }}
            }]}
        });
        let model = crate::snapshot::decode(
            &serde_json::to_vec(&workspace).unwrap(),
            bruhs_models::EpochMs::now(),
        )
        .unwrap();
        let mut ui = Session::new(model, 1100., 720.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        let check = |ui: &Session<Sidebar>, active, headings| {
            let dialog = ui.dialog_bounds().unwrap();
            assert!(
                ui.backgrounds().iter().any(|fill| {
                    fill.bounds.x == dialog.x + 1.
                        && fill.bounds.height == dialog.height - 2.
                        && fill.color == Rgb::from_hex(0x112233)
                }),
                "Settings ignored the custom sidebar background"
            );
            let selected = ui.node(active).unwrap().bounds;
            let mut fills = ui
                .backgrounds()
                .iter()
                .filter(|fill| fill.color == Rgb::from_hex(0x274465));
            assert_eq!(fills.next().map(|fill| fill.bounds), Some(selected));
            assert!(fills.next().is_none());
            for key in ["settings-appearance", keyboard::LINK] {
                let Control::Button {
                    style: Some(style), ..
                } = &ui.node(key).unwrap().control
                else {
                    panic!("expected a styled settings action")
                };
                let ink = if key == active { 0xffffff } else { 0xaccadd };
                assert_eq!(style.text.foreground, Some(Rgb::from_hex(ink)));
            }
            for key in ["settings-connections", "settings-application"] {
                if headings {
                    let Control::Label {
                        style: Some(style), ..
                    } = &ui.node(key).unwrap().control
                    else {
                        panic!("expected a styled section heading")
                    };
                    assert_eq!(style.text.foreground, Some(Rgb::from_hex(0xbde2ff)));
                } else {
                    assert!(ui.node(key).is_none());
                }
            }
        };
        check(&ui, "settings-appearance", true);
        assert!(ui.input(keyboard::LINK, Input::Activate));
        check(&ui, keyboard::LINK, true);
        ui.resize(650., 720.);
        check(&ui, keyboard::LINK, false);
        assert!(ui.input(SHOW, Input::Activate));
        assert_eq!(ui.take_focus(), Some(SEARCH));
        check(&ui, keyboard::LINK, true);
        assert!(ui.input(SEARCH, Input::Cancel));
        assert_eq!(ui.take_focus(), Some(SHOW));
        check(&ui, keyboard::LINK, false);
    }

    #[test]
    fn settings_diagnostics_search_reaches_resources_and_restores_focus() {
        for width in [1100., 650.] {
            let mut ui = open(width);
            assert!(ui
                .take_requests()
                .iter()
                .all(|request| request.delay().is_some()));
            assert!(ui.shortcut(
                Shortcut::character('f', false, false),
                Some("width-comfortable")
            ));
            assert!(ui.input("settings-search", Input::Edit("resource usage".into())));
            assert!(
                ui.input("settings-search", Input::Activate),
                "Missing resource usage settings"
            );
            assert_eq!(ui.node("dock-title").unwrap().control.name(), "Diagnostics");
            assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
            assert!(ui.node("width-wide").is_none());
            assert!(ui.input("settings-diagnostics", Input::Home));
            assert_eq!(ui.take_focus(), Some(notifications::LINK));
            assert!(ui.input(notifications::LINK, Input::End));
            assert_eq!(ui.take_focus(), Some(archive::LINK));
            assert!(ui.dismiss_dialog());
            assert_eq!(ui.take_focus(), Some("draft"));
            assert!(ui.take_requests().is_empty());
        }
    }

    #[test]
    fn settings_switching_sections_preserves_the_invoker_and_width() {
        let mut ui = open(1280.);
        assert!(ui.input("width-wide", Input::Activate));
        assert!(ui.input("settings-inbox", Input::Activate));
        assert!(ui.node("inbox-unavailable").is_some());
        assert!(ui.input("settings-appearance", Input::Activate));
        assert!(ui.node("width-wide").unwrap().control.name().contains('✓'));
        assert!(ui.input("settings-inbox", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
    }

    #[test]
    fn settings_search_prioritizes_section_titles_and_normalizes_accents() {
        for width in [1100., 650.] {
            let mut ui = open(width);
            ui.dispatch(edit(Edit::Find));
            assert!(ui.input("settings-search", Input::Edit("appearance".into())));
            assert_eq!(
                ui.node(RESULTS).unwrap().selected,
                Some(APPEARANCE),
                "exact section title should beat a row keyword"
            );
            assert!(ui.input("settings-search", Input::Edit("  Appeárance  ".into())));
            assert_eq!(ui.node(RESULTS).unwrap().selected, Some(APPEARANCE));
            assert!(ui.input("settings-search", Input::Activate));
            assert_eq!(ui.take_focus(), Some("settings-appearance"));
            ui.dispatch(edit(Edit::Find));
            assert!(ui.input("settings-search", Input::Edit("  ＷＩＤＴＨ  chat ".into())));
            assert_eq!(ui.node(RESULTS).unwrap().selected, Some(CHAT_WIDTH));
            assert!(ui.input("settings-search", Input::Activate));
            assert_eq!(ui.take_focus(), Some("width-comfortable"));
        }
    }

    #[test]
    fn settings_search_wraps_clears_and_opens_the_selected_section() {
        for width in [1100., 650.] {
            let mut ui = open(width);
            assert!(ui.shortcut(
                Shortcut::character('f', false, false),
                Some("width-comfortable")
            ));
            assert_eq!(ui.take_focus(), Some("settings-search"));
            assert_eq!(ui.node("width-wide").is_none(), width < 768.);
            assert!(ui.input("settings-search", Input::Edit("a".into())));
            let first = ui.node("settings-results").unwrap().selected.unwrap();
            assert!(ui.input("settings-search", Input::Up));
            assert_ne!(ui.node("settings-results").unwrap().selected, Some(first));
            assert!(ui.input("settings-search", Input::Down));
            assert_eq!(ui.node("settings-results").unwrap().selected, Some(first));
            assert!(ui.input("settings-search", Input::Cancel));
            assert!(ui.node("settings-results").is_none());
            assert!(ui.node("settings-search").is_some());
            assert!(ui.input("settings-search", Input::Edit("nonexistent setting".into())));
            assert!(ui.node("settings-empty").is_some());
            assert!(!ui.input("settings-search", Input::Activate));
            assert!(ui.input("settings-clear-search", Input::Activate));
            assert_eq!(ui.take_focus(), Some("settings-search"));
            assert!(ui.input(
                "settings-search",
                Input::Edit("  GoOgLe    Calendar  ".into())
            ));
            assert!(ui.input("settings-search", Input::Activate));
            assert_eq!(ui.node("dock-title").unwrap().control.name(), "Inbox");
            assert!(ui.node("settings-results").is_none());
            assert!(ui.node("inbox-unavailable").is_some());
            assert!(ui.input("settings-close", Input::Activate));
            assert_eq!(ui.take_focus(), Some("draft"));
        }
    }

    #[test]
    fn settings_dialog_search_keeps_text_input_and_compact_navigation_separate() {
        let mut ui = open(1280.);
        assert!(ui.character('/', Some("width-comfortable")));
        assert_eq!(ui.take_focus(), Some("settings-search"));
        assert!(!ui.character('/', Some("settings-search")));
        assert!(ui.input("settings-search", Input::Edit("chat width".into())));
        ui.resize(650., 700.);
        assert!(ui.node("settings-search").is_some());
        assert!(ui.node("width-wide").is_none());
        assert!(ui.input("settings-search", Input::Activate));
        assert!(ui.node("width-wide").is_some());
        assert!(ui.input("settings-show-search", Input::Activate));
        assert!(ui.input("settings-search", Input::Cancel));
        assert!(ui.node("settings-show-search").is_some());
        assert_eq!(ui.take_focus(), Some("settings-show-search"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("draft"));
    }

    #[test]
    fn settings_arrow_navigation_moves_focus_without_activating_an_account() {
        let mut ui = open(1100.);
        assert!(ui.input("settings-appearance", Input::Activate));
        assert_eq!(ui.take_focus(), Some("settings-appearance"));
        let version = ui.revision();
        assert!(ui.input("settings-appearance", Input::Down));
        assert_eq!(ui.take_focus(), Some(keyboard::LINK));
        assert!(ui.input(keyboard::LINK, Input::Down));
        assert_eq!(ui.take_focus(), Some(code::PROJECTS_LINK));
        assert!(ui.input(code::PROJECTS_LINK, Input::Down));
        assert_eq!(ui.take_focus(), Some("settings-inbox"));
        assert!(ui.input("settings-inbox", Input::Down));
        assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
        assert!(ui.input("settings-diagnostics", Input::Down));
        assert_eq!(ui.take_focus(), Some(archive::LINK));
        assert!(ui.input(archive::LINK, Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-diagnostics"));
        assert!(ui.input("settings-diagnostics", Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-inbox"));
        assert!(ui.input("settings-inbox", Input::Up));
        assert_eq!(ui.take_focus(), Some(code::PROJECTS_LINK));
        assert!(ui.input(code::PROJECTS_LINK, Input::Up));
        assert_eq!(ui.take_focus(), Some(keyboard::LINK));
        assert!(ui.input(keyboard::LINK, Input::Up));
        assert_eq!(ui.take_focus(), Some("settings-appearance"));
        assert_eq!(ui.revision(), version);
        assert!(ui.node("width-wide").is_some());
        assert!(ui.node("inbox-unavailable").is_none());
        assert!(!ui.input("settings-close", Input::Up));
        assert!(ui.input("settings-inbox", Input::Activate));
        assert_eq!(ui.take_focus(), Some("settings-inbox"));
        assert!(ui.node("inbox-unavailable").is_some());
    }

    #[test]
    fn settings_dialog_matches_the_reference_breakpoints() {
        let mut ui = open(1280.);
        let compact = if cfg!(target_os = "macos") { 56. } else { 128. };
        for (width, inset, nav_width) in [
            (650., 24., compact),
            (767., 24., compact),
            (768., 40., 240.),
            (1280., 40., 240.),
            (1600., 160., 240.),
        ] {
            ui.resize(width, 900.);
            let dialog = ui.dialog_bounds().unwrap();
            assert_eq!(dialog.x, inset);
            let nav = ui.node("settings-inbox").unwrap().bounds;
            let title = ui.node("dock-title").unwrap().bounds;
            assert!(nav.x >= dialog.x && nav.x + nav.width <= dialog.x + nav_width + 1.);
            assert!(title.x >= dialog.x + nav_width);
            assert!(ui.node("width-wide").unwrap().bounds.width <= 704.);
            assert_eq!(ui.node("settings-show-search").is_some(), width < 768.);
            assert_eq!(ui.node("settings-search").is_some(), width >= 768.);
        }
    }
}

#[cfg(test)]
mod about_tests;
#[cfg(test)]
mod notifications_tests;
#[cfg(test)]
mod restore_tests;
