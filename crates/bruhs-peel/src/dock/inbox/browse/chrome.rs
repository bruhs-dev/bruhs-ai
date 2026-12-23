use super::*;

pub(super) fn plain() -> ControlStyle {
    ControlStyle {
        text: peel::TextStyle {
            foreground: appearance::theme().body.foreground,
            ..appearance::small_action()
        },
        centered: true,
        ..Default::default()
    }
}

pub(super) fn hint(key: Key, name: impl Into<peel::Caption>) -> View<Action> {
    label(key, name).control_style(ControlStyle {
        text: appearance::small_label(),
        ..Default::default()
    })
}

const ACCOUNT_KEYS: [Key; 3] = ["mail-account-1", "mail-account-2", "mail-account-3"];

impl Browse {
    pub(super) fn folders(&self, composer: Option<&mail::Composer>) -> View<Action> {
        let theme = appearance::theme();
        let folders = [
            ("mail-folder-inbox", icons::INBOX),
            ("mail-folder-unread", icons::MAIL),
            ("mail-folder-snoozed", icons::CLOCK),
            ("mail-folder-archived", icons::ARCHIVE),
            ("mail-folder-all", icons::LAYERS),
        ];
        let rows = folders
            .into_iter()
            .zip(InboxFilter::ALL)
            .map(|((key, icon), filter)| {
                let active = composer.is_none() && self.filter == filter;
                let name = filter.label();
                button(key, name, change(Change::Filter(filter)))
                    .control_style(ControlStyle {
                        text: theme.body,
                        svg: Some(appearance::icon(icon, "").bytes),
                        svg_spacing: 8,
                        leading: true,
                        text_padding: Some((8, 0)),
                        accessibility_label: Some(if active {
                            format!("{name}, selected")
                        } else {
                            name.to_owned()
                        }),
                        ..Default::default()
                    })
                    .enabled(
                        self.mailbox().is_some() && composer.is_none_or(mail::Composer::can_leave),
                    )
                    .height(30)
            });
        column(rows.chain([spacer()])).padding(8).gap(4)
    }

    pub(super) fn account_switcher(&self, width: f64) -> View<Action> {
        let count = self.accounts.items().len();
        let status = hint("mail-account-status", self.sync_status());
        if count == 0 {
            return status.height(32);
        }
        if count > ACCOUNT_KEYS.len() || (count == 3 && width < 970.) {
            return row([self.accounts().width(395), status]).height(78);
        }
        let mut accounts = vec![];
        for (index, (item, key)) in self.accounts.items().iter().zip(ACCOUNT_KEYS).enumerate() {
            let mailbox = &self.snapshot.as_ref().expect("account snapshot").mailboxes[index];
            let title = format!("{}: {} threads", item.label, mailbox.threads);
            let width = appearance::small_action_width(&title, 13)
                .saturating_add(24)
                .clamp(162, 286);
            let active = self.account == index;
            let theme = appearance::theme();
            let description = format!(
                "{}, {title}{}",
                mailbox.provider.name(),
                if active { ", selected" } else { "" }
            );
            let tab = button(key, title, change(Change::Account(item.id)))
                .enabled(self.can_switch_account())
                .control_style(ControlStyle {
                    fill: active.then_some(theme.selection),
                    accessibility_label: Some(description),
                    radius: 7,
                    ..plain()
                })
                .width(width);
            accounts.push(if active {
                tab.background(theme.selection).corner_radius(7)
            } else {
                tab
            });
        }
        accounts.push(status);
        row(accounts)
            .height(32)
            .gap(8)
            .center_items()
            .accessibility_group("mail-accounts", "Saved mail accounts")
    }

    pub(super) fn header(&self, parts: &mut Vec<View<Action>>, local: bool, width: f64) {
        let title = column([
            heading("mail-title", "Email").height(26),
            hint(
                "mail-subtitle",
                "Connected Gmail and Outlook, saved on this server.",
            )
            .height(20),
        ])
        .gap(0)
        .height(46);
        let mut actions = Vec::new();
        if local {
            actions.push(
                button(
                    "mail-local",
                    "Imported conversations",
                    edit(Edit::Local(local::Command::Local)),
                )
                .control_style(plain())
                .width(205),
            );
        }
        actions.extend([
            button("mail-settings", "Connections", open("mail-settings"))
                .control_style(plain())
                .width(117),
            button(REFRESH, "Refresh", change(Change::Refresh))
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::REFRESH, "").bytes),
                    svg_spacing: 6,
                    ..plain()
                })
                .width(98),
        ]);
        self.sync_actions(&mut actions);
        let actions = row(actions).gap(4).height(32);
        let buttons = if local { 665 } else { 456 };
        if width >= f64::from(buttons) + 275. {
            parts.push(
                row([title, actions.width(buttons)])
                    .center_items()
                    .height(52),
            );
        } else {
            parts.extend([title, actions]);
        }
        parts.push(spacer().background(appearance::theme().surface).height(1));
        parts.push(self.account_switcher(width));
    }
}

pub(super) fn card(item: &Item, theme: peel::Theme) -> View<()> {
    let sender = if item.emphasized {
        item.label.strip_prefix("Unread · ").unwrap_or(&item.label)
    } else {
        &item.label
    };
    let title = label("mail-card-sender", sender).control_style(ControlStyle {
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
    let date = item.footer.as_deref().unwrap_or_default();
    let right = label("mail-card-date", date)
        .width(appearance::small_action_width(date, 13).saturating_add(4))
        .control_style(ControlStyle {
            text: theme.secondary,
            trailing: true,
            ..Default::default()
        });
    let subject = label(
        "mail-card-subject",
        item.detail.as_deref().unwrap_or_default(),
    )
    .control_style(ControlStyle {
        text: theme.body,
        ..Default::default()
    });
    let preview = label(
        "mail-card-preview",
        item.footer_lead.as_deref().unwrap_or_default(),
    )
    .control_style(ControlStyle {
        text: theme.secondary,
        ..Default::default()
    });
    column([
        row([title, right]).height(20).center_items(),
        subject.height(20),
        preview.height(20),
    ])
    .padding_xy(16, 11)
    .gap(3)
}
