mod about;
pub(crate) mod backup;
mod browser;
pub(crate) mod code;
pub mod devices;
pub(crate) mod diagnostics;
mod dialog;
pub(crate) mod environments;
pub(crate) mod labs;
mod licenses;
pub(crate) mod maintenance;
pub(crate) mod meetings;
mod navigation;
pub(super) mod notifications;
mod parts;
pub mod plugins;
pub(crate) mod providers;
mod restore;
mod reveal;
pub(crate) mod roles;
pub(super) use environments::shortcuts::status as linked_status;
pub(super) use restore::button_while_customized as restore_button;
mod sharing;
mod themes;
pub(crate) mod trusted;
pub(crate) mod vault;
pub(crate) mod voice;
mod wrapping;
#[cfg(target_os = "macos")]
pub(crate) mod zoom;
use super::*;
use bruhs_models::logic::settings_search;
use peel::{input, Rgb, TextStyle};

#[derive(Default)]
pub(crate) struct OwnerServices {
    pub(crate) environments: Option<Arc<dyn crate::EnvironmentHost>>,
    pub(crate) backup: Option<Arc<dyn crate::BackupHost>>,
    pub(crate) receivers: Option<Arc<dyn diagnostics::ReceiverHost>>,
    pub(crate) vault: Option<Arc<dyn crate::VaultHost>>,
    pub(crate) accounts: Option<Arc<dyn crate::AccountHost>>,
}

const SEARCH: Key = "settings-search";
const RESULTS: Key = "settings-results";
const SHOW: Key = "settings-show-search";
const APPEARANCE: u64 = 1;
const CHAT_WIDTH: u64 = 2;
const INBOX: u64 = 3;
const PLUGINS: u64 = 33;
const ARCHIVED: u64 = 4;
const KEYBOARD: u64 = 5;
const VAULT: u64 = 31;
const ENVIRONMENTS: u64 = 32;
const BACKUP: u64 = 30;
const DIAGNOSTICS: u64 = 6;
pub(super) const SHARING: u64 = 7;
const HEADER_HEIGHT: u16 = 43;
const BREADCRUMB_LINE: u16 = 20;
const CRUMB_INSET: u16 = 18;
const CRUMB_ROOT_WIDTH: u16 = 69;
const CRUMB_GAP: u16 = 6;
const CRUMB_DROP: u16 = 5;
const CARET: u16 = 12;
const CLOSE_INSET: u16 = 10;
const CLOSE_SLOT: u16 = if cfg!(target_os = "macos") { 29 } else { 69 };
const PAGE_PADDING: u16 = 20;
const PAGE_GUTTER: u16 = 24;
const GROUP_LABEL_TOP: u16 = 14;
const GROUP_LABEL_LINE: u16 = 16;
const GROUP_LABEL_CENTERED_LINE: f64 = 14.;
const GROUP_LABEL_INSET: u16 = 6;
const SEARCH_HEIGHT: u16 = 30;
const SEARCH_RADIUS: u16 = 8;
const SEARCH_INSET: u16 = 9;
const SEARCH_ICON: u16 = 14;
const SEARCH_ICON_GAP: u16 = 4;
const SEARCH_TEXT: u16 = 13;
const SEARCH_TEXT_TOP: u16 = 6;
const LINK_INSET: u16 = 9;
const LINK_ICON_GAP: u16 = 6;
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
const CONTRAST: u64 = 34;
const ZOOM: u64 = 35;
const BROWSER: u64 = 18;
pub(super) const DEVICES: u64 = 29;
const SCHEDULED: u64 = 19;
const THEME: u64 = 20;
const LABS: u64 = 23;
const MAINTENANCE: u64 = 22;
pub(super) const MEETINGS: u64 = 21;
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
    WrapMenu(wrapping::Change),
    Browser(browser::Change),
    Environments(Box<environments::Change>),
    Plugins(plugins::Change),
    Devices(devices::Change),
    Labs(labs::Change),
    Maintenance(maintenance::Change),
    Vault(vault::Change),
    Backup(backup::Change),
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
    devices: bool,
    scheduled: bool,
    maintenance: bool,
    meetings: bool,
    about: bool,
    phone: bool,
    voice: bool,
    runtimes: bool,
    code: bool,
    trusted: bool,
    live: bool,
}

impl Offered {
    fn of(dock: &super::Dock) -> Self {
        Self {
            devices: cfg!(target_os = "macos") && dock.devices.is_some(),
            scheduled: dock.automations.host.is_some(),
            maintenance: cfg!(target_os = "macos") && dock.maintenance.loaded,
            meetings: cfg!(target_os = "macos") && dock.meetings.loaded,
            about: dock.about.is_some(),
            phone: dock.phone.available,
            voice: dock.voice.available(),
            runtimes: dock.runtimes.available(),
            code: dock.code.available(),
            trusted: dock.trusted.available(),
            live: false,
        }
    }

