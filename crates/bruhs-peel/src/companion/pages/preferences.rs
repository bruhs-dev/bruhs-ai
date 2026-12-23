use super::*;
use crate::{
    appearance::{overlay, prose_for, small_action_width, theme_for, wrapped_lines},
    companion::{phone::display, rows, Inbox},
};
use bruhs_models::{agent_extensions::quota_countdown, num::ToIntSaturating, EpochMs};
use bruhs_ui::{
    phone::{permission, OPTIONAL_SCOPES},
    tokens::{ThemeMode, LYCHEE_300_DARK, PANDAN_400_DARK},
};

struct Style {
    theme: Theme,
    body: TextStyle,
    muted: TextStyle,
    strong: TextStyle,
    divider: Rgb,
    width: u16,
    inset: u16,
}

impl Style {
    fn new(width: f64, mode: ThemeMode) -> Self {
        let p = prose_for(mode);
        let body = TextStyle {
            size: display(14),
            foreground: Some(Rgb::from_hex(p.palette.text[0])),
            ..p.body
        };
        Self {
            theme: theme_for(mode),
            body,
            muted: TextStyle {
                size: display(13),
                foreground: Some(Rgb::from_hex(p.palette.text[3])),
                ..body
            },
            strong: TextStyle {
                font: p.strong,
                ..body
            },
            divider: Rgb::from_hex(p.palette.surface[2]),
            width: (width.min(760.) - 34.).max(1.).to_u16_saturating(),
            inset: display(12),
        }
    }

    fn inside(&self) -> u16 {
        self.width.saturating_sub(self.inset * 2)
    }

    fn section(&self, key: Key, title: &str) -> View<Action> {
        heading(key, title.to_uppercase())
            .height(display(18).saturating_mul(lines(title, display(11), self.width)))
            .control_style(ControlStyle {
                text: TextStyle {
                    size: display(11),
                    ..self.muted
                },
                ..Default::default()
            })
    }

    fn card(&self, views: Vec<View<Action>>, vertical: u16) -> View<Action> {
        let card = column(views)
            .padding_xy(self.inset, vertical)
            .gap(0)
            .background(self.theme.surface)
            .corner_radius(display(12));
        let h = card.natural_height().ceil().to_u16_saturating();
        card.height(h)
    }

    fn detail(
        &self,
        key: Key,
        title: &str,
        subtitle: &str,
        icon: Raster,
        action: Action,
    ) -> View<Action> {
        let side = display(16).min(32);
        let width = self.inside().saturating_sub(2 * side + 24);
        let count = lines(title, self.body.size, width).saturating_add(lines(
            subtitle,
            self.muted.size,
            width,
        ));
        let height = count
            .saturating_mul(display(21))
            .saturating_add(display(16))
            .max(52);
        button(key, title, action)
            .height(height)
            .control_style(ControlStyle {
                text: self.strong,
                image: Some(icon),
                svg_spacing: 8,
                svg_size: Some(side),
                leading: true,
                wrap_label: true,
                accessory: Some((asset!("chevron-right").png, side)),
                trailing_caption: Some((subtitle.to_owned(), self.muted)),
                accessibility_label: Some(format!("{title}, {subtitle}")),
                ..Default::default()
            })
    }

    fn divider(&self) -> View<Action> {
        spacer().height(1).background(self.divider)
    }

    fn appearance(&self, pages: &Pages) -> View<Action> {
        let height = display(58);
        let style = TextStyle {
            size: display(14).min(18),
            ..self.body
        };
        let choices = [
            ("system", "System", None, asset!("monitor")),
            ("light", "Light", Some(false), asset!("sun")),
            ("dark", "Dark", Some(true), asset!("moon")),
        ];
        let buttons = choices.map(|(key, title, value, image)| {
            let selected = pages.appearance == value;
            action(key, format!("\u{fffc}\n{title}"), Event::Appearance(value))
                .toggled(selected)
                .enabled(!selected)
                .height(height)
                .control_style(ControlStyle {
                    text: style,
                    centered: true,
                    wrap_label: true,
                    accessory: Some((image.png, display(16).min(26))),
                    fill: selected.then_some(self.theme.selection),
                    border: selected.then_some(self.divider),
                    radius: display(5),
                    accessibility_label: Some(title.into()),
                    ..Default::default()
                })
        });
        row(buttons)
            .height(height + 8)
            .padding(4)
            .gap(4)
            .background(overlay(
                self.theme.window,
                self.body.foreground.unwrap_or(self.divider),
                5,
            ))
            .corner_radius(display(8))
    }

