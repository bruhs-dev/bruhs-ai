use super::*;
use bruhs_ui::controls::ButtonStyle;

impl Life {
    fn domains(&self) -> [(Key, &'static str, Action, bool); 2] {
        let finance = self.kind.finance();
        [
            (
                "life-finance",
                "Finance",
                edit(Command::Section(Kind::Spend)),
                finance,
            ),
            (
                "life-health",
                "Health",
                edit(Command::Section(Kind::Workout)),
                !finance,
            ),
        ]
    }

    pub(super) fn domain_sidebar(&self) -> View<Action> {
        let theme = appearance::theme();
        let choices = self
            .domains()
            .into_iter()
            .zip([icons::TRENDING_UP, icons::ACTIVITY]);
        let rows = choices.map(|((key, title, change, selected), icon)| {
            let item = button(key, title, change)
                .radio_group("life-domain", selected)
                .enabled(self.ready())
                .height(36)
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    svg: Some(appearance::icon(icon, "").bytes),
                    svg_spacing: 8,
                    text_padding: Some((8, 0)),
                    ..Default::default()
                });
            if selected {
                item.background(theme.selection).corner_radius(7)
            } else {
                item
            }
        });
        column(rows.chain([spacer()])).gap(4).padding_xy(8, 0)
    }

    pub(super) fn result_bar(&self, single: bool, height: u16) -> View<Action> {
        let theme = appearance::theme();
        let ink = Some(appearance::fruit(0xa4cff9, 0x144881));
        let result = if single {
            label("life-notice", self.notice.as_str())
                .height(height)
                .control_style(ControlStyle {
                    line_height: Some(f64::from(height)),
                    text: peel::TextStyle {
                        foreground: ink,
                        ..theme.body
                    },
                    ..Default::default()
                })
        } else {
            let mut text = TextBuffer::default();
            text.push(&self.notice);
            document(
                "life-notice",
                "Life notice",
                text.snapshot().start_at_top(true),
            )
        };
        if !cfg!(target_os = "macos") {
            return result;
        }
        let dismiss = button(
            "life-notice-dismiss",
            "Dismiss",
            edit(Command::DismissNotice(self.notice_binding.clone())),
        )
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: ink,
                ..appearance::small_action()
            },
            ..Default::default()
        })
        .button_binding(&self.notice_binding)
        .width(68)
        .height(28);
        let bar = row([result, dismiss]).gap(6).center_items();
        if single {
            bar.padding_xy(8, 0)
                .background(bruhs_ui::controls::overlay(
                    theme.window,
                    appearance::fruit(0x4695ec, 0x5588ce),
                    10,
                ))
                .corner_radius(4)
        } else {
            bar
        }
    }

    fn tools(&self) -> View<Action> {
        let controls = appearance::controls();
        let icon = |key, title, path, action| {
            controls
                .small_icon(
                    key,
                    title,
                    appearance::icon(path, "").bytes,
                    action,
                    ButtonStyle::Ghost,
                    appearance::theme().window,
                )
                .width(28)
        };
        row([
            icon(
                "life-refresh",
                "Refresh",
                icons::REFRESH,
                edit(Command::Refresh),
            )
            .enabled(self.pending == Pending::Idle),
            icon(
                "life-chat",
                "Chat",
                icons::MESSAGE_SQUARE,
                action(Event::Chat),
            ),
        ])
        .width(60)
        .gap(4)
        .height(28)
    }
}

impl Sidebar {
    pub(super) fn life_header(
        &self,
        compact: bool,
        width: f64,
        dashboard: bool,
        notice: Option<View<Action>>,
    ) -> Vec<View<Action>> {
        let life = &self.dock.life;
        let sidebar = self.visible && !compact;
        let finance = life.kind.finance();
        let full = width >= 728.;
        let separate = !sidebar && width < 448.;
        let controls = appearance::controls();
        let canvas = appearance::theme().window;
        let title = if separate {
            "Life"
        } else if finance {
            "Finance"
        } else {
            "Health"
        };
        let back = if compact {
            row([
                spacer().width(self.title_inset),
                button("back", "Threads", Action::Back)
                    .icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
                    .width(28),
            ])
            .gap(0)
            .width(self.title_inset + 28)
        } else {
            self.dock_back(false)
        };
        let mut bar = vec![back, heading("life-title", title)];
        let domains = || controls.segmented_fit("life-domain", canvas, life.domains());
        if life.ready() {
            if !sidebar && !separate {
                bar.push(domains());
            }
            let tool = |key, title, icon, event, style| {
                if full {
                    controls
                        .small_button(key, title, Some(icon), event, style, canvas)
                        .accessibility(title)
                } else {
                    controls
                        .small_icon(key, title, icon, event, style, canvas)
                        .width(28)
                }
            };
            if let Some(result) = notice {
                bar.push(result.width(372).height(32));
            }
            if self.dock.library.writable {
                bar.push(
                    tool(
                        "life-primary-entry",
                        if finance {
                            "Add transaction"
                        } else {
                            "Log workout"
                        },
                        appearance::tinted_icon(
                            icons::PLUS,
                            peel::Rgb::from_hex(controls.prose.palette.surface[0]),
                        ),
                        edit(Command::Primary(life.binding.clone())),
                        ButtonStyle::Primary,
                    )
                    .button_binding(&life.binding),
                );
            }
            bar.push(
                tool(
                    "life-ask",
                    "Ask agent",
                    appearance::icon(icons::BOT, "").bytes,
                    edit(Command::Ask),
                    ButtonStyle::Ghost,
                )
                .enabled(self.can_append_workspace_prompt()),
            );
        }
        if dashboard || !life.ready() {
            bar.push(life.tools());
        }
        let mut parts = vec![row(bar).gap(6).height(32).center_items()];
        if separate && life.ready() {
            parts.push(
                row([domains(), spacer(), life.tools()])
                    .gap(4)
                    .center_items()
                    .height(34),
            );
        }
        parts
    }

    pub(super) fn life_sections(
        &self,
        pages: [View<Action>; 4],
        width: f64,
        sidebar: bool,
    ) -> View<Action> {
        let pages = row(pages).gap(3);
        if !sidebar && width < 448. {
            return pages.height(34);
        }
        let mut row_items = if width >= 540. {
            vec![pages.width(404), spacer()]
        } else {
            vec![pages]
        };
        row_items.push(self.dock.life.tools());
        row(row_items).center_items().gap(6).height(34)
    }
}