    fn has(self, id: u64) -> bool {
        match id {
            reveal::ROLES => self.runtimes && self.live,
            PLUGINS => cfg!(target_os = "macos") && self.live,
            id if reveal::is_row(id) => self.has(reveal::page_of(id)),
            ABOUT | LICENSES => self.about,
            DEVICES => self.devices,
            SCHEDULED => self.scheduled,
            LABS | MAINTENANCE => self.maintenance,
            MEETINGS => self.meetings,
            VAULT | ENVIRONMENTS | BACKUP | BROWSER | THEME | TYPEFACES | CONTRAST | ZOOM => {
                cfg!(target_os = "macos")
            }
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
    palette: Option<Box<themes::palette::Editor>>,
    choosing_theme: Option<crate::appearance::choices::Field>,
    wrap_open: bool,
    sliding: bool,
    theme_page: usize,
    fonts_open: bool,
    query: String,
    results: Rows,
    about: Option<AboutPage>,
    diagnostics: bool,
    sharing: Option<sharing::Page>,
    providers: bool,
    custom_provider: Option<Box<providers::acp::Editor>>,
    pub(super) browser: Option<browser::Page>,
    pub(super) plugins: Option<Box<plugins::Page>>,
    pub(super) devices: Option<Box<devices::Page>>,
    labs: Option<labs::Page>,
    maintenance: Option<maintenance::Page>,
    vault: Option<Box<vault::Page>>,
    pub(super) environments: Option<Box<environments::Page>>,
    backup: Option<Box<backup::Page>>,
    meetings: Option<meetings::Page>,
    restoring: bool,
    notifications: Option<notifications::Page>,
    pub(super) voice: bool,
    code: Option<code::Page>,
    project: Option<Box<code::projects::Detail>>,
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
    pub(super) fn shows_environments(&self) -> bool {
        self.environments.is_some()
    }

    pub(super) fn leave_about(&mut self, cx: &mut Context<Action>) {
        self.vault = None;
        self.environments = None;
        self.backup = None;
        if self.plugins.take().is_some() {
            cx.cancel(plugins::LOAD);
        }
        if self.about.take().is_some() {
            cx.cancel(NOTICES);
            cx.cancel(SITE);
        }
    }

    fn expand_search(&mut self) {
        if let Some(vault) = &mut self.vault {
            vault.hide_form();
        }
        if let Some(page) = &mut self.plugins {
            page.hide_sensitive();
        }
        if let Some(backup) = &mut self.backup {
            backup.hide_form();
        }
        self.expanded = true;
    }

    fn search(
        &mut self,
        query: String,
        shortcuts: &keyboard::Shortcuts,
        offered: Offered,
        cx: &mut Context<Action>,
    ) {
        self.expand_search();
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
            (ENVIRONMENTS,"Environments","Environments","remote environments SSH alias user host forwarding local port timeout connect disconnect"),
            (DEVICES,"Devices","Devices","thread agent device access permissions scan local iOS Apple simulator Android emulator start stop remote gateway Simlock hosts leases policy"),
            (BROWSER, "Browser", "Browser", "preview links search engine default profile page zoom appearance viewport recording frame rate fps key presses mouse clicks holds"),
            (LABS,"Labs","Labs","experimental guest links suggest next prompt suggestions simlock device hosts reuse worktree files checkout cache"),
            (MAINTENANCE,"Maintenance","Maintenance","agent work prevent sleep while threads run keep awake cleanup rotated log retention browser capture retention delete expired logs"),
            (VAULT,"Vault","Vault","saved credentials encrypted login key password manager one-time code totp keychain 1password bitwarden secret providers agent variables"),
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
                if cfg!(target_os="macos") {"resource usage cpu memory disk read write process tree OpenTelemetry export OTLP HTTP receiver traces metrics logs"} else {"resource usage cpu memory disk read write process tree"},
            ),
            (
                CHAT_WIDTH,
                "Chat width",
                "Appearance",
                "comfortable wide full",
            ),
            (APPEARANCE, "Appearance", "Appearance", "display"),
            (TYPEFACES,"Interface font","Appearance","font fonts separate shared code prompt terminal typeface typography"),
            (THEME,"Color scheme","Appearance","system light dark theme themes custom palette editor background accent pandan blueberry persimmon mangosteen"),
            (ZOOM, "Zoom", "Appearance", "window zoom actual size scale"),
            (CONTRAST, "Contrast", "Appearance", "interface colors"),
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
            (BACKUP,"Backup","Backup","restore choose file password encrypted archive keychain saved logins keys app tokens meeting audio browser sign-ins bruhsbak"),
            (
                KEYBOARD,
                keyboard::TITLE,
                keyboard::TITLE,
                "keybindings shortcuts record hotkeys restore defaults reset",
            ),
            (PLUGINS,plugins::TITLE,plugins::TITLE,"apps plugin token keychain account grants access connect github slack stripe linear figma cloudflare"),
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
            && self.settings.palette.is_none()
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
        if cfg!(target_os = "macos") {
            cx.focus(self.scheme_key());
        } else {
            self.focus_width(cx);
        }
    }

    fn focus_width(&self, cx: &mut Context<Action>) {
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
        if let Edit::Diagnostics(diagnostics::Change::Receiver(event)) = change {
            let visible =
                self.dock.settings.diagnostics && matches!(self.dock.overlay, Overlay::Settings(_));
            return self.dock.diagnostics.receiver(event, visible, cx);
        }
        if let Edit::Labs(event) = change {
            return self.edit_labs(event, cx);
        }
        if let Edit::Vault(event) = change {
            return self.edit_vault(event, cx);
        }
        if let Edit::Environments(event) = change {
            return self.edit_environments(*event, cx);
        }
        if let Edit::Plugins(event) = change {
            return self.edit_plugins(event, cx);
        }
        if let Edit::Backup(event) = change {
            return self.edit_backup(event, cx);
        }
        if let Edit::Maintenance(event) = change {
            return self.edit_maintenance(event, cx);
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
        #[cfg(target_os = "macos")]
        if let Edit::Notifications(notifications::Change::Agents(event)) = change {
            return self.agent_notifications(event, cx);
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
            live: self.live.is_some(),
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
            Edit::WrapMenu(change) => self.wrap_event(change, cx),
            Edit::Devices(event) => self.edit_devices(event, cx),
            Edit::Browser(event) => self.edit_browser(event, cx),
            Edit::Theme(event) => self.theme_event(event, cx),
            Edit::Labs(_)
            | Edit::Plugins(_)
            | Edit::Environments(_)
            | Edit::Vault(_)
            | Edit::Backup(_)
            | Edit::Maintenance(_) => {
                unreachable!()
            }
            Edit::Meetings(event) => self.edit_meetings(event, cx),
            Edit::Restore => {
                if self
                    .dock
                    .keyboard
                    .as_ref()
                    .is_some_and(|page| page.cancel().is_none())
                    && self.dock.shortcut_links.computers().is_empty()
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
                settings.expand_search();
                cx.focus(SEARCH);
            }
            Edit::Clear => {
                let shown = self.dock.shortcut_links.shown(&self.keybindings);
                settings.search(String::new(), shown, offered, cx);
                cx.focus(SEARCH);
            }
            Edit::Collapse => {
                settings.expanded = false;
                cx.focus(SHOW);
            }
            Edit::Query(q) => {
                let shown = self.dock.shortcut_links.shown(&self.keybindings);
                settings.search(q, shown, offered, cx);
            }
            Edit::Section(id) => {
                if !settings.query.trim().is_empty() && settings.results.position(id).is_none() {
                    return;
                }
                if !offered.has(id) {
                    return;
                }
                if settings
                    .devices
                    .as_deref_mut()
                    .is_some_and(|page| page.review_navigation(edit(Edit::Section(id)), cx))
                {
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
                    LABS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_labs(origin, cx);
                    }
                    MAINTENANCE => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_maintenance(origin, cx);
                    }
                    VAULT => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_vault(origin, cx);
                    }
                    BACKUP => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_backup(origin, cx);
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
                    ENVIRONMENTS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_environments(origin, cx);
                    }
                    DEVICES => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_device_settings(origin, cx);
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
                        #[cfg(target_os = "macos")]
                        self.open_notifications(origin, cx);
                        #[cfg(not(target_os = "macos"))]
                        {
                            *settings = Settings {
                                notifications: Some(notifications::Page::default()),
                                ..Default::default()
                            };
                            self.dock.overlay = Overlay::Settings(origin);
                            cx.focus(notifications::LINK);
                        }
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
                    APPEARANCE | CHAT_WIDTH | WORD_WRAP | THEME | TYPEFACES | CONTRAST | ZOOM => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.show_appearance(origin, cx);
                        if id == CHAT_WIDTH {
                            self.focus_width(cx);
                        } else if id == TYPEFACES {
                            self.dock.settings.fonts_open = true;
                            cx.focus("settings-font-interface");
                        } else if id == THEME {
                            cx.focus(self.scheme_key());
                        } else if id == ZOOM {
                            #[cfg(target_os = "macos")]
                            cx.focus(self.zoom_key());
                        } else if id == CONTRAST {
                            cx.focus(themes::contrast::SLIDER);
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
                    PLUGINS => {
                        if inbox {
                            self.dock.inbox.back(cx);
                        }
                        self.open_plugins(origin, cx);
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
