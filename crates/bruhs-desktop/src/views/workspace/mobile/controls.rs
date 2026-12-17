use super::*;
use bruhs_ui::field::Field;
use bruhs_ui::press::Pressable;
use bruhs_ui::zoom::px;
use bruhs_ui::{
    badge::{badge, BadgeTone},
    icons,
    phone::{access_summary, permission, OPTIONAL_SCOPES},
};

const PAIR_TIMEOUT: &str = "mobile-pair-lifetime";
const PAIR_PERMISSIONS: &str = "mobile-pair-permissions";
const PREVIOUS_DEVICES: &str = "mobile-previous-devices";
const INACTIVITY_LABEL: &str = "Sign out after inactivity";

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .text_size(px(12.0))
        .text_color(theme::rambutan_400())
        .child(text.into())
}
fn field(label: &'static str, input: &Entity<InputState>, disabled: bool) -> Field {
    Field::new()
        .label(label)
        .child(Input::new(input).aria_label(label).disabled(disabled))
}
fn control(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
) -> bruhs_ui::press::Control {
    let label = label.into();
    web_button(
        id,
        WebButtonVariant::Outline,
        WebButtonSize::Small,
        ButtonState::disabled_if(disabled),
    )
    .aria_label(label.clone())
    .child(label)
}
impl Workspace {
    pub(in crate::views::workspace) fn select_access_option(
        &mut self,
        id: &str,
        value: &str,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if id == PAIR_TIMEOUT {
            if self.mobile.offer.is_none() {
                if let Some(index) = LIFETIMES.iter().position(|entry| entry.0 == value) {
                    self.mobile.lifetime = index;
                    cx.notify();
                }
            }
            return true;
        }
        if id != "settings-environment-icon" {
            return false;
        }
        if AccessPreferences::ICONS.iter().any(|(k, _)| *k == value) {
            self.access_preferences.environment_icon = value.to_owned();
            self.persist_and_notify(cx);
        }
        true
    }

