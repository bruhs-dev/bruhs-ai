use super::*;
use bruhs_models::{
    apps::{
        bruh_access_names, AppsListing, GRANTS_LABEL, MAILBOXES_UNAVAILABLE, NO_BRUHS_FOR_APPS,
    },
    connections::{ConnectionState, ServiceProvider},
    crew::{
        apps_ready, apps_reason, grant_switch_on, set_listing_grant, AppGrant, ServiceNotice,
        APPS_NEED_ASK,
    },
    secrets::review_text,
};

const LIST: Key = "inbox-bruhs";
const REFRESH: Key = "inbox-refresh";

#[derive(PartialEq)]
struct Mailbox {
    id: String,
    provider: ServiceProvider,
    address: String,
}

#[derive(Default)]
pub(super) struct Access {
    pub(super) open: bool,
    mailbox: Option<Mailbox>,
    listing: Option<AppsListing>,
    read_error: Option<String>,
    grant_error: Option<String>,
    pending: Option<(String, AppGrant, bool)>,
    selected: Option<String>,
    generation: u32,
    rows: Rows,
    summary: String,
    blocked: Option<&'static str>,
}

impl Access {
    pub(super) fn select(&mut self, account: Option<&InboxAccount>) {
        let next = account.and_then(|a| {
            let mail = a.mail.as_ref()?;
            let id = mail.mailbox_id.as_ref()?;
            (mail.state == ConnectionState::Connected && !id.is_empty()).then(|| Mailbox {
                id: id.clone(),
                provider: mail.provider,
                address: review_text(&a.address),
            })
        });
        if self.mailbox != next {
            self.open = false;
            self.selected = None;
            self.grant_error = None;
            self.mailbox = next;
            self.rebuild();
        }
    }

    fn verified(listing: &AppsListing) -> Option<AppsListing> {
        let mut ids = std::collections::HashSet::with_capacity(listing.bruhs.len());
        listing
            .bruhs
            .iter()
            .all(|bruh| !bruh.agent_id.is_empty() && ids.insert(&bruh.agent_id))
            .then(|| listing.clone())
    }

    pub(super) fn receive(&mut self, data: &InboxData, same_mail: bool) -> bool {
        if let Some((agent, grant, on)) = self.pending.take() {
            self.grant_error.clone_from(&data.access_error);
            if let Some(listing) = &data.apps {
                self.listing = Self::verified(listing);
            } else if let Some(error) = &data.error {
                self.listing = None;
                self.grant_error = Some(error.clone());
            } else if let Some(listing) = &mut self.listing {
                if self.grant_error.is_none() {
                    set_listing_grant(listing, &agent, &grant, on);
                }
            }
            self.rebuild();
            return true;
        }
        if !same_mail || data.apps.is_some() || data.access_error.is_some() {
            self.listing = data.apps.as_ref().and_then(Self::verified);
            self.read_error.clone_from(&data.access_error);
            self.grant_error = None;
            self.rebuild();
        }
        false
    }

    fn rebuild(&mut self) {
        self.generation = self.generation.checked_add(1).expect("access generation");
        self.rows = Rows::default();
        self.summary = GRANTS_LABEL.into();
        self.blocked = Some(MAILBOXES_UNAVAILABLE);
        let (Some(mailbox), Some(listing)) = (&self.mailbox, &self.listing) else {
            return;
        };
        if !apps_ready(listing.protocol) {
            self.blocked = Some(
                apps_reason(Some(listing.protocol)).unwrap_or(ServiceNotice::ServingOld.message()),
            );
            return;
        }
        if !listing
            .mailboxes
            .iter()
            .any(|item| item.mailbox_id == mailbox.id && item.provider == mailbox.provider)
        {
            return;
        }
        if listing.bruhs.is_empty() {
            self.blocked = Some(NO_BRUHS_FOR_APPS);
            return;
        }
        self.blocked = None;
        let grant = AppGrant::Mailbox {
            mailbox_id: mailbox.id.clone(),
        };
        let mut names = Vec::new();
        let mut rows = Vec::with_capacity(listing.bruhs.len());
        for (i, bruh) in listing.bruhs.iter().enumerate() {
            let checked = self
                .pending
                .as_ref()
                .filter(|(id, target, _)| *id == bruh.agent_id && target == &grant)
                .map_or_else(|| grant_switch_on(bruh, &grant), |(_, _, on)| *on);
            let name = review_text(&bruh.name);
            if checked {
                names.push(name.clone());
            }
            let id = (u64::from(self.generation) << 32) | u64::try_from(i).expect("bruh index");
            let mut item = Item::new(id, name).checked(checked);
            if bruh.unavailable.is_some() {
                item = item.detail(APPS_NEED_ASK);
            }
            rows.push(item);
        }
        self.summary = format!("{GRANTS_LABEL}: {}", bruh_access_names(&names));
        self.rows = Rows::new(rows).expect("distinct access rows");
    }