    fn permissions(&self, conn: &Connection, valid: bool) -> View<Action> {
        let mut permissions = vec![];
        for scope in std::iter::once(MobileScope::Read).chain(OPTIONAL_SCOPES) {
            macro_rules! parts {
                ($key:literal, $icon:literal) => {
                    (
                        $key,
                        asset!($icon),
                        concat!($key, "-icon"),
                        concat!($key, "-state"),
                    )
                };
            }
            let (key, art, left, right) = match scope {
                MobileScope::Read => parts!("read", "eye"),
                MobileScope::Prompt => parts!("prompt", "send"),
                MobileScope::Approve => parts!("approve", "shield-check"),
                MobileScope::Diff => parts!("diff", "file-diff"),
                MobileScope::LinkedDrafts => parts!("create", "file-plus"),
                MobileScope::Usage => parts!("limits", "gauge"),
                MobileScope::Terminal => parts!("terminal", "eye"),
                MobileScope::TerminalInput => parts!("terminal-input", "shield-check"),
            };
            let allowed = valid && conn.device.scopes.contains(&scope);
            let title = permission(scope);
            let visible = match scope {
                MobileScope::Prompt => "Send messages and change models",
                MobileScope::Approve => "Review tool requests",
                MobileScope::Diff => "View project files",
                MobileScope::LinkedDrafts => "Create threads and drafts",
                _ => title,
            };
            let (icon, state, ink) = if allowed {
                (
                    asset!("check"),
                    "allowed",
                    Rgb::from_hex(if self.theme.dark {
                        PANDAN_400_DARK
                    } else {
                        0x235820
                    }),
                )
            } else {
                (
                    asset!("lock-keyhole"),
                    "not allowed",
                    self.muted.foreground.unwrap_or(self.divider),
                )
            };
            let glyph = |key, image, text| {
                label(key, "")
                    .width(16)
                    .height(16)
                    .control_style(ControlStyle {
                        text,
                        image: Some(image),
                        ..Default::default()
                    })
            };
            let style = if allowed {
                self.body
            } else {
                TextStyle {
                    size: self.body.size,
                    ..self.muted
                }
            };
            let name = note(key, visible, style, self.inside().saturating_sub(56))
                .accessibility(format!("{title}, {state}"));
            let height = name
                .natural_height()
                .to_u16_saturating()
                .saturating_add(display(16))
                .max(48);
            if !permissions.is_empty() {
                permissions.push(self.divider());
            }
            permissions.push(
                row([
                    glyph(left, art, self.muted),
                    name,
                    glyph(
                        right,
                        icon,
                        TextStyle {
                            foreground: Some(ink),
                            ..style
                        },
                    ),
                ])
                .height(height)
                .center_items()
                .gap(12),
            );
        }
        self.card(permissions, 4)
    }

