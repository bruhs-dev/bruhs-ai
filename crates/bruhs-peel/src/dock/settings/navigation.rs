use super::*;

const RAIL_LINK_WIDTH: u16 = 39;
const RAIL_RULE_GAP: u16 = 8;

fn rail_rule() -> View<Action> {
    column([
        spacer().height(RAIL_RULE_GAP),
        spacer()
            .height(1)
            .background(appearance::pane_border(appearance::sidebar())),
        spacer().height(RAIL_RULE_GAP),
    ])
    .gap(0)
    .width(RAIL_LINK_WIDTH)
    .height(2 * RAIL_RULE_GAP + 1)
}

impl Settings {
    pub(super) fn appearance_active(&self) -> bool {
        !self.voice
            && !self.diagnostics
            && self.sharing.is_none()
            && self.about.is_none()
            && self.notifications.is_none()
            && self.labs.is_none()
            && self.maintenance.is_none()
            && self.vault.is_none()
            && self.backup.is_none()
            && self.meetings.is_none()
            && self.environments.is_none()
            && self.devices.is_none()
            && self.plugins.is_none()
            && self.browser.is_none()
            && !self.providers
            && self.code.is_none()
    }
    pub(super) fn navigation(
        &self,
        compact: bool,
        dock: &Dock,
        height: f64,
        live: bool,
    ) -> View<Action> {
        let inbox = matches!(dock.overlay, Overlay::Inbox(_));
        let archived = dock.archived();
        let keyboard = dock.keyboard.is_some();
        let phone = dock.phone.available;
        let theme = appearance::theme();
        let rail = compact && !self.expanded;
        let grouped = if rail {
            cfg!(target_os = "macos")
        } else {
            height >= 410.
        };
        let header = if rail {
            column([button(SHOW, "Search", edit(Edit::Find))
                .height(30)
                .width(72)
                .icon(appearance::icon(icons::SEARCH, "").bytes)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.text[3])),
                        ..theme.body
                    },
                    ..Default::default()
                })])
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
        let current = std::cell::Cell::new(None);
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
                let icon = if rail {
                    appearance::icon(path, "").bytes
                } else {
                    voice::tinted(path, peel::Rgb::from_hex(palette.text[3]))
                };
                let item = if rail && cfg!(target_os = "macos") {
                    item.icon(icon).width(RAIL_LINK_WIDTH)
                } else if rail {
                    item.width(112).icon(icon)
                } else {
                    style.leading = true;
                    style.svg = Some(icon);
                    style.preserve_svg_color = true;
                    style.svg_size = Some(16);
                    style.svg_spacing = LINK_ICON_GAP;
                    style.text_padding = Some((LINK_INSET, 0));
                    item
                }
                .control_style(style);
                if active {
                    current.set(Some(key));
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
                !inbox && !archived && !keyboard && self.appearance_active(),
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
                if rail {
                    return rail_rule();
                }
                column([
                    spacer().height(GROUP_LABEL_TOP),
                    label(key, title)
                        .height(GROUP_LABEL_LINE)
                        .control_style(ControlStyle {
                            text: appearance::sidebar_label(),
                            line_height: Some(GROUP_LABEL_CENTERED_LINE),
                            ..Default::default()
                        }),
                ])
                .gap(0)
                .padding_xy(GROUP_LABEL_INSET, 0)
                .height(GROUP_LABEL_TOP + GROUP_LABEL_LINE)
            };
            let agents = |content: &mut Vec<View<Action>>| {
                if dock.runtimes.available() {
                    if grouped {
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
            };
            if cfg!(target_os = "macos") {
                agents(&mut content);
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
            if Offered::of(dock).has(DEVICES) {
                content.push(link(
                    "settings-devices",
                    "Devices",
                    icons::SMARTPHONE,
                    DEVICES,
                    self.devices.is_some(),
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
            if !cfg!(target_os = "macos") {
                agents(&mut content);
            }
            if grouped {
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
            if grouped {
                content.push(group("settings-connections", "Connections"));
            }
            content.push(link("settings-inbox", "Inbox", icons::INBOX, INBOX, inbox));
            if Offered::of(dock).has(ENVIRONMENTS) {
                content.push(link(
                    "settings-environments",
                    "Environments",
                    icons::SERVER,
                    ENVIRONMENTS,
                    self.environments.is_some(),
                ));
            }
            if phone || dock.trusted.available() {
                content.push(link(
                    sharing::LINK,
                    sharing::TITLE,
                    icons::SHIELD_CHECK,
                    SHARING,
                    self.sharing.is_some(),
                ));
            }
            if Offered::of(dock).has(VAULT) {
                content.push(link(
                    "settings-vault",
                    "Vault",
                    icons::LOCK_KEYHOLE,
                    VAULT,
                    self.vault.is_some(),
                ));
            }
            if cfg!(target_os = "macos") && live {
                content.push(link(
                    plugins::LINK,
                    plugins::TITLE,
                    icons::PLUG,
                    PLUGINS,
                    self.plugins.is_some(),
                ));
            }
            if Offered::of(dock).has(MEETINGS) {
                content.push(link(
                    "settings-meetings",
                    "Meetings",
                    icons::MIC,
                    MEETINGS,
                    self.meetings.is_some(),
                ));
            }
            if grouped {
                content.push(group("settings-application", "Application"));
            }
            if Offered::of(dock).has(MAINTENANCE) {
                content.push(link(
                    "settings-maintenance",
                    "Maintenance",
                    icons::WRENCH,
                    MAINTENANCE,
                    self.maintenance.is_some(),
                ));
            }
            if Offered::of(dock).has(BACKUP) {
                content.push(link(
                    "settings-backup",
                    "Backup",
                    icons::DOWNLOAD,
                    BACKUP,
                    self.backup.is_some(),
                ));
            }
            content.push(link(
                "settings-diagnostics",
                "Diagnostics",
                icons::ACTIVITY,
                DIAGNOSTICS,
                self.diagnostics,
            ));
            let archive = link(archive::LINK, "Archive", icons::ARCHIVE, ARCHIVED, archived);
            let last = content.len();
            if Offered::of(dock).has(LABS) {
                content.push(link(
                    "settings-labs",
                    "Labs",
                    icons::FLASK_CONICAL,
                    LABS,
                    self.labs.is_some(),
                ));
            }
            if dock.about.is_some() {
                content.push(link(
                    "settings-about",
                    "About",
                    icons::INFO,
                    ABOUT,
                    self.about.is_some(),
                ));
            }
            if cfg!(target_os = "macos") {
                content.push(archive);
            } else {
                content.insert(last, archive);
            }
        }
        let header = header.height(HEADER_HEIGHT).padding_xy(8, 6);
        let rule = spacer()
            .height(1)
            .background(appearance::pane_border(appearance::sidebar()));
        let links = column(content).padding(8).center_items().gap(2);
        let links = if self.query.trim().is_empty() {
            links
                .scroll_y_fit("settings-links-scroll")
                .scroll_label("Settings sections")
                .scroll_reveal(current.get())
                .quiet_scrollbar()
        } else {
            links
        };
        column([header, rule, links])
            .gap(0)
            .background(appearance::sidebar())
    }
}
