use super::render::{activate_control, button, label};
use super::*;
use bruhs_ui::{button::Control, icons, zoom::px as scaled};

const ART_WIDTH: f32 = 252.;
const ART_HEIGHT: f32 = 144.;

pub(super) fn pairing_art(window: &Window, cx: &App) -> Option<Arc<RenderImage>> {
    let renderer = cx.svg_renderer();
    let source = include_str!("pairing.svg").replace(
        "<!--brand-->",
        &include_str!("../../../bruhs-desktop/assets/bruhs.svg").replacen(
            "<svg ",
            r#"<svg x="86" y="41" width="56" height="56" "#,
            1,
        ),
    );
    let size = size(px(ART_WIDTH), px(ART_HEIGHT)).to_device_pixels(window.scale_factor());
    let svg = renderer.parse_svg(source.as_bytes()).ok()?;
    renderer.render_parsed(&svg, SvgSize::ExactSize(size)).ok()
}

impl ConnectionPage {
    pub(super) fn is_setup(&self, hosts: &[Host]) -> bool {
        matches!(self, Self::Pair | Self::ReadingCode)
            || (matches!(self, Self::Home) && hosts.is_empty())
    }

    pub(super) fn scroll_id(&self, hosts: &[Host]) -> &'static str {
        match self {
            Self::Home if !hosts.is_empty() => "connections",
            Self::Home | Self::Pair | Self::ReadingCode => "setup",
            Self::Advanced => "advanced",
            Self::Paste | Self::Manual => "paste",
            Self::Task => "task-host",
            Self::Relay => "private-relay",
            Self::Review(_) => "review",
        }
    }
}

pub(super) fn action(
    title: &'static str,
    icon: &'static str,
    variant: WebButtonVariant,
    enabled: bool,
) -> Control {
    let primary = matches!(variant, WebButtonVariant::Primary);
    web_button(
        title,
        variant,
        WebButtonSize::Default,
        ButtonState::disabled_if(!enabled),
    )
    .aria_label(title)
    .h_auto()
    .min_h(px(theme::TOUCH_TARGET_PT))
    .max_w_full()
    .gap_2()
    .whitespace_normal()
    .when(!primary, |b| b.text_color(theme::rambutan_300()))
    .child(
        svg()
            .path(icon)
            .size(px(theme::ICON_PX))
            .flex_shrink_0()
            .text_color(if primary {
                theme::longan_950()
            } else {
                theme::rambutan_400()
            }),
    )
    .child(div().min_w_0().child(title))
}

fn step(number: &'static str, text: &'static str, emphasis: &[&str]) -> impl IntoElement {
    let highlights = emphasis.iter().filter_map(|phrase| {
        let start = text.find(phrase)?;
        Some((
            start..start + phrase.len(),
            HighlightStyle {
                color: Some(theme::rambutan_100()),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        ))
    });
    div()
        .id(number)
        .role(Role::Label)
        .aria_label(format!("{number}. {text}"))
        .flex()
        .items_start()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .rounded_full()
                .bg(theme::longan_800())
                .text_color(theme::rambutan_100())
                .size(scaled(24.))
                .text_size(scaled(13.))
                .child(number),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(theme::rambutan_400())
                .text_size(scaled(15.))
                .line_height(relative(1.5))
                .child(StyledText::new(text).with_highlights(highlights)),
        )
}

fn heading(title: &'static str) -> impl IntoElement {
    page_title(title)
        .text_size(scaled(24.))
        .line_height(relative(1.25))
}

fn note(id: &'static str, text: &'static str) -> Div {
    div()
        .text_size(scaled(15.))
        .line_height(relative(1.5))
        .text_color(theme::rambutan_400())
        .child(label(id, text))
}

