mod about;
mod browser;
pub(crate) mod code;
pub(crate) mod diagnostics;
mod dialog;
mod licenses;
pub(crate) mod meetings;
mod notifications;
pub(crate) mod providers;
mod restore;
mod reveal;
pub(crate) mod roles;
pub(super) use restore::button_while_customized as restore_button;
mod sharing;
mod themes;
pub(crate) mod trusted;
pub(crate) mod voice;
mod wrapping;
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
pub(super) const SHARING: u64 = 7;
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
pub(super) const PROVIDERS: u64 = 12;
const PROJECTS: u64 = 13;
const SOURCE_CONTROL: u64 = 14;
const WORKTREES: u64 = 15;
const TRUSTED: u64 = 16;
const WORD_WRAP: u64 = 17;
const BROWSER: u64 = 18;
const SCHEDULED: u64 = 19;
const THEME: u64 = 20;
const MEETINGS: u64 = 21;
const TYPEFACES: u64 = 28;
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
    Wrap(Option<bool>),
    Browser(browser::Change),
    Meetings(meetings::Change),
    Theme(themes::Change),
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
    Trusted(trusted::Change),
    Roles(roles::Change),
}

fn edit(change: Edit) -> Action {
    action(Event::Preferences(change))
}

#[derive(Clone, Copy)]
struct Offered {
    scheduled: bool,
    meetings: bool,
    about: bool,
    phone: bool,
    voice: bool,
    runtimes: bool,
    code: bool,
    trusted: bool,
    roles: bool,
}

impl Offered {
    fn of(dock: &super::Dock) -> Self {
        Self {
            scheduled: dock.automations.host.is_some(),
            meetings: cfg!(target_os = "macos") && dock.meetings.loaded,
            about: dock.about.is_some(),
            phone: dock.phone.available,
            voice: dock.voice.available(),
            runtimes: dock.runtimes.available(),
            code: dock.code.available(),
            trusted: dock.trusted.available(),
            roles: false,
        }
    }

    fn has(self, id: u64) -> bool {
        match id {
            reveal::ROLES => self.runtimes && self.roles,
            id if reveal::is_row(id) => self.has(reveal::page_of(id)),
            ABOUT | LICENSES => self.about,
            SCHEDULED => self.scheduled,
            MEETINGS => self.meetings,
            BROWSER | THEME | TYPEFACES => cfg!(target_os = "macos"),
            SHARING => self.phone || self.trusted,
            VOICE => self.voice,
            PROVIDERS => self.runtimes,
            SOURCE_CONTROL | WORKTREES => self.code,
            TRUSTED => self.trusted,
            _ => true,
        }
    }
}

#[derive(Default)]
pub(super) struct Settings {
    pub(super) expanded: bool,
    choosing_theme: Option<crate::appearance::choices::Field>,
    query: String,
    results: Rows,
    about: Option<AboutPage>,
    diagnostics: bool,
    sharing: Option<sharing::Page>,
    providers: bool,
    browser: Option<browser::Page>,
    meetings: Option<meetings::Page>,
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
            (SCHEDULED,"Scheduled tasks","Agent workflows","automations schedule recurring jobs prompt"),
            (BROWSER, "Browser", "Browser", "preview links search engine default profile page zoom appearance viewport recording frame rate fps key presses mouse clicks holds"),
            (MEETINGS,"Meetings","Meetings","recording transcription speakers people whisper diarize transcription provider final transcript live preview server model auto record calendar meetings minimum attendees stop after the event ends ask before recording detect audio activity excluded from auto recording separate remote max speakers read participant names from video link voices across meetings linking threshold save notes by speaker"),
            trusted::search_entry(),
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
            (TYPEFACES,"Interface font","Appearance","font fonts separate shared code prompt terminal typeface typography"),
            (THEME,"Color scheme","Appearance","system light dark theme themes pandan blueberry persimmon mangosteen"),
            (WORD_WRAP, "Word wrap", "Appearance", "code diffs previews line wrapping"),
            (
                PROVIDERS,
                providers::TITLE,
                providers::TITLE,
                "agents runtimes enable disable health check refresh interval",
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
            .chain(reveal::entries())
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
                    && self.meetings.is_none()
                    && self.browser.is_none()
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
            if cfg!(target_os = "macos") {
                content.push(link(
                    browser::LINK,
                    "Browser",
                    icons::GLOBE,
                    BROWSER,
                    self.browser.is_some(),
                ));
            }
            if Offered::of(dock).has(MEETINGS) {
                content.push(link(
                    "settings-meetings",
                    "Meetings",
                    icons::CALENDAR,
                    MEETINGS,
                    self.meetings.is_some(),
                ));
            }
            if dock.automations.host.is_some() {
                content.push(link(
                    "settings-scheduled",
                    "Scheduled tasks",
                    icons::CLOCK,
                    SCHEDULED,
                    false,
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
            if phone || dock.trusted.available() {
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
        #[cfg(target_os = "macos")]
        if let Edit::Browser(browser::Change::Removed(id, result)) = change {
            return self.browser_removed(id, result, cx);
        }
        if let Edit::Code(event) = change {
            return self.code_edit(*event, cx);
        }
        if let Edit::Trusted(event) = change {
            return self.trusted_edit(event, cx);
        }
        if let Edit::Roles(event) = change {
            return self.roles_edit(event, cx);
        }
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
        let offered = Offered {
            roles: self.live.is_some(),
            ..Offered::of(&self.dock)
        };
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
            Edit::Wrap(wrap) => self.set_word_wrap(wrap, cx),
            Edit::Browser(event) => self.edit_browser(event, cx),
            Edit::Theme(event) => self.theme_event(event, cx),
            Edit::Meetings(event) => self.edit_meetings(event, cx),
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
            Edit::CancelRestore
            | Edit::ConfirmRestore
            | Edit::Notifications(_)
            | Edit::Code(_)
            | Edit::Trusted(_)
            | Edit::Roles(_) => {}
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
                if reveal::is_row(id) {
                    if inbox {
                        self.dock.inbox.back(cx);
                    }
                    return self.reveal_row(id, origin, cx);
                }
                match id {
                    SCHEDULED => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.dock.overlay = Overlay::Closed;
                        self.open_automations(true, cx);
                    }
                    MEETINGS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.dock.settings = Settings {
                            meetings: Some(meetings::Page::default()),
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        cx.focus_first_available(vec!["meetings-provider", "settings-meetings"]);
                    }
                    BROWSER => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_browser_settings(origin, cx);
                    }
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
                    SHARING | TRUSTED => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        *settings = Settings {
                            sharing: Some(settings.sharing.take().unwrap_or_default()),
                            ..Default::default()
                        };
                        self.dock.overlay = Overlay::Settings(origin);
                        self.dock.trusted.update(None, cx);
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
                    APPEARANCE | CHAT_WIDTH | WORD_WRAP | THEME | TYPEFACES => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.show_appearance(origin, cx);
                        if id == TYPEFACES {
                            cx.focus("settings-font-interface");
                        } else if id == THEME {
                            cx.focus("theme-scheme");
                        } else if id == WORD_WRAP {
                            cx.focus(self.wrap_key());
                        } else if id == APPEARANCE {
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
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod about_tests;
#[cfg(test)]
mod notifications_tests;
#[cfg(test)]
mod restore_tests;