    pub(super) fn summary_for(&self, account: &InboxAccount) -> Option<String> {
        let mail = account.mail.as_ref()?;
        let id = mail.mailbox_id.as_deref()?;
        if mail.state != ConnectionState::Connected || id.is_empty() {
            return None;
        }
        if self
            .mailbox
            .as_ref()
            .is_some_and(|m| m.id == id && m.provider == mail.provider)
        {
            return Some(self.summary.clone());
        }
        let Some(listing) = self.listing.as_ref().filter(|listing| {
            !listing.bruhs.is_empty()
                && apps_ready(listing.protocol)
                && listing
                    .mailboxes
                    .iter()
                    .any(|m| m.mailbox_id == id && m.provider == mail.provider)
        }) else {
            return Some(GRANTS_LABEL.into());
        };
        let grant = AppGrant::Mailbox {
            mailbox_id: id.into(),
        };
        let names: Vec<_> = listing
            .bruhs
            .iter()
            .filter(|bruh| grant_switch_on(bruh, &grant))
            .map(|bruh| review_text(&bruh.name))
            .collect();
        Some(format!("{GRANTS_LABEL}: {}", bruh_access_names(&names)))
    }

    pub(super) fn button(&self, idle: bool) -> Option<View<Action>> {
        self.mailbox.as_ref()?;
        Some(
            button(
                "inbox-access",
                self.summary.clone(),
                edit(Edit::Access(u64::from(self.generation))),
            )
            .enabled(idle)
            .height(34),
        )
    }

    pub(super) fn expand(&mut self, cx: &mut Context<Action>) {
        self.open = self.mailbox.is_some();
        if self.blocked.is_some() {
            self.restore_focus(cx);
        } else {
            cx.focus(overview::LIST);
        }
    }

    pub(super) fn inline(&self) -> bool {
        self.open && self.blocked.is_none()
    }

    pub(super) fn inline_error(&self) -> Option<&str> {
        self.grant_error.as_deref().or(self.read_error.as_deref())
    }

    pub(super) fn agents(&self) -> impl Iterator<Item = (&str, &Item)> {
        self.listing
            .iter()
            .flat_map(|l| &l.bruhs)
            .zip(self.rows.items())
            .map(|(agent, row)| (agent.agent_id.as_str(), row))
    }

    pub(super) fn change_agent(&mut self, agent: &str, on: Option<bool>) -> Option<InboxRequest> {
        let id = self.agents().find(|(key, _)| *key == agent)?.1.id;
        self.change(id, on)
    }

    pub(super) fn show(&mut self, generation: u64, cx: &mut Context<Action>) {
        if generation == u64::from(self.generation) && self.mailbox.is_some() && !self.open {
            self.open = true;
            self.restore_focus(cx);
        }
    }

    pub(super) fn close(&mut self) -> bool {
        if !std::mem::take(&mut self.open) {
            return false;
        }
        self.rebuild();
        true
    }

    pub(super) fn restore_focus(&self, cx: &mut Context<Action>) {
        if !self.open {
            cx.focus("settings-close");
        } else if self.blocked.is_some() {
            cx.focus(REFRESH);
        } else {
            if let Some(row) = self
                .agents()
                .find_map(|(key, row)| (self.selected.as_deref() == Some(key)).then_some(row))
            {
                cx.select(LIST, row.id);
            }
            cx.focus(LIST);
        }
    }

    pub(super) fn change(&mut self, id: u64, on: Option<bool>) -> Option<InboxRequest> {
        if !self.open || self.blocked.is_some() || self.pending.is_some() {
            return None;
        }
        let index = self.rows.position(id)?;
        let current = self.rows.items()[index].checked?;
        if on == Some(current) {
            return None;
        }
        let agent_id = self.listing.as_ref()?.bruhs.get(index)?.agent_id.clone();
        let mailbox_id = self.mailbox.as_ref()?.id.clone();
        self.grant_error = None;
        self.selected = Some(agent_id.clone());
        self.pending = Some((
            agent_id.clone(),
            AppGrant::Mailbox {
                mailbox_id: mailbox_id.clone(),
            },
            !current,
        ));
        self.rebuild();
        Some(InboxRequest::SetMailboxAccess {
            mailbox_id,
            agent_id,
            granted: !current,
        })
    }

    pub(super) fn panel(&self, idle: bool) -> Option<View<Action>> {
        if !self.open {
            return None;
        }
        let mut body = vec![
            heading("inbox-address", self.mailbox.as_ref()?.address.clone()).height(32),
            row([
                heading("inbox-grants", GRANTS_LABEL),
                button(REFRESH, "Refresh", edit(Edit::Refresh))
                    .width(96)
                    .enabled(idle),
            ])
            .height(36),
        ];
        let error = self.grant_error.as_ref().or(self.read_error.as_ref());
        if let Some(err) = error {
            body.push(message("inbox-access-error", err.clone()).height(60));
        }
        if !idle {
            body.push(
                label(
                    "inbox-access-busy",
                    if self.pending.is_some() {
                        "Updating access…"
                    } else {
                        "Refreshing access…"
                    },
                )
                .height(32),
            );
        }
        if let Some(reason) = self.blocked {
            if error.is_none() {
                body.push(message("inbox-access-reason", reason).height(60));
            }
        } else {
            let list = list_box(LIST, GRANTS_LABEL, self.rows.clone(), |id| {
                edit(Edit::Grant(id, None))
            });
            body.push(if idle {
                list.on_check(|id, on| edit(Edit::Grant(id, Some(on))))
            } else {
                list
            });
        }
        Some(column(body).gap(8))
    }
}