impl Companion {
    fn show_connection_page(
        &mut self,
        page: ConnectionPage,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.cancel();
        w.blur(cx);
        self.status = None;
        self.address.set_value("", w, cx);
        self.address.set_placeholder(
            if matches!(page, ConnectionPage::Relay) {
                "https://relay.bruhs.ai"
            } else if matches!(page, ConnectionPage::Task) {
                "https://computer.example"
            } else {
                "Paste pairing link"
            },
            w,
            cx,
        );
        self.token.set_value("", w, cx);
        self.token.set_placeholder(
            if matches!(page, ConnectionPage::Relay) {
                "Relay token"
            } else {
                "Task host token"
            },
            w,
            cx,
        );
        if matches!(page, ConnectionPage::Relay) {
            if let Some(origin) = &self.relay_origin {
                self.address.set_value(origin, w, cx);
            }
        }
        self.connection_page = page;
        cx.notify();
    }

    fn configure_relay(&mut self, remove: bool, w: &mut Window, cx: &mut Context<'_, Self>) {
        let result = (|| -> ClientResult<_> {
            if remove {
                let transport = HttpsTransport::new()?;
                self.vault.save_relay(None)?;
                return Ok((transport, None));
            }
            let profile = bruhs_mobile_client::vault::PrivateRelay::new(
                &self.address.value(cx),
                &self.token.value(cx),
            )?;
            let transport = HttpsTransport::with_relay(&profile)?;
            self.vault.save_relay(Some(&profile))?;
            Ok((transport, Some(profile.origin().to_owned())))
        })();
        match result {
            Ok((transport, origin)) => {
                self.transport = Ok(transport);
                self.relay_origin = origin;
                self.show_connection_page(ConnectionPage::Advanced, w, cx);
            }
            Err(e) => {
                self.status = Some((BannerTone::Error, e.message));
                cx.notify();
            }
        }
    }
    fn paste_link(&mut self, w: &mut Window, cx: &mut Context<'_, Self>) {
        // Only touch the clipboard on explicit request. Never show unrelated clipboard contents.
        let link = cx.read_from_clipboard().and_then(|item| item.text());
        #[cfg(target_os = "ios")]
        if link.is_none() {
            self.read_pairing_code(bruhs_device::enter_pairing_link(), cx);
            return;
        }
        self.show_connection_page(ConnectionPage::Paste, w, cx);
        if let Some(Ok(pairing)) = link
            .as_deref()
            .map(|value| parse_pairing(value, DEVELOPMENT))
        {
            self.connection_page = ConnectionPage::Review(Arc::new(pairing));
        } else {
            self.address.focus(w, cx);
        }
    }

    fn connection_back(&self, cx: &Context<'_, Self>) -> Control {
        let button = action("Back", icons::CHEVRON_LEFT, WebButtonVariant::Ghost, true)
            .self_start()
            .px(px(2.));
        activate_control(button, true, cx, |s, w, cx| {
            let page = match s.connection_page {
                ConnectionPage::Manual | ConnectionPage::Relay | ConnectionPage::Task => {
                    ConnectionPage::Advanced
                }
                ConnectionPage::Paste | ConnectionPage::Advanced | ConnectionPage::Review(_)
                    if !s.hosts.is_empty() =>
                {
                    ConnectionPage::Pair
                }
                _ => ConnectionPage::Home,
            };
            s.show_connection_page(page, w, cx);
        })
    }