    pub(in crate::views::workspace) fn sync_relay_to_server(&mut self, cx: &mut Context<'_, Self>) {
        if cx.try_global::<crate::app_state::DesktopState>().is_none() {
            return;
        }
        let config = self.access_preferences.to_relay_config();
        let task = crate::app_state::spawn_tokio(cx, async move {
            crate::server_client::ServerClient::workbench_client()
                .relay_update(&config)
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(snap) => {
                        this.mobile.held_webhooks = snap.held_webhook_count;
                        this.mobile.relay_notice = Some(if snap.config.enabled {
                            format!("Managed relay saved ({}).", snap.config.relay_url)
                        } else {
                            "Relay settings synced with local server.".into()
                        });
                    }
                    Err(err) => {
                        this.mobile.relay_notice = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::views::workspace) fn flush_held_webhooks(&mut self, cx: &mut Context<'_, Self>) {
        if cx.try_global::<crate::app_state::DesktopState>().is_none() {
            return;
        }
        let task = crate::app_state::spawn_tokio(cx, async move {
            crate::server_client::ServerClient::workbench_client()
                .relay_flush_webhooks()
                .await
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(reply) => {
                        this.mobile.held_webhooks = reply.remaining;
                        this.mobile.relay_notice = Some(format!(
                            "Flushed {} held webhook{} ({} expired).",
                            reply.flushed,
                            if reply.flushed == 1 { "" } else { "s" },
                            reply.expired
                        ));
                    }
                    Err(err) => {
                        this.mobile.relay_notice = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::views::workspace) fn render_environment_icon_row(
        &self,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        self.settings_row(
            "settings-access-environment-icon",
            "Environment icon",
            "",
            settings_ui::control_column(self.choice_control(
                "settings-environment-icon",
                "Environment icon",
                &self.access_preferences.environment_icon,
                AccessPreferences::ICONS,
                cx,
            )),
        )
    }

    pub(in crate::views::workspace) fn render_sharing_access(
        &self,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let approval = "Require approval for new devices";
        let device_rows = vec![
            self.settings_row(
                "settings-access-require-approval",
                approval,
                "",
                settings_ui::switch(
                    "settings-toggle-require-device-approval",
                    self.access_preferences.require_device_approval,
                    false,
                    self.ui_language().text(approval),
                    cx,
                    |this, _, cx| {
                        this.access_preferences.require_device_approval =
                            !this.access_preferences.require_device_approval;
                        this.sync_relay_to_server(cx);
                        this.persist_and_notify(cx);
                    },
                ),
            ),
            self.settings_row(
                "settings-access-publish-activity",
                "Share agent activity",
                "Send notifications and Live Activities to paired phones.",
                settings_ui::switch(
                    "settings-toggle-publish-agent-activity",
                    self.access_preferences.publish_agent_activity,
                    false,
                    "Share agent activity",
                    cx,
                    |this, _, cx| {
                        this.access_preferences.publish_agent_activity =
                            !this.access_preferences.publish_agent_activity;
                        this.sync_relay_to_server(cx);
                        this.persist_and_notify(cx);
                    },
                ),
            ),
        ];
        let mut advanced =
            vec![self.settings_advanced_button("access-advanced", "Advanced access settings", cx)];
        if self.show_settings_advanced("access-advanced") {
            advanced.extend(self.advanced_access_rows(cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.render_mobile(cx))
            .child(self.settings_card("Device permissions", "", device_rows))
            .child(self.render_trusted_folders(cx))
            .child(self.settings_card("", "", advanced))
            .into_any_element()
    }

    pub(in crate::views::workspace) fn hold_webhooks_row(
        &self,
        row: &'static str,
        id: &'static str,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let label = "Hold webhooks while offline";
        self.settings_row(
            row,
            label,
            "Queue this environment’s requests for up to 24 hours.",
            settings_ui::switch(
                id,
                self.access_preferences.hold_webhooks_while_offline,
                false,
                self.ui_language().text(label),
                cx,
                |this, _, cx| {
                    this.access_preferences.hold_webhooks_while_offline =
                        !this.access_preferences.hold_webhooks_while_offline;
                    this.sync_relay_to_server(cx);
                    this.persist_and_notify(cx);
                },
            ),
        )
    }

    fn confirm_connect_key_reset(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            "Reset the same-network key?",
            Some("Every phone paired over the same network will need to pair again."),
            &[
                gpui::PromptButton::Cancel("Cancel".into()),
                gpui::PromptButton::Ok("Reset key".into()),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(1) {
                let _ = this.update(cx, |this, cx| this.reset_connect_key(cx));
            }
        })
        .detach();
    }

    fn advanced_access_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let tailscale_origin = self.mobile.origin.read(cx).value().trim().to_owned();
        const TAILSCALE_TEMPLATE: &str = "https://this-machine.tailnet.ts.net";
        let tailscale_configured = tailscale_origin != TAILSCALE_TEMPLATE
            && reqwest::Url::parse(&tailscale_origin).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.host_str().is_some_and(|host| host.ends_with(".ts.net"))
            });
        let tailscale_action = control(
            "access-tailscale-template",
            if tailscale_configured {
                "Using Tailscale"
            } else {
                "Use Tailscale Serve"
            },
            tailscale_configured || !matches!(self.mobile.connection, Connection::Off),
        )
        .activate(cx, |this, window, cx| {
            this.mobile.mode = PhoneMode::HttpsProxy;
            this.mobile.origin.update(cx, |input, cx| {
                input.set_value(TAILSCALE_TEMPLATE, window, cx);
                input.set_selected_range("https://".len()..input.value().len(), cx);
                input.focus(window, cx);
            });
            this.settings_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        });
        let relay_controls = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap_2()
                    .child(
                        field(
                            "Managed relay HTTPS URL",
                            &self.mobile.relay_url_input,
                            false,
                        )
                        .w(px(360.))
                        .max_w_full(),
                    )
                    .child(
                        control("access-relay-save", "Save relay", false)
                            .min_h(px(32.))
                            .debug_selector(|| "access-relay-save".into())
                            .activate(cx, |this, _, cx| {
                                let url = this
                                    .mobile
                                    .relay_url_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_owned();
                                let candidate = AccessPreferences {
                                    relay_url: url.clone(),
                                    ..this.access_preferences.clone()
                                };
                                if let Err(msg) = candidate.to_relay_config().validate() {
                                    this.mobile.relay_notice = Some(msg.into());
                                    cx.notify();
                                    return;
                                }
                                this.access_preferences.relay_url = url;
                                this.sync_relay_to_server(cx);
                                this.persist_and_notify(cx);
                            }),
                    ),
            )
            .when_some(self.mobile.relay_notice.clone(), |el, msg| {
                el.child(note(msg))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme::longan_800())
                    .pt_2()
                    .child(note(if self.mobile.held_webhooks > 0 {
                        let count = self.mobile.held_webhooks;
                        format!("{count} held webhook{}", if count == 1 { "" } else { "s" })
                    } else {
                        "Webhook queue".into()
                    }))
                    .child(
                        control("access-relay-flush", "Flush held webhooks", false)
                            .debug_selector(|| "access-relay-flush".into())
                            .activate(cx, |this, _, cx| this.flush_held_webhooks(cx)),
                    ),
            );
        let mut rows = Vec::new();
        rows.push(
            self.settings_row(
                "settings-access-connect-reset",
                "Reset same-network key",
                if matches!(self.mobile.connection, Connection::Off) {
                    "Phones paired this way must pair again."
                } else {
                    "Stop phone access before resetting the key."
                },
                control(
                    "access-connect-reset",
                    "Reset key",
                    !matches!(self.mobile.connection, Connection::Off),
                )
                .debug_selector(|| "access-connect-reset".into())
                .activate(cx, |this, window, cx| {
                    this.confirm_connect_key_reset(window, cx)
                })
                .into_any_element(),
            ),
        );
        rows.extend([
            self.hold_webhooks_row(
                "settings-access-hold-webhooks",
                "settings-toggle-hold-webhooks-offline",
                cx,
            ),
            self.settings_row(
                "settings-access-preview-tunnel",
                "Preview tunnel",
                "Open local previews on paired devices through an authenticated tunnel.",
                settings_ui::switch(
                    "settings-toggle-preview-tunnel",
                    self.access_preferences.preview_tunnel,
                    false,
                    "Preview tunnel",
                    cx,
                    |this, _, cx| {
                        this.access_preferences.preview_tunnel =
                            !this.access_preferences.preview_tunnel;
                        this.sync_relay_to_server(cx);
                        this.persist_and_notify(cx);
                    },
                ),
            ),
            self.stacked_settings_row(
                "settings-access-managed-relay",
                "Managed relay",
                svg()
                    .path(bruhs_ui::icons::SERVER)
                    .size(px(14.))
                    .text_color(theme::rambutan_400())
                    .into_any_element(),
                "Reach this computer remotely over HTTPS.".into(),
                relay_controls.into_any_element(),
            ),
            self.settings_row(
                "settings-access-tailscale",
                "Tailscale HTTPS",
                if tailscale_configured {
                    format!("Configured with {tailscale_origin} over loopback proxy.")
                } else {
                    "Use a Tailscale Serve address for phone access.".into()
                },
                tailscale_action.into_any_element(),
            ),
        ]);
        rows
    }

    fn select_phone_mode(
        &mut self,
        next: PhoneMode,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.mobile.mode == next {
            return;
        }
        let id = match self.mobile.connection {
            Connection::Off => {
                self.mobile.mode = next;
                self.mobile.error = None;
                cx.notify();
                return;
            }
            Connection::Connected { id, .. } => id,
            _ => return,
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            "Stop phone access to switch networks?",
            Some("Connected phones will disconnect. Start access again when you’re ready."),
            &[
                gpui::PromptButton::Cancel("Cancel".into()),
                gpui::PromptButton::Ok("Stop and switch".into()),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(1) {
                let _ = this.update(cx, |this, cx| {
                    if this.mobile.current(id) {
                        this.stop_mobile(cx);
                        this.mobile.mode = next;
                        this.mobile.error = None;
                    }
                });
            }
        })
        .detach();
    }

    fn phone_mode_picker<const N: usize>(
        &self,
        id: &'static str,
        label: &'static str,
        choices: [(&'static str, &'static str, PhoneMode); N],
        cx: &Context<'_, Self>,
    ) -> bruhs_ui::tabs::Tabs {
        let modes = choices.map(|entry| entry.2);
        let selected = modes
            .iter()
            .position(|mode| *mode == self.mobile.mode)
            .unwrap_or(0);
        let view = cx.entity().downgrade();
        let busy = matches!(
            self.mobile.connection,
            Connection::Starting(_) | Connection::Stopping(_)
        );
        bruhs_ui::tabs::Tabs::new(id, label, bruhs_ui::tabs::TabStyle::Segmented, selected)
            .radio()
            .items(choices.map(|(selector, text, _)| {
                bruhs_ui::tabs::TabItem::new(selector, text)
                    .debug_selector(selector)
                    .disabled(busy)
                    .child(text)
            }))
            .on_select(move |index, window, cx| {
                if let Some(&mode) = modes.get(index) {
                    let _ = view.update(cx, |this, cx| this.select_phone_mode(mode, window, cx));
                }
            })
    }

    fn phone_network_fields(&self, cx: &Context<'_, Self>) -> Div {
        let custom = match self.mobile.mode {
            PhoneMode::DirectTls => PhoneMode::DirectTls,
            _ => PhoneMode::HttpsProxy,
        };
        let modes = self.phone_mode_picker(
            "mobile-mode",
            "Phone network",
            [
                (
                    "mobile-same-network",
                    "Same network",
                    PhoneMode::SameNetwork,
                ),
                ("mobile-remote", "Remote", PhoneMode::Remote),
                ("mobile-custom", "Custom", custom),
            ],
            cx,
        );
        let mut row = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(modes);
        let mut body = div().w_full().min_w_0().flex().flex_col().gap_2();
        match &self.mobile.connection {
            Connection::Off => {
                row = row.child(
                    web_button(
                        "mobile-start",
                        WebButtonVariant::Primary,
                        WebButtonSize::Default,
                        ButtonState::Enabled,
                    )
                    .debug_selector(|| "mobile-start".into())
                    .child("Start phone access")
                    .activate(cx, |this, _, cx| this.start_mobile(cx)),
                );
                body = body.child(row);
                match self.mobile.mode {
                    PhoneMode::SameNetwork => body.child(note("Use the same Wi-Fi on both devices.")),
                    PhoneMode::Remote => body.child(
                        note("Pair on Wi-Fi. Sessions stay encrypted. relay.bruhs.ai sees addresses and timing.")
                            .debug_selector(|| "mobile-remote-disclosure".into()),
                    ),
                    _ => body.child(self.custom_phone_fields(cx)),
                }
            }
            Connection::Connected { host, .. } => {
                let details = self.mobile.show_address;
                let actions = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        web_button(
                            "mobile-address",
                            WebButtonVariant::Ghost,
                            WebButtonSize::Small,
                            ButtonState::Enabled,
                        )
                        .child(if details { "Hide details" } else { "Details" })
                        .activate(cx, |this, _, cx| {
                            this.mobile.show_address = !this.mobile.show_address;
                            cx.notify();
                        }),
                    )
                    .child(
                        control("mobile-stop", "Stop phone access", false)
                            .debug_selector(|| "mobile-stop".into())
                            .activate(cx, |this, _, cx| this.stop_mobile(cx)),
                    );
                body.child(row.child(actions))
                    .when(details, |el| {
                        el.child(note(host.origin().to_string()))
                            .child(note(format!("Listening on {}", host.address())))
                    })
                    .when(host.pin().is_none(), |el| {
                        el.child(note("Pair again after restarting Bruhs."))
                    })
            }
            Connection::Starting(_) => body.child(row.child(note("Starting…"))),
            Connection::Stopping(_) => body.child(row.child(note("Stopping…"))),
        }
    }

    fn custom_phone_fields(&self, cx: &Context<'_, Self>) -> Div {
        let picker = self.phone_mode_picker(
            "mobile-custom-mode",
            "Custom connection",
            [
                ("mobile-https-proxy", "HTTPS proxy", PhoneMode::HttpsProxy),
                ("mobile-direct-tls", "Direct TLS", PhoneMode::DirectTls),
            ],
            cx,
        );
        let input = |label, value| field(label, value, false).w(px(270.)).max_w_full();
        let fields = || div().flex().flex_wrap().gap_3();
        divider()
            .child(div().flex().child(picker))
            .child(
                fields()
                    .child(input("HTTPS address", &self.mobile.origin))
                    .child(input("Listen address", &self.mobile.bind)),
            )
            .when(self.mobile.mode == PhoneMode::HttpsProxy, |el| {
                el.child(note("HTTPS proxy listens on loopback only."))
            })
            .when(self.mobile.mode == PhoneMode::DirectTls, |el| {
                el.child(
                    fields()
                        .debug_selector(|| "mobile-certificates".into())
                        .child(input("Certificate PEM path", &self.mobile.certificate))
                        .child(input("Private key PEM path", &self.mobile.key)),
                )
            })
    }

    pub(in crate::views::workspace) fn render_mobile(
        &self,
        cx: &Context<'_, Self>,
    ) -> Stateful<Div> {
        let panel = div()
            .id("desktop-mobile-access")
            .debug_selector(|| "desktop-mobile-access".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.settings_heading("Phone access", ""))
                    .when(self.mobile.host().is_some(), |el| {
                        el.child(badge("On", BadgeTone::Success))
                    }),
            );
        let mut body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
            .child(self.phone_network_fields(cx));
        if let Some(host) = self.mobile.host() {
            let now = Timestamp::now().as_millis();
            let (mut current, mut previous): (Vec<_>, Vec<_>) = match host.authority().devices() {
                Ok(devices) => devices
                    .into_iter()
                    .partition(|d| !d.revoked && d.expires_at_ms > now),
                Err(error) => {
                    body = body.child(note(error.to_string()).text_color(theme::lychee_300()));
                    (Vec::new(), Vec::new())
                }
            };
            let pairing = current.is_empty() || self.mobile.device_action == DeviceAction::Pair;
            if let Some((_, qr)) = &self.mobile.offer {
                body = body.child(self.pairing_code(qr.clone(), host, cx));
            } else if pairing {
                body = body.child(self.pairing_options(!current.is_empty(), cx));
            }
            if !current.is_empty() {
                let header = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .flex_wrap()
                    .child(title("Paired devices"))
                    .when(!pairing && self.mobile.offer.is_none(), |row| {
                        row.child(
                            control("mobile-add", "Pair another device", false)
                                .debug_selector(|| "mobile-add".into())
                                .activate(cx, |this, _, cx| {
                                    this.mobile.device_action = DeviceAction::Pair;
                                    cx.notify();
                                }),
                        )
                    });
                body = body.child(self.device_list(divider().child(header), &mut current, now, cx));
            }
            if !previous.is_empty() {
                let disclosure = self
                    .settings_disclosure_button(
                        PREVIOUS_DEVICES,
                        "Previous devices",
                        "Show revoked and expired devices",
                        cx,
                    )
                    .px_0()
                    .child(badge(previous.len().to_string(), BadgeTone::Neutral));
                let history = divider().pt_1().child(disclosure);
                body = body.child(if self.show_settings_advanced(PREVIOUS_DEVICES) {
                    self.device_list(history, &mut previous, now, cx)
                } else {
                    history
                });
            }
        }
        if let Some(error) = &self.mobile.error {
            body = body.child(note(error.clone()).text_color(theme::lychee_300()));
        }
        let row = self.settings_status_row(
            "settings-access-phone-network",
            "Phone network",
            body.into_any_element(),
        );
        panel.child(settings_page_ui::settings_card_frame(vec![row]))
    }

    fn pairing_permission(&self, scope: MobileScope, cx: &Context<'_, Self>) -> impl IntoElement {
        let label = permission(scope);
        let enabled = self.mobile.scopes.contains(&scope);
        let icon = match scope {
            MobileScope::Prompt => icons::SEND,
            MobileScope::Approve => icons::SHIELD_CHECK,
            MobileScope::Diff => icons::FILE_DIFF,
            MobileScope::LinkedDrafts => icons::FILE_PLUS,
            MobileScope::Usage => icons::GAUGE,
            MobileScope::Read | MobileScope::Terminal => icons::EYE,
            MobileScope::TerminalInput => icons::SHIELD_CHECK,
        };
        let toggle = move |this: &mut Self, _: &mut Window, cx: &mut Context<'_, Self>| {
            if this.mobile.offer.is_some() || scope == MobileScope::Read {
                return;
            }
            if !this.mobile.scopes.remove(&scope) {
                this.mobile.scopes.insert(scope);
                if scope == MobileScope::TerminalInput {
                    this.mobile.scopes.insert(MobileScope::Terminal);
                }
            } else if scope == MobileScope::Terminal {
                this.mobile.scopes.remove(&MobileScope::TerminalInput);
            }
            cx.notify();
        };
        div()
            .id(SharedString::from(format!("mobile-permission-{scope:?}")))
            .debug_selector(|| format!("mobile-permission-{scope:?}"))
            .flex()
            .items_center()
            .min_h(px(theme::CONTROL_PX))
            .py_1()
            .gap_3()
            .rounded_md()
            .cursor_pointer()
            .hover(|row| row.bg(theme::fill_hover()))
            .on_click(cx.listener(move |this, _, window, cx| toggle(this, window, cx)))
            .child(
                svg()
                    .path(icon)
                    .size(px(theme::ICON_PX))
                    .flex_none()
                    .text_color(if enabled {
                        theme::persimmon_400()
                    } else {
                        theme::rambutan_400()
                    }),
            )
            .child(div().flex_1().min_w_0().child(label))
            .child(settings_ui::switch(
                format!("mobile-scope-{scope:?}"),
                enabled,
                false,
                label,
                cx,
                toggle,
            ))
    }