    fn management(
        &self,
        views: &mut Vec<View<Action>>,
        page: &paired::ManagementPage,
        valid: bool,
        offline: bool,
        idle: bool,
    ) {
        use paired::Removal;
        let danger = if self.theme.dark {
            Rgb::from_hex(LYCHEE_300_DARK)
        } else {
            Rgb::from_hex(0x8f2930)
        };
        let red = TextStyle {
            foreground: Some(danger),
            ..self.body
        };
        if let Some(kind) = page.reviewing() {
            let (title, hint) = match kind {
                Removal::Forget => (
                    "Forget connection",
                    "Remove this pairing, drafts and queued work from this phone? Access on the computer won’t change.",
                ),
                Removal::Revoke => (
                    "Revoke access",
                    "End access on this computer and remove this pairing, drafts and queued work from this phone? You’ll need to pair again.",
                ),
            };
            let text = TextStyle {
                size: self.muted.size,
                ..self.body
            };
            views.push(
                note("remove-hint", hint, text, self.width)
                    .height(display(18).saturating_mul(lines(hint, text.size, self.width))),
            );
            let height = display(44)
                .max(display(21).saturating_mul(lines(title, self.body.size, self.inside())) + 16);
            views.push(
                button("confirm-remove", title, page.confirm())
                    .enabled(idle && (kind == Removal::Forget || (valid && !offline)))
                    .height(height)
                    .control_style(ControlStyle {
                        text: red,
                        fill: Some(overlay(self.theme.window, danger, 9)),
                        border: Some(overlay(self.theme.window, danger, 25)),
                        radius: 8,
                        wrap_label: true,
                        centered: true,
                        ..Default::default()
                    }),
            );
            views.push(
                button("cancel-remove", "Cancel", page.cancel())
                    .height(display(44))
                    .control_style(ControlStyle {
                        text: self.body,
                        border: Some(self.divider),
                        radius: 8,
                        ..Default::default()
                    }),
            );
        } else {
            let mut options = vec![];
            for (key, title, kind, image) in [
                (
                    "revoke-pairing",
                    "Revoke this pairing",
                    Removal::Revoke,
                    asset!("shield-check"),
                ),
                (
                    "forget-connection",
                    "Forget on this phone",
                    Removal::Forget,
                    asset!("x"),
                ),
            ] {
                if kind == Removal::Revoke && (!page.can_revoke() || !valid) {
                    continue;
                }
                let side = display(16).min(20);
                let width = self.inside().saturating_sub(side * 2 + 24);
                let style = TextStyle {
                    size: self.muted.size,
                    ..red
                };
                let count = lines(title, style.size, width);
                let caption = if count == 2 {
                    match kind {
                        Removal::Forget => "Forget on\n this phone",
                        Removal::Revoke => "Revoke this\n pairing",
                    }
                } else {
                    title
                };
                let height = display(20).saturating_mul(count) + display(16);
                options.push(
                    button(key, caption, page.review(kind))
                        .enabled(idle && (kind == Removal::Forget || !offline))
                        .height(height.max(44))
                        .control_style(ControlStyle {
                            text: style,
                            leading: true,
                            image: Some(image),
                            svg_size: Some(side),
                            wrap_label: true,
                            accessory: Some((asset!("chevron-right").png, side)),
                            trailing_caption: Some((String::new(), self.muted)),
                            accessibility_label: Some(title.into()),
                            ..Default::default()
                        }),
                );
            }
            views.push(self.card(options, 4));
        }
    }

    fn pair(
        &self,
        first: View<Action>,
        last: View<Action>,
        last_width: u16,
        stacked: bool,
    ) -> View<Action> {
        if stacked {
            let h = (first.natural_height() + last.natural_height())
                .to_u16_saturating()
                .saturating_add(4);
            column([first, last]).gap(4).height(h)
        } else {
            row([first, last.width(last_width)])
                .gap(8)
                .center_items()
                .height(display(24))
        }
    }
}

fn lines(text: &str, size: u16, width: u16) -> u16 {
    wrapped_lines(text, f64::from(width), f64::from(size) * 0.65)
}

fn note(key: Key, text: &str, style: TextStyle, width: u16) -> View<Action> {
    label(key, text)
        .height(display(21).saturating_mul(lines(text, style.size, width)))
        .control_style(ControlStyle {
            text: style,
            ..Default::default()
        })
}

impl Inbox {
    pub(in crate::companion) fn connection_details(
        &self,
        bounds: Rect,
        conn: &Connection,
    ) -> View<Action> {
        let s = Style::new(bounds.width, self.mode);
        let now = EpochMs::now().as_millis();
        let valid = conn.can_read_at(now);
        let status = if valid {
            self.access_status(true)
        } else {
            "Pairing expired or revoked"
        };
        let title = "Connection details";
        let mut size = display(17);
        while size > 14 && small_action_width(title, size) > s.width.saturating_sub(52) {
            size -= 1;
        }
        let header = row([
            self.icon_action("back", "Back", asset!("chevron-left"), Action::Back),
            heading("access-title", title)
                .height(50)
                .control_style(ControlStyle {
                    text: TextStyle { size, ..s.strong },
                    ..Default::default()
                }),
        ])
        .gap(8)
        .height(52)
        .center_items();
        let name = paired::display_name(&conn.host);
        let width = s.inside().saturating_sub(56);
        let host = note(
            "computer",
            name,
            TextStyle {
                size: display(16),
                ..s.strong
            },
            width,
        );
        let state = note("host-status", status, s.body, width.saturating_sub(15));
        let dot = if valid && !self.offline() {
            Rgb::from_hex(if s.theme.dark {
                PANDAN_400_DARK
            } else {
                0x235820
            })
        } else {
            s.muted.foreground.unwrap_or(s.divider)
        };
        let height = state.natural_height().ceil().to_u16_saturating();
        let info = column([
            host,
            row([
                spacer().height(7).width(7).background(dot).corner_radius(4),
                state,
            ])
            .gap(8)
            .height(height)
            .center_items(),
        ])
        .gap(4);
        let height = info.natural_height().ceil().to_u16_saturating().max(44);
        let icon = label("computer-icon", "")
            .width(44)
            .height(44)
            .control_style(ControlStyle {
                image: Some(asset!("monitor")),
                text: s.muted,
                ..Default::default()
            });
        let computer = row([icon, info]).gap(12).height(height).center_items();
        let mut content = vec![];
        self.pages
            .sharing_page(&mut content, &s, conn, computer, now, valid);
        let page = column([
            header,
            s.divider(),
            column(content)
                .gap(display(12))
                .scroll_y_fit("thread-grants")
                .scroll_label("Connection permissions"),
        ])
        .padding_xy(17, 4)
        .gap(8)
        .width(760);
        row([spacer(), page, spacer()]).gap(0)
    }

