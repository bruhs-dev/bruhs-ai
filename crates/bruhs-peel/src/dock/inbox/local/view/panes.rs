use super::*;

const FILTERS: [(Key, &str); 5] = [
    ("local-inbox", icons::INBOX),
    ("local-unread", icons::MAIL),
    ("local-snoozed", icons::CLOCK),
    ("local-archived", icons::ARCHIVE),
    ("local-all", icons::LAYERS),
];

pub(super) fn plain(icon: &'static str) -> ControlStyle {
    ControlStyle {
        text: appearance::theme().body,
        svg: Some(appearance::icon(icon, "").bytes),
        svg_spacing: 6,
        centered: true,
        ..Default::default()
    }
}

pub(super) fn participants(item: &Conversation) -> View<Action> {
    if item.source != InboxSource::Email {
        return label("local-participants", item.source_and_participants());
    }

    let value = item
        .participants
        .iter()
        .map(|person| {
            let address = person.address.trim();
            if !address.is_empty() && address != person.display_name {
                format!("{} <{address}>", person.display_name)
            } else {
                person.display_name.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let text = label("local-participants", &value).control_style(ControlStyle {
        text: appearance::theme().body,
        truncate_tail: true,
        ..Default::default()
    });

    row([
        label("local-email", "")
            .width(15)
            .height(15)
            .control_style(ControlStyle {
                svg: Some(appearance::icon(icons::MAIL, "").bytes),
                text: appearance::theme().secondary,
                ..Default::default()
            }),
        text.accessibility(format!("Email, {value}")),
    ])
    .gap(5)
    .center_items()
}
pub(super) fn card(item: &Item, theme: peel::Theme) -> View<()> {
    let date = item.footer.as_deref().unwrap_or_default();
    let sender = label("local-card-sender", item.label.as_ref()).control_style(ControlStyle {
        text: if item.emphasized {
            peel::TextStyle {
                font: appearance::medium(),
                ..theme.body
            }
        } else {
            theme.body
        },
        ..Default::default()
    });
    let stamp = label("local-card-date", date)
        .width(appearance::small_action_width(date, 13) + 4)
        .control_style(ControlStyle {
            text: theme.secondary,
            trailing: true,
            ..Default::default()
        });
    let prefix = if item.trailing.as_deref() == Some("Draft") {
        "Draft · "
    } else {
        ""
    };
    let subject = item.detail.as_deref().unwrap_or_default();
    let preview = item.footer_lead.as_deref().unwrap_or_default();
    let value = if preview.is_empty() {
        format!("{prefix}{subject}")
    } else {
        format!("{prefix}{subject} – {preview}")
    };
    let line =
        label("local-card-subject", value.replace(['\r', '\n'], " ")).control_style(ControlStyle {
            text: theme.body,
            ..Default::default()
        });
    column([
        row([sender, stamp]).height(20).center_items(),
        line.height(20),
    ])
    .padding_xy(12, 9)
    .gap(2)
}

impl Local {
    pub(super) fn empty(&self) -> View<Action> {
        let (title, detail, action) = if self.data.conversations.is_empty() {
            (
                "No conversations yet.",
                "Imported conversations stay on this device.",
                self.writable.then(|| {
                    appearance::controls().button(
                        "local-empty-import",
                        "Import a message",
                        command(Command::Import),
                        bruhs_ui::controls::ButtonStyle::Primary,
                        appearance::theme().window,
                    )
                }),
            )
        } else if !self.query.trim().is_empty() {
            (
                "No matching conversations.",
                "Try another search or choose All.",
                Some(control(
                    "local-empty-clear",
                    "Clear search",
                    Command::ClearSearch,
                )),
            )
        } else {
            (
                self.filter.empty_message(),
                if self.writable {
                    "Import a message or choose another view."
                } else {
                    "Choose another view."
                },
                (self.filter != InboxFilter::All)
                    .then(|| control("local-empty-all", "Show all", Command::ShowAll)),
            )
        };
        let mut body = vec![
            message("local-empty", title).height(36),
            message("local-empty-detail", detail).height(42),
        ];
        if let Some(action) = action {
            body.push(row([action.width(186), spacer()]).height(32));
        }
        body.push(spacer());
        column(body).gap(8)
    }

    pub(super) fn folders(&self) -> View<Action> {
        let counts = self.counts;
        let theme = appearance::theme();
        let rows = FILTERS
            .into_iter()
            .zip(InboxFilter::ALL)
            .map(|((key, icon), filter)| {
                let count = match filter {
                    InboxFilter::Inbox => counts.open,
                    InboxFilter::Unread => counts.unread,
                    InboxFilter::Snoozed => counts.snoozed,
                    InboxFilter::Archived | InboxFilter::All => 0,
                };
                let trailing = cfg!(target_os = "macos") && count > 0;
                let title = if count > 0 && !trailing {
                    format!("{}  {count}", filter.label())
                } else {
                    filter.label().to_owned()
                };
                let active = self.filter == filter;
                let control = button(key, title, command(Command::Filter(filter)))
                    .radio_group("local-filters", active)
                    .control_style(ControlStyle {
                        text: theme.body,
                        svg: Some(appearance::icon(icon, "").bytes),
                        svg_spacing: 8,
                        accessibility_label: trailing
                            .then(|| format!("{}, {count}", filter.label())),
                        trailing_caption: trailing.then(|| (count.to_string(), theme.secondary)),
                        leading: true,
                        text_padding: Some((8, 0)),
                        ..Default::default()
                    })
                    .height(30);
                if active {
                    control.background(theme.selection).corner_radius(7)
                } else {
                    control
                }
            });
        column(
            rows.chain([
                spacer().height(14),
                label("local-account-title", "Accounts")
                    .height(24)
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        ..Default::default()
                    }),
                self.accounts_view(),
            ]),
        )
        .gap(4)
    }

    pub(super) fn tabs(&self, narrow: bool) -> Vec<View<Action>> {
        tabs(
            InboxFilter::ALL
                .into_iter()
                .zip(FILTERS)
                .map(|(filter, (key, _))| {
                    tab(
                        key,
                        filter.label(),
                        Command::Filter(filter),
                        "local-filters",
                        self.filter == filter,
                    )
                })
                .collect(),
            narrow,
        )
    }

    pub(super) fn neighbours(&self) -> View<Action> {
        let mut list = list_box(NEIGHBOURS, "Local conversations", self.rows.clone(), |id| {
            command(Command::Open(id))
        });
        if let Some(i) = self
            .ids
            .iter()
            .position(|id| self.selected.as_ref() == Some(id))
        {
            let key = self.rows.items()[i].id;
            list = list.initial_selection(key).active_row(key);
        }
        list
    }

    pub(super) fn search(&self, connected: bool) -> View<Action> {
        let mut bar = vec![input(QUERY, "Search conversations", &self.query, |s| {
            command(Command::Query(s))
        })
        .navigates(NEIGHBOURS)];
        let style = ControlStyle {
            text: appearance::theme().body,
            centered: true,
            ..Default::default()
        };
        if connected {
            bar.push(
                button("local-connected", "Email", command(Command::Connected))
                    .width(32)
                    .icon(appearance::icon(icons::MAIL, "").bytes)
                    .control_style(style.clone())
                    .accessibility("Connected email"),
            );
        }
        if self.writable {
            bar.push(
                button("local-import", "Import", command(Command::Import))
                    .width(32)
                    .icon(appearance::icon(icons::PLUS, "").bytes)
                    .control_style(style)
                    .accessibility("Import conversation"),
            );
        }
        row(bar).height(32).gap(4).center_items()
    }
}

pub(super) fn separator() -> View<Action> {
    spacer()
        .height(1)
        .background(peel::Rgb::from_hex(appearance::prose().palette.surface[2]))
}

pub(super) fn flags(item: &Conversation) -> Option<View<Action>> {
    let title = match (
        item.labels.iter().any(|v| v == "important"),
        item.snoozed_until_ms.is_some_and(|ms| ms > now()),
    ) {
        (true, true) => "Important · Snoozed",
        (true, false) => "Important",
        (false, true) => "Snoozed",
        (false, false) => return None,
    };
    Some(
        label("local-message-state", title)
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(peel::Rgb::from_hex(appearance::prose().palette.accent[2])),
                    ..appearance::small_action()
                },
                ..Default::default()
            })
            .height(20),
    )
}