    fn pairing_timeout(&self, cx: &Context<'_, Self>) -> AnyElement {
        if self.settings_visible() {
            let picker = self
                .settings_choice_dropdown(
                    PAIR_TIMEOUT,
                    INACTIVITY_LABEL,
                    LIFETIMES[self.mobile.lifetime].0,
                    &LIFETIMES.map(|(id, text, _)| (id, text)),
                    cx,
                )
                .end_aligned_popover(px(148.));
            return div()
                .w(px(112.))
                .flex_none()
                .child(picker)
                .into_any_element();
        }
        // Automations has no Settings overlay to host a dropdown.
        let view = cx.entity().downgrade();
        bruhs_ui::tabs::Tabs::new(
            PAIR_TIMEOUT,
            INACTIVITY_LABEL,
            bruhs_ui::tabs::TabStyle::Segmented,
            self.mobile.lifetime,
        )
        .radio()
        .items(LIFETIMES.map(|(id, label, _)| {
            bruhs_ui::tabs::TabItem::new(id, label)
                .debug_selector(id)
                .child(label)
        }))
        .on_select(move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                if this.mobile.offer.is_none() && index < LIFETIMES.len() {
                    this.mobile.lifetime = index;
                    cx.notify();
                }
            });
        })
        .into_any_element()
    }

    fn pairing_options(&self, has_devices: bool, cx: &Context<'_, Self>) -> Div {
        let read_only = self.mobile.scopes.len() == 1;
        let heading = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .min_h(px(theme::CONTROL_SM_PX))
            .child(
                self.settings_disclosure_button(
                    PAIR_PERMISSIONS,
                    "Permissions",
                    "Pairing permissions",
                    cx,
                )
                .debug_selector(|| PAIR_PERMISSIONS.into())
                .w_auto()
                .px_0(),
            )
            .when(read_only, |row| {
                row.child(
                    badge("Read only", BadgeTone::Neutral)
                        .debug_selector(|| "mobile-read-only".into()),
                )
            })
            .when(!read_only, |row| {
                row.justify_between().child(
                    web_button(
                        "mobile-reset-scopes",
                        WebButtonVariant::Ghost,
                        WebButtonSize::Small,
                        ButtonState::Enabled,
                    )
                    .debug_selector(|| "mobile-reset-scopes".into())
                    .child("Reset to read only")
                    .activate(cx, |this, _, cx| {
                        if this.mobile.offer.is_none() {
                            this.mobile.reset_permissions();
                            cx.notify();
                        }
                    }),
                )
            });
        let permissions = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(OPTIONAL_SCOPES.map(|scope| self.pairing_permission(scope, cx)))
            .when(self.mobile.scopes.contains(&MobileScope::LinkedDrafts), |list| {
                let warning = "The phone can list project names. Linked drafts can run saved project setup when you confirm a clone or pull request checkout.";
                list.child(note(warning)
                    .debug_selector(|| "mobile-drafts-warning".into())
                    .text_color(theme::durian_300()))
            });
        let timeout = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        svg()
                            .path(icons::CLOCK)
                            .size(px(theme::ICON_PX))
                            .flex_none()
                            .text_color(theme::rambutan_400()),
                    )
                    .child(INACTIVITY_LABEL),
            )
            .child(self.pairing_timeout(cx));
        let pair = web_button(
            "mobile-pair",
            WebButtonVariant::Primary,
            WebButtonSize::Default,
            ButtonState::Enabled,
        )
        .debug_selector(|| "mobile-pair".into())
        .child("Show pairing QR")
        .activate(cx, |this, _, cx| this.offer_mobile(cx));
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .justify_end()
            .when(has_devices, |row| {
                row.child(
                    control("mobile-cancel-pair", "Cancel", false)
                        .debug_selector(|| "mobile-cancel-pair".into())
                        .activate(cx, |this, _, cx| {
                            this.mobile.reset_permissions();
                            this.mobile.device_action = DeviceAction::List;
                            cx.notify();
                        }),
                )
            })
            .child(pair);
        divider()
            .child(heading)
            .when(self.show_settings_advanced(PAIR_PERMISSIONS), |el| {
                el.child(permissions)
            })
            .when(
                !read_only && !self.show_settings_advanced(PAIR_PERMISSIONS),
                |el| el.child(note(access_summary(&self.mobile.scopes))),
            )
            .child(timeout)
            .child(actions)
    }

    fn pairing_code(&self, qr: Arc<MobileQr>, host: &MobileHost, cx: &Context<'_, Self>) -> Div {
        let modules = (qr.size + 8).to_f32_lossy();
        // Small local URLs can encode to very few modules. Keep the scan target
        // large enough without introducing fractional module sizes.
        let side = modules * (220.0 / modules).ceil().max(4.0);
        divider()
            .items_center()
            .child(title("Scan with Bruhs on your phone"))
            .child(note(host.origin().to_string()))
            .child(
                div()
                    .debug_selector(|| "mobile-qr".into())
                    .w(px(side))
                    .max_w_full()
                    .aspect_square()
                    .flex_none()
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, (), window, _| {
                                // Keep modules on physical pixels and leave a four-module quiet zone.
                                let scale = window.scale_factor();
                                let step = (bounds.size.width.min(bounds.size.height) * scale
                                    / modules)
                                    .floor()
                                    / scale;
                                let start = bounds.center()
                                    - point(step, step) * (qr.size.to_f32_lossy() / 2.);
                                let start = point(
                                    (start.x * scale).round() / scale,
                                    (start.y * scale).round() / scale,
                                );
                                window.paint_quad(fill(bounds, rgb(0xffffff)));
                                for y in 0..qr.size {
                                    for x in 0..qr.size {
                                        if qr.modules[y * qr.size + x] {
                                            let origin = point(
                                                start.x + step * x.to_f32_lossy(),
                                                start.y + step * y.to_f32_lossy(),
                                            );
                                            window.paint_quad(fill(
                                                Bounds::new(origin, size(step, step)),
                                                rgb(0x000000),
                                            ));
                                        }
                                    }
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
            .child(note("This code works once and expires in 5 minutes."))
            .child(note(access_summary(&self.mobile.scopes)))
            .child(note(format!(
                "Signs out after {} of inactivity",
                LIFETIMES[self.mobile.lifetime].1
            )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(control("mobile-copy", "Copy pairing link", false).activate(
                        cx,
                        |this, _, cx| {
                            if let Some((offer, _)) = &this.mobile.offer {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    offer.url.to_string(),
                                ));
                            }
                        },
                    ))
                    .child(
                        control("mobile-close-qr", "Close QR", false)
                            .debug_selector(|| "mobile-close-qr".into())
                            .activate(cx, |this, _, cx| {
                                this.close_mobile_offer();
                                cx.notify();
                            }),
                    ),
            )
    }

    fn device_list(
        &self,
        mut section: Div,
        devices: &mut [MobileDevice],
        now: i64,
        cx: &Context<'_, Self>,
    ) -> Div {
        devices.sort_by_key(|d| std::cmp::Reverse(d.last_seen_ms));
        for (index, device) in devices.iter().enumerate() {
            let row = self.device_row(device, now, cx);
            section = section.child(row.when(index > 0, |row| {
                row.border_t_1().border_color(theme::longan_800()).pt_3()
            }));
        }
        section
    }

    fn device_row(&self, device: &MobileDevice, now: i64, cx: &Context<'_, Self>) -> Div {
        let id = device.id;
        let active = !device.revoked && device.expires_at_ms > now;
        let confirming = active && self.mobile.device_action == DeviceAction::Revoke(id);
        let read_only = device.scopes.len() == 1 && device.scopes.contains(&MobileScope::Read);
        let revoke_label = SharedString::from(format!("Revoke access for {}", device.name));
        let mut identity = div()
            .flex()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(title(device.name.clone()).min_w_0().max_w_full());
        if device.revoked {
            identity = identity.child(badge("Revoked", BadgeTone::Neutral));
        } else if !active {
            identity = identity.child(badge("Expired", BadgeTone::Warning));
        } else if read_only {
            identity = identity.child(badge(access_summary(&device.scopes), BadgeTone::Neutral));
        }

        let mut row = div()
            .debug_selector(|| "mobile-device".into())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(identity)
                    .when(active && !confirming, |header| {
                        header.child(
                            control(
                                SharedString::from(format!("mobile-revoke-{id}")),
                                "Revoke",
                                false,
                            )
                            .debug_selector(|| "mobile-revoke".into())
                            .aria_label(revoke_label.clone())
                            .flex_shrink_0()
                            .activate(cx, move |this, _, cx| {
                                this.mobile.device_action = DeviceAction::Revoke(id);
                                cx.notify();
                            }),
                        )
                    }),
            );
        if device.revoked {
            return row;
        }
        if !active {
            return row.child(note(format!(
                "Access ended {}",
                local_time(device.expires_at_ms)
            )));
        }
        if !read_only {
            row = row.child(note(access_summary(&device.scopes)));
        }

        // Keep the actions below the explanation, out of the original button's hit area.
        if confirming {
            return row
                .child(
                    note("This device will lose access until you pair it again.")
                        .debug_selector(|| "mobile-revoke-warning".into())
                        .text_color(theme::rambutan_300()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .mt_1()
                        .child(
                            control("mobile-keep", "Cancel", false)
                                .debug_selector(|| "mobile-keep".into())
                                .flex_shrink_0()
                                .activate(cx, |this, _, cx| {
                                    this.mobile.device_action = DeviceAction::List;
                                    cx.notify();
                                }),
                        )
                        .child(
                            web_button(
                                "mobile-confirm-revoke",
                                WebButtonVariant::SoftDanger,
                                WebButtonSize::Small,
                                ButtonState::Enabled,
                            )
                            .debug_selector(|| "mobile-confirm-revoke".into())
                            .aria_label(revoke_label)
                            .flex_shrink_0()
                            .child("Revoke access")
                            .activate(cx, move |this, _, cx| {
                                this.mobile.device_action = DeviceAction::List;
                                this.revoke_mobile(id, cx);
                            }),
                        ),
                );
        }

        let last = match device.last_seen_ms {
            None => "Not used yet".to_owned(),
            Some(t) if now.saturating_sub(t) < 60_000 => "Last seen just now".to_owned(),
            Some(t) => format!("Last seen {}", local_time(t)),
        };
        row.child(
            div()
                .flex()
                .flex_wrap()
                .gap_x_4()
                .gap_y_1()
                .child(note(last).flex_shrink_0().max_w_full())
                .child(
                    note(format!("Expires {}", local_time(device.expires_at_ms)))
                        .debug_selector(|| "mobile-expiry".into())
                        .flex_shrink_0()
                        .max_w_full(),
                ),
        )
    }
}
fn divider() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .border_t_1()
        .border_color(theme::longan_800())
        .pt_3()
}
fn title(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}
fn local_time(ms: i64) -> String {
    Timestamp::from_millis(ms).map_or_else(
        || "unknown".into(),
        |t| t.to_local().format("%b %-d, %H:%M").to_string(),
    )
}