    fn setup(&self, height: Pixels, cx: &Context<'_, Self>) -> Div {
        // Leave room for both pairing actions on short phones and at larger type sizes.
        let compact = bruhs_ui::zoom::css_px(height) < 660.;
        let art_scale = if compact { 2. / 3. } else { 1. };
        let idle = !matches!(self.connection_page, ConnectionPage::ReadingCode);
        let scan = action(
            "Scan QR code",
            icons::CAMERA,
            WebButtonVariant::Primary,
            idle,
        );
        let paste = action(
            "Paste pairing link",
            icons::COPY,
            WebButtonVariant::Ghost,
            idle,
        );
        let advanced = action(
            "Advanced",
            icons::CHEVRON_RIGHT,
            WebButtonVariant::Ghost,
            idle,
        )
        .flex_row_reverse()
        .text_color(theme::rambutan_400());
        let caption = if self.linked.is_some() {
            "Connect the computer for this linked draft."
        } else {
            "Follow threads and reply from your phone."
        };
        let intro = div()
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .gap(px(10.))
            .when_some(self.pairing_art.clone(), |d, art| {
                d.child(
                    img(art)
                        .w(px(ART_WIDTH * art_scale))
                        .max_w_full()
                        .h(px(ART_HEIGHT * art_scale))
                        .mb(px(if compact { 2. } else { 14. })),
                )
            })
            .child(heading("Connect to Bruhs"))
            .child(note("setup-caption", caption).max_w(px(276.)));
        let steps = div()
            .flex()
            .flex_col()
            .gap(px(if compact { 12. } else { 18. }))
            .px(px(4.))
            .child(step("1", "Use the same Wi-Fi network.", &["same Wi-Fi"]))
            .child(step(
                "2",
                "In Bruhs on your computer, open Settings → Sharing & access.",
                &["Settings", "Sharing & access"],
            ))
            .child(step(
                "3",
                "Click Start phone access, then Show pairing QR.",
                &["Start phone access", "Show pairing QR"],
            ));
        let actions = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .when_some(self.status.as_ref(), |d, (tone, message)| {
                d.child(render::feedback("setup-status", *tone, message.clone()))
                    .when(message.contains("in Settings"), |d| {
                        d.child(button("Open Settings", false, true, cx, |_, _, cx| {
                            cx.open_url("app-settings:")
                        }))
                    })
            })
            .child(activate_control(scan, idle, cx, |s, _, cx| {
                s.read_pairing_code(bruhs_device::scan_pairing_code(), cx)
            }))
            .child(activate_control(paste, idle, cx, Self::paste_link))
            .child(activate_control(advanced, idle, cx, |s, w, cx| {
                s.show_connection_page(ConnectionPage::Advanced, w, cx)
            }));
        div()
            .flex()
            .flex_col()
            .min_h(height)
            .gap(px(12.))
            .when(!self.hosts.is_empty(), |d| {
                d.child(self.connection_back(cx))
            })
            .child(
                div()
                    .flex_grow(1.)
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(if compact { 20. } else { 36. }))
                    .child(intro)
                    .child(steps)
                    .child(actions),
            )
    }

    pub(super) fn home(&self, height: Pixels, cx: &Context<'_, Self>) -> Div {
        let idle = self.operation.is_none();
        let pane = div().flex().flex_col().gap(px(16.));
        match &self.connection_page {
            ConnectionPage::Review(pairing) => {
                let pair = action(
                    if idle { "Pair" } else { "Pairing…" },
                    icons::SHIELD_CHECK,
                    WebButtonVariant::Primary,
                    idle,
                );
                pane.child(self.connection_back(cx))
                    .child(heading("Pair with this computer?"))
                    .child(note("confirm-origin", "Check that this address matches the one in Bruhs on your computer."))
                    .child(bruhs_ui::card::card(bruhs_ui::card::CardVariant::Subtle)
                        .text_size(scaled(16.)).child(label("pair-origin", pairing.origin.clone())))
                    .when(pairing.peer.is_some(), |d| d.child(note("pair-peer", if pairing.peer.as_ref().is_some_and(|peer| peer.remote()) {
                        "Pair on the same Wi-Fi first. This saves relay access in Keychain. When you connect, relay.bruhs.ai can see network addresses and timing. Your session stays encrypted."
                    } else { "This desktop offers a private QUIC route with pinned HTTPS fallback." })))
                    .when(pairing.pin.is_some(), |d| d.child(note("pair-pin", "This phone will trust only this computer’s key.")))
                    .child(activate_control(pair, idle, cx, |s, _, cx| s.pair(cx)))
            }
            ConnectionPage::Advanced => pane
                .child(self.connection_back(cx))
                .child(heading("Advanced"))
                .child(note("manual-note", "Have a pairing link on another device? Enter it here."))
                .child(activate_control(action("Enter pairing link", icons::COPY, WebButtonVariant::Outline, true), true, cx, |s,w,cx| {
                    s.show_connection_page(ConnectionPage::Manual,w,cx);
                    s.address.focus(w,cx);
                }))
                .child(note("advanced-note", "For task access only, use a server address and token."))
                .child(activate_control(action("Add task host", icons::SERVER, WebButtonVariant::Outline, true), true, cx, |s,w,cx| {
                    s.show_connection_page(ConnectionPage::Task,w,cx)
                }))
                .child(note("relay-mode", if self.relay_origin.is_some(){"A private relay is configured for this phone."}else{"Optional for private connections away from home."}))
                .child(activate_control(action("Private relay",icons::SHIELD_CHECK,WebButtonVariant::Outline,idle),idle,cx,|s,w,cx|s.show_connection_page(ConnectionPage::Relay,w,cx))),
            ConnectionPage::Relay => pane
                .child(self.connection_back(cx))
                .child(heading("Private relay"))
                .child(note("relay-help","Use the same relay as your computers. It can see connection addresses and timing for all paired computers using Bruhs Connect. Your relay token stays in Keychain."))
                .child(self.address.element("Relay address",!idle).min_h(px(theme::TOUCH_TARGET_PT)))
                .child(self.token.element("Relay token",!idle).min_h(px(theme::TOUCH_TARGET_PT)))
                .child(button("Save relay",true,idle,cx,|s,w,cx|s.configure_relay(false,w,cx)))
                .when(self.relay_origin.is_some()||self.transport.is_err(),|d|d.child(button("Remove relay",false,idle,cx,|s,w,cx|s.configure_relay(true,w,cx)))) ,
            ConnectionPage::Task => pane
                .child(self.connection_back(cx))
                .child(heading("Add task host"))
                .child(note(
                    "task-note",
                    "Enter the server address and token for task access only.",
                ))
                .child(
                    self.address
                        .element("Task host address", !idle)
                        .min_h(px(theme::TOUCH_TARGET_PT)),
                )
                .child(
                    self.token
                        .element("Task host token", !idle)
                        .min_h(px(theme::TOUCH_TARGET_PT)),
                )
                .child(button(
                    if idle {
                        "Connect to tasks"
                    } else {
                        "Connecting…"
                    },
                    true,
                    idle,
                    cx,
                    |s, _, cx| s.add_tasks(cx),
                )),
            ConnectionPage::Paste | ConnectionPage::Manual => pane
                .child(self.connection_back(cx))
                .child(heading("Pairing link"))
                .child(note(
                    "paste-note",
                    "On your computer, click Copy pairing link below the QR code. Enter the link here.",
                ))
                .child(
                    self.address
                        .element("Pairing link", false)
                        .min_h(px(theme::TOUCH_TARGET_PT)),
                )
                .child(button(
                    "Review pairing link",
                    true,
                    idle && !self.address.value(cx).trim().is_empty(),
                    cx,
                    Self::review,
                )),
            ConnectionPage::Home if !self.hosts.is_empty() => {
                let mut pane = pane.child(heading("Connections"));
                if self.linked.is_some() {
                    pane = pane.child("Choose the computer for this linked draft.");
                }
                for host in &self.hosts {
                    let icon=if host.authority==Authority::Tasks {icons::SERVER} else {icons::MONITOR};
                    let title=super::navigation::host_title(host);
                    let detail=if host.authority==Authority::Tasks {format!("Task host  {}",host.origin)} else {host.origin.clone()};
                    let row=super::navigation::list_item(SharedString::from(format!("host-{}",host.id)),title,&detail,icon,idle);
                    let host=host.clone();
                    pane=pane.child(activate_control(row,idle,cx,move |s,w,cx|s.select(Some(host.clone()),w,cx)));
                }
                pane.child(activate_control(action("Connect a computer",icons::PLUS,WebButtonVariant::Outline,idle),idle,cx,|s,w,cx|{
                    s.show_connection_page(ConnectionPage::Pair, w, cx)
                }))
            }
            ConnectionPage::Home | ConnectionPage::Pair | ConnectionPage::ReadingCode => self.setup(height, cx),
        }
    }
}