    pub(in crate::companion) fn settings_page(&self, bounds: Rect) -> View<Action> {
        let s = Style::new(bounds.width, self.mode);
        let page = &self.pages;
        let back = if page.models.is_some() {
            Some(("close-models", Event::CloseModels, "Default model"))
        } else if page.sharing {
            Some(("back", Event::Sharing, "Sharing & access"))
        } else {
            None
        };
        let mut header = vec![];
        let title = if let Some((key, event, title)) = back {
            header.push(self.icon_action(key, "Back", asset!("chevron-left"), Action::Page(event)));
            title
        } else {
            "Settings"
        };
        let mut size = display(22).min(32);
        let available = s
            .width
            .saturating_sub(if header.is_empty() { 0 } else { 44 });
        while size > 14 && small_action_width(title, size) > available {
            size -= 1;
        }
        header.push(
            heading("settings-title", title)
                .height(46)
                .control_style(ControlStyle {
                    text: TextStyle { size, ..s.strong },
                    ..Default::default()
                }),
        );
        let mut views = vec![row(header).gap(0).center_items().height(50)];
        if page.failed {
            views.push(note(
                "page-error",
                "Couldn’t complete the request. Try again.",
                s.muted,
                s.width,
            ));
        }
        if page.loading {
            views.push(note("page-loading", "Loading…", s.muted, s.width));
        }
        if let Some(models) = &page.models {
            let current = page.connection.as_ref().and_then(|c| c.model.as_ref());
            let items = std::iter::once((0, None))
                .chain((1u64..).zip(models.iter().map(Some)))
                .map(|(id, model)| {
                    let title = model.map_or_else(
                        || "Computer default".into(),
                        |m| format!("{}, {}", m.label, m.provider.label()),
                    );
                    let item = Item::new(id, title);
                    if model == current {
                        item.detail("Selected")
                    } else {
                        item
                    }
                });
            let estimate = display(48);
            let line = display(21);
            let width = s.width.saturating_sub(50);
            let body = s.body;
            let count = move |item: &Item| lines(item.label.as_ref(), body.size, width).clamp(1, 8);
            let rows = Rows::new(items)
                .expect("enumerated models")
                .with_variable_cells(
                    estimate,
                    move |item| estimate.max(line * count(item) + 12),
                    move |item, _| {
                        let selected = item.detail.is_some();
                        let mut parts = vec![label("name", item.label.as_ref())
                            .height(line * count(item))
                            .control_style(ControlStyle {
                                text: body,
                                cell_lines: Some(8),
                                ..Default::default()
                            })];
                        if selected {
                            parts.push(label("selected", "").width(18).height(18).control_style(
                                ControlStyle {
                                    text: s.body,
                                    image: Some(asset!("check")),
                                    ..Default::default()
                                },
                            ));
                        }
                        row(parts).gap(8).center_items().padding_xy(12, 0)
                    },
                )
                .with_dynamic_type_limit(100);
            views.push(list_box("models", "Models", rows, |id| {
                Action::Page(Event::Model(id))
            }));
            return column(views).gap(8);
        }
        let mut content = vec![];
        if let Some(conn) = &page.connection {
            let now = EpochMs::now().as_millis();
            let valid = !conn.device.revoked && conn.device.expires_at_ms > now;
            let offline = self.offline();
            let status = if valid {
                self.access_status(page.sharing)
            } else {
                "Pairing expired or revoked"
            };
            let host = paired::display_name(&conn.host);
            let computer = s
                .detail(
                    "settings-host",
                    host,
                    status,
                    asset!("monitor"),
                    Action::Connection(paired::Event::List),
                )
                .enabled(!self.commands.busy())
                .accessibility(format!("Switch computer, {host}, {status}"));
            if page.sharing {
                page.sharing_page(&mut content, &s, conn, computer, now, valid);
                content.push(s.section("connection-title", "Connection"));
                if let Some(management) = &page.management {
                    s.management(
                        &mut content,
                        management,
                        valid,
                        offline,
                        !self.commands.busy(),
                    );
                }
                if page
                    .management
                    .as_ref()
                    .is_none_or(|m| m.reviewing().is_none())
                {
                    content.push(
                        button(
                            "disconnect",
                            "Disconnect",
                            Action::Connection(paired::Event::Disconnect),
                        )
                        .height(display(44))
                        .enabled(!self.commands.busy())
                        .control_style(ControlStyle {
                            text: s.body,
                            fill: Some(s.theme.surface),
                            radius: display(12),
                            ..Default::default()
                        }),
                    );
                }
            } else {
                let hint = if valid && page.allowed(MobileScope::Prompt) {
                    "Can send prompts and replies"
                } else {
                    "View paired permissions"
                };
                let sharing = s.detail(
                    "sharing",
                    "Sharing & access",
                    hint,
                    asset!("shield-check"),
                    Action::Page(Event::Sharing),
                );
                content.push(s.section("paired-computer", "Computer"));
                content.push(s.card(vec![computer, s.divider(), sharing], 4));
                if valid && page.can_create() && conn.save_model.is_some() {
                    content.push(s.section("new-threads", "New threads"));
                    let control = if page.draft.access == ProjectAccess::ExistingOnly {
                        note(
                            "project-model",
                            "Choose a model in New thread after selecting a project.",
                            s.muted,
                            s.inside(),
                        )
                    } else {
                        let title = conn
                            .model
                            .as_ref()
                            .map_or("Computer default", |m| m.label.as_str());
                        let icon = conn
                            .model
                            .as_ref()
                            .and_then(|m| rows::logo(m.provider))
                            .unwrap_or(asset!("bot"));
                        s.detail(
                            "default-model",
                            "Default model",
                            title,
                            icon,
                            Action::Page(Event::LoadModels),
                        )
                        .enabled(!page.loading && !offline)
                    };
                    content.push(s.card(vec![control], 4));
                }
            }
        } else {
            content.push(note("offline", "No computer connected.", s.muted, s.width));
        }
        if !page.sharing {
            content.push(s.section("appearance", "Appearance"));
            content.push(s.appearance(page));
        }
        let key = if page.sharing {
            "sharing-scroll"
        } else {
            "settings-scroll"
        };
        views.push(
            column(content)
                .gap(display(12))
                .scroll_y_fit(key)
                .scroll_label(title),
        );
        column(views).gap(12)
    }
}

