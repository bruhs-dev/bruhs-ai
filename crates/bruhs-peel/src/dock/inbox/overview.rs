use super::*;
use bruhs_models::secrets::review_text;

pub(super) const LIST: Key = "inbox-overview";

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Target {
    Manage,
    Mail,
    Access,
    Grant(Arc<str>),
    Calendar,
    Show(Arc<str>),
}

#[derive(Default)]
pub(super) struct Overview {
    pub(super) details: bool,
    pub(super) cursor: Option<Target>,
    rows: Rows,
    targets: Vec<(usize, Target)>,
    generation: u32,
}

pub(super) fn calendar_status(c: &GoogleCalendarSyncState) -> String {
    if c.paused {
        CALENDAR_PAUSED.to_owned()
    } else if c.last_error.is_some() {
        "Calendar sync failed. Try syncing again.".to_owned()
    } else if let Some(last) = c.last_synced_at.and_then(|ms| EpochMs::new(ms).ok()) {
        calendar_synced(&format_relative_ms(
            last,
            EpochMs::now(),
            RelativeTimeStyle::Ago,
        ))
    } else {
        CALENDAR_NOT_SYNCED.to_owned()
    }
}

pub(super) const RAIL_ROW: u16 = if cfg!(target_os = "macos") { 26 } else { 36 };

pub(super) fn rail_cell(item: &Item, theme: peel::Theme) -> View<()> {
    column([
        spacer().height(4),
        label("calendar-name", &*item.label).control_style(ControlStyle {
            text: peel::TextStyle {
                size: 12,
                ..theme.body
            },
            ..Default::default()
        }),
    ])
    .gap(0)
}

pub(super) fn calendar_item(id: u64, calendar: &Calendar) -> Item {
    let mut item = Item::new(id, calendar.name.as_str()).checked(calendar.sync_enabled);
    if let Some(tag) = calendar.color.as_deref() {
        let palette = appearance::prose().palette;
        let color = match tag {
            "persimmon" => palette.accent[4],
            "blueberry" => 0x3a7fcb,
            "pandan" => 0x3f9931,
            "lychee" => 0xdf3f37,
            "durian" => 0xcd8e0d,
            "mangosteen" => 0x8a5fb5,
            "dragonfruit" => 0xd04388,
            _ => palette.text[4],
        };
        item = item.check_color(peel::Rgb::from_hex(color));
    }
    item
}

impl Overview {
    pub(super) fn rebuild(
        &mut self,
        accounts: &[InboxAccount],
        calendars: &[Calendar],
        access: &access::Access,
        selected: usize,
    ) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("account view generation");
        self.targets.clear();
        let mut items = Vec::new();
        let mut by_account = std::collections::HashMap::<_, Vec<_>>::new();
        for calendar in calendars {
            by_account
                .entry(bruhs_models::google_account(calendar.account.as_deref()))
                .or_default()
                .push(calendar);
        }
        for (index, account) in accounts.iter().enumerate() {
            let mut push = |target, mut item: Item| {
                item.id = (u64::from(self.generation) << 32)
                    | u64::from(u32::try_from(items.len()).expect("account row count"));
                self.targets.push((index, target));
                items.push(item);
            };
            let address = review_text(&account.address);
            let name = if address.is_empty() {
                account.provider.name()
            } else {
                &address
            };
            push(Target::Manage, Item::new(0, name).indent(30).trailing("⋯"));
            let mut mail = Item::new(0, INBOX_MAIL)
                .switch(account.mail.is_some())
                .check_label(format!("{INBOX_MAIL}: {name}"))
                .indent(54);
            if let Some(connection) = account.mail.as_ref().filter(|m| mail_needs_attention(m)) {
                mail = mail.trailing(
                    if connection.state == bruhs_models::connections::ConnectionState::Unavailable {
                        MAIL_KEYCHAIN
                    } else {
                        MAIL_NEEDS_SIGN_IN
                    },
                );
            }
            push(Target::Mail, mail);
            if let Some(summary) = access.summary_for(account) {
                let expanded = !self.details && index == selected && access.inline();
                push(
                    Target::Access,
                    Item::new(0, summary)
                        .leading(if expanded { "⌄" } else { "›" })
                        .indent(54),
                );
                if expanded {
                    for (key, agent) in access.agents() {
                        let label = match &agent.detail {
                            Some(detail) => format!("{}, {detail}", agent.label),
                            None => agent.label.to_string(),
                        };
                        push(
                            Target::Grant(key.into()),
                            Item::new(0, label.as_str())
                                .switch(agent.checked.unwrap_or_default())
                                .check_label(format!("{label}: {name}"))
                                .indent(78),
                        );
                    }
                }
            }
            if !account.provider.has_calendar() {
                continue;
            }
            let state = account.calendar.as_ref();
            let mut calendar = Item::new(0, INBOX_CALENDAR)
                .switch(state.is_some_and(|s| !s.paused))
                .check_label(format!("{INBOX_CALENDAR}: {name}"))
                .indent(54);
            if let Some(s) = state {
                calendar = calendar.trailing(calendar_status(s));
            }
            push(Target::Calendar, calendar);
            if let Some(s) = state.filter(|s| !s.paused) {
                if let Some(entries) = by_account.get(s.account_id()) {
                    for &c in entries {
                        let mut row = calendar_item(0, c)
                            .indent(54)
                            .check_label(format!("{}: {name}", c.name));
                        if c.primary {
                            row = row.trailing(PRIMARY_CALENDAR);
                        }
                        push(Target::Show(c.id.as_str().into()), row);
                    }
                }
            }
        }
        self.rows = Rows::new(items).expect("unique account controls");
    }

    pub(super) fn lookup(&mut self, id: u64, desired: Option<bool>) -> Option<(usize, Target)> {
        let i = self.rows.position(id)?;
        if desired.is_some()
            && (self.rows.items()[i].checked.is_none() || self.rows.items()[i].checked == desired)
        {
            return None;
        }
        let entry = self.targets.get(i)?;
        self.cursor = Some(entry.1.clone());
        Some(entry.clone())
    }

    pub(super) fn restore(&self, index: usize, target: Target, cx: &mut Context<Action>) {
        if self.rows.items().is_empty() {
            cx.focus("inbox-google");
            return;
        }
        if let Some(i) = self
            .targets
            .iter()
            .position(|(i, t)| *i == index && *t == target)
        {
            cx.select(LIST, self.rows.items()[i].id);
        }
        cx.focus(LIST);
    }

    pub(super) fn list(&self, selected: usize) -> View<Action> {
        let list = list_box(LIST, INBOX_ACCOUNTS, self.rows.clone(), |id| {
            edit(Edit::Overview(id, None))
        })
        .on_check(|id, value| edit(Edit::Overview(id, Some(value))))
        .without_default_selection();
        let list =
            if let Some(i) = self.targets.iter().position(|(index, target)| {
                *index == selected && Some(target) == self.cursor.as_ref()
            }) {
                list.initial_selection(self.rows.items()[i].id)
            } else {
                list
            };
        let count = u16::try_from(self.targets.len()).unwrap_or(u16::MAX);
        column([list])
            .padding_xy(6, 8)
            .background(appearance::theme().surface)
            .corner_radius(12)
            .height(
                count
                    .saturating_mul(Rows::CHECK_ROW_HEIGHT)
                    .saturating_add(16),
            )
    }
}
