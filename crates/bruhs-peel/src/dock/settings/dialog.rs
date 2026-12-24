use super::*;

fn lowered(crumb: View<Action>) -> View<Action> {
    column([spacer().height(CRUMB_DROP), crumb])
        .gap(0)
        .height(BREADCRUMB_LINE + CRUMB_DROP)
}

fn sized(view: View<Action>) -> (View<Action>, f64) {
    let height = view.natural_height();
    (view, height)
}

impl Sidebar {
    fn appearance_settings(&self, width: f64) -> View<Action> {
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
                    leading: !cfg!(target_os = "macos"),
                    accessibility_label: Some(format!(
                        "Chat width, {name}{}",
                        if selected { ", selected" } else { "" }
                    )),
                    ..Default::default()
                })
                .background(if selected {
                    theme.selection
                } else {
                    theme.surface
                })
                .corner_radius(8)
        });
        let mut sections = Vec::new();
        if cfg!(target_os = "macos") {
            let heading = parts::title("width-heading", "Chat width");
            let widths = if width >= 500. {
                row([heading, row(buttons).gap(4).width(390)])
                    .gap(8)
                    .center_items()
                    .height(36)
            } else {
                column([heading, column(buttons).gap(4).height(116)])
                    .gap(4)
                    .height(148)
            };
            let s = &parts::page_style(width);
            let mut interface = vec![
                self.contrast_row(s),
                #[cfg(target_os = "macos")]
                self.zoom_row(s),
            ];
            interface.extend(self.wrap_rows(s));
            return parts::page(vec![
                sized(self.theme_settings(width)),
                parts::section(
                    "interface-heading",
                    "Interface",
                    parts::card(interface, s),
                    s,
                ),
                parts::unnamed(self.font_settings(width, s)),
                sized(parts::ruled(vec![
                    (self.theme_defaults(width - 32.), 12),
                    (themes::palette::manage(), 12),
                    (widths, 12),
                ])),
            ]);
        }
        sections.extend([
            label("width-heading", "Chat width").height(28),
            column(buttons)
                .padding(8)
                .gap(4)
                .background(theme.surface)
                .corner_radius(12)
                .height(132),
            self.wrap_settings(),
        ]);
        column(sections).gap(8)
    }

    pub(in crate::dock) fn settings_dialog(&self, bounds: Rect) -> Dialog<Action> {
        let theme = appearance::theme();
        if let Some(dialog) = self
            .linked_devices_page()
            .and_then(|page| page.workspace(bounds, self))
        {
            return dialog;
        }
        let compact = bounds.width < 768.;
        if !(compact && self.dock.settings.expanded) {
            if let Some(mut dialog) = self
                .linked_devices_page()
                .and_then(|page| page.scheduled_workspace(bounds))
            {
                let rail = if compact { 56 } else { 240 };
                let nav = self.dock.settings.navigation(
                    compact,
                    &self.dock,
                    bounds.height - 44.,
                    self.live.is_some(),
                );
                let sidebar = column([spacer().height(44), nav])
                    .gap(0)
                    .background(appearance::sidebar())
                    .width(rail - 1);
                let divider = spacer()
                    .width(1)
                    .background(appearance::pane_border(appearance::sidebar()));
                dialog.body = row([sidebar, divider, dialog.body]).gap(0);
                return dialog;
            }
        }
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
        if let Some(editor) = settings
            .custom_provider
            .as_ref()
            .filter(|_| settings.providers && matches!(self.dock.overlay, Overlay::Settings(_)))
        {
            return editor.dialog(bounds);
        }
        if let Some(dialog) = self.project_settings_dialog(bounds) {
            return dialog;
        }
        if let Some(editor) = settings
            .palette
            .as_ref()
            .filter(|_| matches!(self.dock.overlay, Overlay::Settings(_)))
        {
            return editor.dialog(bounds, &self.layout.themes);
        }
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
        let sharing = settings
            .sharing
            .as_ref()
            .filter(|_| phone.available || self.dock.trusted.available());
        let nav = settings.navigation(compact, &self.dock, height, self.live.is_some());
        let about = settings.about.as_ref().zip(self.dock.about.as_ref());
        let browsing = about.is_some_and(|(page, _)| page.browser.is_some());
        let voice_page = settings.voice && self.dock.voice.available();
        let close = if let Some(back) = keyboard.and_then(keyboard::Keyboard::cancel) {
            back
        } else if let Some(back) = settings.labs.as_ref().and_then(labs::Page::back) {
            back
        } else if let Some(back) = settings
            .maintenance
            .as_ref()
            .and_then(maintenance::Page::back)
        {
            back
        } else if let Some(back) = settings
            .vault
            .as_deref()
            .and_then(|page| page.back(&self.dock.vault))
        {
            back
        } else if let Some(back) = settings.backup.as_deref().and_then(backup::Page::back) {
            back
        } else if let Some(back) = settings.meetings.as_ref().and_then(meetings::Page::back) {
            back
        } else if let Some(back) = settings
            .environments
            .as_deref()
            .and_then(environments::Page::back)
        {
            back
        } else if let Some(back) = settings.plugins.as_deref().and_then(plugins::Page::back) {
            back
        } else if let Some(back) = settings.devices.as_deref().and_then(devices::Page::back) {
            back
        } else if settings.wrap_open {
            edit(Edit::WrapMenu(wrapping::Change::Close))
        } else if settings.choosing_theme.is_some() {
            edit(Edit::Theme(themes::Change::Close))
        } else if alerts.is_some_and(|page| page.choosing) {
            edit(Edit::Notifications(notifications::Change::Close))
        } else if settings
            .browser
            .as_ref()
            .is_some_and(browser::Page::choosing)
        {
            edit(Edit::Browser(browser::Change::Close))
        } else if let Some(detail) = settings.project.as_deref() {
            detail.back()
        } else if settings.code.is_some() && self.dock.code.choosing() {
            code::change(code::Change::Dismiss)
        } else if settings.providers && self.dock.roles.choosing.is_some() {
            roles::change(roles::Change::Dismiss)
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
            } else if settings.labs.is_some() {
                "Labs"
            } else if settings.maintenance.is_some() {
                "Maintenance"
            } else if settings.vault.is_some() {
                "Vault"
            } else if settings.backup.is_some() {
                "Backup"
            } else if settings.meetings.is_some() {
                "Meetings"
            } else if settings.environments.is_some() {
                "Environments"
            } else if settings.plugins.is_some() {
                plugins::TITLE
            } else if settings.devices.is_some() {
                "Devices"
            } else if settings.browser.is_some() {
                "Browser"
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
                alerts.map_or_else(
                    || spacer().width(0),
                    |_| {
                        let fixed = CRUMB_INSET + CRUMB_ROOT_WIDTH + CARET + CRUMB_GAP;
                        let close = CLOSE_SLOT + CLOSE_INSET;
                        let letters = u16::try_from(title.chars().count()).unwrap_or(u16::MAX);
                        let name = f64::from(letters) * 13. * 0.62;
                        let room = width - 2. - f64::from(rail + fixed + close) - name;
                        self.restore_device_button(compact, room)
                    },
                ),
                column([button("settings-close", "Close", close.clone())
                    .height(28)
                    .width(68)
                    .icon(appearance::icon(icons::CLOSE, "").bytes)])
                .gap(0)
                .center_items()
                .height(28)
                .width(CLOSE_SLOT),
                spacer().width(CLOSE_INSET),
            ])
            .center_items()
            .gap(0)
            .height(HEADER_HEIGHT);
            let rule = spacer()
                .height(1)
                .background(appearance::pane_border(theme.window));
            let padding = if height < 520. { 6 } else { PAGE_PADDING };
            let horizontal = if cfg!(target_os = "macos") {
                PAGE_GUTTER
            } else if compact {
                12
            } else {
                20
            };
            let page_width =
                (width - 2. - f64::from(rail) - 2. * f64::from(horizontal)).clamp(0., 704.);
            let page_height = height - 2. - f64::from(HEADER_HEIGHT) - 1. - 2. * f64::from(padding);
            let mut lifted = None;
            let page = if keyboard.is_some() {
                let area = height - 2. - f64::from(HEADER_HEIGHT) - 1.;
                self.keyboard_page(area, page_width, horizontal, padding)
            } else if archived {
                self.archive_view()
            } else if inbox {
                self.dock.inbox.view(page_height)
            } else if let Some(page) = sharing {
                let (page, scroll) = self.access_page(page, page_width, page_height);
                lifted = scroll;
                page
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
                if self.dock.diagnostics.has_receivers() {
                    lifted = Some(("diagnostics-scroll", "Diagnostics"));
                }
                self.dock.diagnostics.view()
            } else if let Some(page) = alerts {
                #[cfg(target_os = "macos")]
                {
                    lifted = Some(("settings-notifications-scroll", "Notifications"));
                }
                self.notifications_page(page, page_width)
            } else if voice_page {
                if self.dock.voice.scrolls() {
                    lifted = Some(("settings-voice-scroll", voice::TITLE));
                }
                self.voice_page(page_width)
            } else if settings.providers {
                let (page, scroll) = self.providers_page(page_width);
                lifted = scroll;
                page
            } else if let Some(page) = &settings.labs {
                lifted = Some(("settings-labs-scroll", "Labs"));
                page.view(self)
            } else if let Some(page) = &settings.maintenance {
                lifted = Some(("settings-maintenance-scroll", "Maintenance"));
                page.view(self)
            } else if let Some(page) = &settings.vault {
                lifted = Some(("settings-vault-scroll", "Vault"));
                page.view(&self.dock.vault, page_width)
            } else if let Some(page) = &settings.backup {
                lifted = Some(("settings-backup-scroll", "Backup"));
                page.view(&self.dock.backup, page_width)
            } else if let Some(page) = &settings.meetings {
                lifted = Some(("settings-meetings-scroll", "Meeting preferences"));
                page.view(self, page_width)
            } else if let Some(page) = &settings.environments {
                lifted = Some(("settings-environments-scroll", "Remote environments"));
                page.view(&self.dock, page_width)
            } else if let Some(page) = &settings.plugins {
                lifted = Some(("settings-plugins-scroll", plugins::TITLE));
                page.view(&self.dock.plugins, page_width)
            } else if let Some(page) = &settings.devices {
                lifted = Some(("settings-devices-scroll", "Device settings"));
                page.view(self)
            } else if let Some(page) = &settings.browser {
                lifted = Some(("settings-browser-scroll", "Browser settings"));
                page.view(self, page_width)
            } else if let Some(page) = settings.code {
                if settings.project.is_some() {
                    lifted = Some(("settings-checkout-scroll", "Project settings"));
                } else if cfg!(target_os = "macos") {
                    lifted = Some(("settings-code-scroll", page.title()));
                }
                self.code_page(page, page_width)
            } else {
                lifted = Some(("appearance-scroll", "Appearance"));
                self.appearance_settings(page_width)
            };
            let body = if keyboard.is_some() {
                page
            } else {
                let body = column([page.width(704)])
                    .center_items()
                    .padding_xy(horizontal, padding);
                match lifted {
                    Some((key, name)) => body.scroll_y_fit(key).scroll_label(name),
                    None => body,
                }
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
