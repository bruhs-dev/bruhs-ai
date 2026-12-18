use super::*;

impl Workspace {
    pub(super) fn changed_device_settings(&self, cx: &App) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if self.appearance.scheme != appearance::ColorScheme::default()
            || self.custom_themes.has_selection()
            || self.appearance.light_theme != Default::default()
            || self.appearance.dark_theme != Default::default()
        {
            changed.push("Theme");
        }
        if self.snapshots != Default::default() {
            changed.push("SnapShots");
        }
        if self.fonts != Default::default() {
            changed.push("Fonts");
        }
        if self.appearance.contrast != 100 {
            changed.push("Contrast");
        }
        if self.appearance.panel_duration_ms != 0 {
            changed.push("Panel animations");
        }
        if self.appearance.glass_opacity != 100 {
            changed.push("Glass opacity");
        }
        if self.appearance.thread_details != Default::default() {
            changed.push("Thread details");
        }
        if !self.appearance.effort_label {
            changed.push("Effort display");
        }
        if !self.appearance.render_math {
            changed.push("Render math");
        }
        if crate::views::browser_preferences::BrowserPreferences::get(cx).has_changed_settings() {
            changed.push("Browser preferences");
        }
        if self.dictation_prefs.has_changed_settings() {
            changed.push("Voice preferences");
        }
        if self.diff_panel.read(cx).prefs != Default::default() {
            changed.push("Diff preferences");
        }
        if self.screen_reader != Default::default() {
            changed.push("Screen reader preferences");
        }
        if !self.composer_rich_text {
            changed.push("Rich text composer");
        }
        if self.send_shortcut != SendShortcut::default() {
            changed.push("Send shortcut");
        }
        if self.thread_notifications.mode != thread_notifications::NotificationMode::Off {
            changed.push("Thread notifications");
        }
        if self.thread_notifications.in_app {
            changed.push("In-app notifications");
        }
        if self.chat_width != ChatWidth::default() {
            changed.push("Chat width");
        }
        if !crate::zoom::is_default(self.zoom) {
            changed.push("Zoom");
        }
        if self.access_preferences != Default::default() {
            changed.push("Sharing & access");
        }
        if self.device_preferences.policy != Default::default() {
            changed.push("Device access policy");
        }
        if self.environment_sharing != Default::default() {
            changed.push("Environment sharing");
        }
        changed
    }

    pub(super) fn confirm_restore_device_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let changed = self.changed_device_settings(cx);
        if changed.is_empty() {
            return;
        }
        let language = self.ui_language();
        let detail = format!(
            "{} {}",
            language.text("Restore these device preferences to their defaults?"),
            changed
                .into_iter()
                .map(|key| language.text(key))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let answer = window.prompt(
            gpui::PromptLevel::Info,
            language.text("Restore device defaults?"),
            Some(&detail),
            &[
                gpui::PromptButton::Cancel(language.text("Cancel").into()),
                gpui::PromptButton::Ok(language.text("Restore defaults").into()),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(1) {
                let _ = this.update_in(cx, |this, window, cx| {
                    Arc::make_mut(&mut this.custom_themes).reset_selection();
                    this.appearance = Default::default();
                    this.system_language = language::Language::system();
                    this.refresh_language_ui(window, cx);
                    this.snapshots = Default::default();
                    this.sync_capture_shortcut(cx);
                    this.fonts = Default::default();
                    this.diff_panel
                        .update(cx, |p, cx| p.set_default_wrap(None, cx));
                    this.apply_device_appearance(window, cx);
                    cx.default_global::<crate::views::browser_preferences::BrowserPreferences>()
                        .restore_defaults();
                    this.refresh_viewport_fields(window, cx);
                    this.browser_search_url_input
                        .update(cx, |field, cx| field.set_value("", window, cx));
                    this.dictation_prefs.restore_defaults();
                    this.voice_cleanup_fields.reset(window, cx);
                    this.voice_model_input
                        .update(cx, |field, cx| field.set_value("", window, cx));
                    this.composer_rich_text = true;
                    this.send_shortcut = Default::default();
                    this.screen_reader = Default::default();
                    this.diff_panel.update(cx, |panel, cx| {
                        panel.set_preferences(Default::default(), cx)
                    });
                    if this.diff_panel_visible {
                        this.sync_diff_panel_project(cx);
                    }
                    this.chat_width = ChatWidth::default();
                    this.stamp_run_prefs_on_threads(cx);
                    this.thread_notifications = Default::default();
                    this.access_preferences = Default::default();
                    this.device_preferences.policy = Default::default();
                    this.environment_sharing = Default::default();
                    this.set_zoom(crate::zoom::DEFAULT, window, cx);
                });
            }
        })
        .detach();
    }

    pub(super) fn installed_app_version(&self, cx: &Context<'_, Self>) -> String {
        // The packaged release version is the one updates compare.
        self.updates
            .read(cx)
            .report
            .as_ref()
            .and_then(|report| report.installed_release().map(str::to_owned))
            .unwrap_or_else(|| {
                let release = env!("BRUHS_RELEASE_VERSION");
                if release.is_empty() {
                    env!("CARGO_PKG_VERSION")
                } else {
                    release
                }
                .to_owned()
            })
    }

    pub(in super::super) fn open_bug_report(&self, cx: &mut Context<'_, Self>) {
        let url = bruhs_models::logic::app_link::bug_report_url(
            &self.installed_app_version(cx),
            std::env::consts::OS,
        );
        cx.open_url(&url);
    }

    pub(super) fn render_about(&self, cx: &Context<'_, Self>) -> AnyElement {
        let version = self.installed_app_version(cx);
        let packaged = !env!("BRUHS_RELEASE_VERSION").is_empty()
            || self
                .updates
                .read(cx)
                .report
                .as_ref()
                .is_some_and(|r| r.app.release.is_some());
        // Only this app: provider and linked-host updates live on Providers.
        let mut updates = self.render_app_update_row(updates_ui::UpdateRow::About(&version), cx);
        if packaged {
            updates.push(self.settings_row(
                "settings-update-track",
                "Update track",
                "",
                settings_ui::control_column(self.choice_control(
                    "settings-update-track",
                    "Update track",
                    self.updates.read(cx).track.key(),
                    &[("stable", "Stable"), ("nightly", "Nightly")],
                    cx,
                )),
            ));
        }
        // Every navigation row is one target, including the destination icon.
        let destination = |selector: &'static str,
                           id: &'static str,
                           title: &'static str,
                           site: Option<&'static str>| {
            let mut row = self.searchable_settings_row(selector, title.into(), "".into());
            let label = row.title.clone();
            let icon = if site.is_some() {
                bruhs_ui::icons::EXTERNAL_LINK
            } else {
                bruhs_ui::icons::CHEVRON_RIGHT
            };
            row.custom_label = Some(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(label.clone()))
                    .when_some(site, |el, site| {
                        el.child(div().text_color(theme::rambutan_400()).child(site))
                    })
                    .child(
                        svg()
                            .path(icon)
                            .size(px(theme::ICON_PX))
                            .flex_shrink_0()
                            .text_color(theme::rambutan_400()),
                    )
                    .into_any_element(),
            );
            web_button(
                id,
                WebButtonVariant::Ghost,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .debug_selector(move || id.into())
            .aria_label(label)
            .when(site.is_some(), |el| el.role(Role::Link))
            .w_full()
            .p_0()
            .text_size(px(SETTINGS_ROW_TITLE_TEXT_SIZE_PX))
            .child(div().min_w_0().flex_1().child(row))
        };
        let app = vec![
            self.launcher_row(cx),
            on_press_view(
                destination(
                    "settings-about-mobile",
                    "about-open-mobile",
                    "Phone access",
                    None,
                ),
                cx,
                |this, _, cx| this.set_settings_section(SettingsSection::Access, cx),
            )
            .into_any_element(),
            on_press_view(
                destination(
                    "settings-about-welcome",
                    "about-open-welcome",
                    "Welcome page",
                    None,
                ),
                cx,
                |this, window, cx| {
                    this.open_overlay(Overlay::Welcome);
                    this.focus_first_modal_tab_stop(window, cx);
                    cx.notify();
                },
            )
            .into_any_element(),
        ];
        let link = |selector, id, title, site, url: String| {
            on_press_view(
                destination(selector, id, title, Some(site)),
                cx,
                move |_, _, cx| cx.open_url(&url),
            )
            .into_any_element()
        };
        let more = vec![
            on_press_view(
                destination(
                    "settings-about-report-bug",
                    "about-report-bug",
                    "Report a bug",
                    Some("report.bruhs.dev"),
                ),
                cx,
                |this, _, cx| this.open_bug_report(cx),
            )
            .into_any_element(),
            link(
                "settings-about-privacy",
                "about-open-privacy",
                "Privacy policy",
                "bruhs.ai",
                "https://bruhs.ai/privacy".into(),
            ),
            on_press_view(
                destination(
                    "settings-about-licenses",
                    "about-open-licenses",
                    "Open source licenses",
                    None,
                )
                .track_focus(&self.license_trigger),
                cx,
                |this, window, cx| this.open_license_browser(window, cx),
            )
            .into_any_element(),
            link(
                "desktop-settings-about-source",
                "desktop-settings-github-repo",
                "Source code",
                "GitHub",
                format!("https://github.com/{}", bruhs_models::updates::RELEASE_REPO),
            ),
            link(
                "desktop-settings-about-design",
                "desktop-settings-about-design-link",
                "Design system",
                "design.bruhs.dev",
                SETTINGS_DESIGN_SYSTEM_URL.into(),
            ),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.settings_card("Updates", "", updates))
            .child(self.settings_card("App", "", app))
            .child(self.settings_card("Resources", "", more))
            .into_any_element()
    }
}