impl Pages {
    fn sharing_page(
        &self,
        views: &mut Vec<View<Action>>,
        s: &Style,
        conn: &Connection,
        computer: View<Action>,
        now: i64,
        valid: bool,
    ) {
        let mut details = vec![computer];
        if let Some(origin) = self.origin.as_deref() {
            details.push(note("host-origin", origin, s.muted, s.inside()));
        }
        details.extend([spacer().height(8), s.divider(), spacer().height(8)]);
        let age = if valid {
            format!(
                "Expires {}",
                quota_countdown(conn.device.expires_at_ms / 1000, now / 1000)
            )
        } else {
            "Expired or revoked".into()
        };
        let device = paired::display_name(&conn.device.name);
        let right = small_action_width(&age, s.body.size);
        let stacked = right
            .saturating_add(8)
            .saturating_add(small_action_width(device, s.body.size))
            > s.inside();
        details.push(s.pair(
            note("device", device, s.body, s.inside()),
            note("expires", &age, s.body, s.inside()),
            right,
            stacked,
        ));
        views.push(s.card(details, display(12)));
        let total = OPTIONAL_SCOPES.len() + 1;
        let count = format!(
            "{} of {total}",
            if valid { conn.device.scopes.len() } else { 0 }
        );
        let title = "Phone permissions";
        let right = small_action_width(&count, s.body.size);
        let stacked = right
            .saturating_add(8)
            .saturating_add(small_action_width(title, display(11)))
            > s.width;
        views.push(s.pair(
            s.section("scopes", title),
            note("grant-count", &count, s.body, s.width),
            right,
            stacked,
        ));
        views.push(s.permissions(conn, valid));
        views.push(note(
            "access-hint",
            "Change permissions by pairing again from Sharing & access on your computer.",
            s.muted,
            s.width,
        ));
    }
}
