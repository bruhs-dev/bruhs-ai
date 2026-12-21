use super::*;
use bruhs_models::{agent::AgentProvider, apps::AppsListing};
use std::collections::HashSet;

pub(in crate::dock::crew) const READ_APPS: Key = "crew-plugins-load";
const SAVE_APP: Key = "crew-plugins-write";
const LIST: Key = "crew-plugins";
const RETRY: &str =
    "Couldn’t confirm plugin access. Refresh the accounts before changing a switch.";

#[derive(Default)]
pub(in crate::dock::crew) struct Plugins {
    loaded: Option<Result<Arc<AppsListing>, ()>>,
    rows: Vec<AppGrantRow>,
    pending: Option<(u64, bool)>,
}

#[derive(Clone)]
pub(crate) enum Event {
    Loaded(u64, Result<Arc<AppsListing>, ()>),
    Retry,
    Choose(u64, Option<bool>),
    Saved(u64, Result<Arc<AppsListing>, ()>),
}

fn action(event: Event) -> Action {
    edit(Edit::Plugins(event))
}

fn read(host: &dyn AutomationHost, id: &str) -> Result<Arc<AppsListing>, ()> {
    let listing = host.crew_plugins(None).map_err(|_| ())?;
    validate(listing, id)
}

fn validate(listing: AppsListing, id: &str) -> Result<Arc<AppsListing>, ()> {
    fn unique<'a>(mut values: impl Iterator<Item = &'a str>) -> bool {
        let mut seen = HashSet::new();
        values.all(|v| !v.is_empty() && seen.insert(v))
    }
    if !unique(listing.bruhs.iter().map(|b| b.agent_id.as_str()))
        || !unique(listing.accounts.iter().map(|a| a.id.as_str()))
        || !unique(listing.mailboxes.iter().map(|m| m.mailbox_id.as_str()))
        || apps_ready(listing.protocol) && !listing.bruhs.iter().any(|b| b.agent_id == id)
    {
        return Err(());
    }
    Ok(Arc::new(listing))
}

pub(in crate::dock::crew) fn request(
    host: Arc<dyn AutomationHost>,
    rev: u64,
    id: String,
    cx: &mut Context<Action>,
) {
    cx.latest(READ_APPS, move || {
        action(Event::Loaded(rev, read(host.as_ref(), &id)))
    });
}

fn apply_grant(
    host: &dyn AutomationHost,
    state: &ReactiveSnapshot,
    id: &str,
    shown: &AppsListing,
    grant: &AppGrant,
    on: bool,
) -> Result<Arc<AppsListing>, ()> {
    let listing = read(host, id)?;
    if !apps_ready(listing.protocol) || listing.protocol != shown.protocol {
        return Err(());
    }
    let Some(owner) = listing.bruhs.iter().find(|b| b.agent_id == id) else {
        return Err(());
    };
    if !shown.bruhs.contains(owner) || grant_switch_on(owner, grant) == on {
        return Err(());
    }
    let fresh = service::load(host).map_err(|_| ())?;
    let a = state.agents.iter().find(|a| a.id == id).ok_or(())?;
    let b = state.bruhs.iter().find(|b| b.agent_id == id).ok_or(())?;
    if !apps_ready(fresh.protocol)
        || fresh.protocol != state.protocol
        || !fresh.agents.contains(a)
        || !fresh.bruhs.contains(b)
        || b.apps != owner.apps
        || b.mail != owner.mail
        || b.name != owner.name
    {
        return Err(());
    }
    let same = match grant {
        AppGrant::Token { entry_id } => listing
            .accounts
            .iter()
            .any(|a| &a.id == entry_id && shown.accounts.contains(a)),
        AppGrant::Mailbox { mailbox_id } => listing
            .mailboxes
            .iter()
            .any(|m| &m.mailbox_id == mailbox_id && shown.mailboxes.contains(m)),
    };
    if !same
        || !app_grant_rows(&listing, id)
            .iter()
            .any(|row| row.grant().as_ref() == Some(grant))
    {
        return Err(());
    }
    if on {
        service::trusted(host, id, &a.project_path).map_err(|_| ())?;
    }
    let saved = match host.crew_plugins(Some((id, grant, on))) {
        Ok(listing) => validate(listing, id)?,
        Err(_) => read(host, id)?,
    };
    if !apps_ready(saved.protocol)
        || !saved
            .bruhs
            .iter()
            .any(|b| b.agent_id == id && grant_switch_on(b, grant) == on)
    {
        return Err(());
    }
    Ok(saved)
}

impl Crew {
    pub(in crate::dock::crew) fn plugins_event(
        &mut self,
        event: Event,
        host: Arc<dyn AutomationHost>,
        cx: &mut Context<Action>,
    ) {
        let Some(f) = self.form.as_mut().filter(|f| !f.new) else {
            return;
        };
        let Some(profile) = f.profile.as_mut() else {
            return;
        };
        let data = &mut profile.plugins;
        let rev = self.rev;
        match event {
            Event::Loaded(version, result) | Event::Saved(version, result) if version == rev => {
                let saving = data.pending.take().is_some();
                if let Ok(listing) = &result {
                    data.rows = app_grant_rows(listing, &f.id);
                    if let Some(confirmed) = listing
                        .bruhs
                        .iter()
                        .find(|b| b.agent_id == f.id)
                        .filter(|_| self.review.is_none() && !self.saving)
                    {
                        if let Some(stored) = Arc::make_mut(&mut self.snapshot)
                            .bruhs
                            .iter_mut()
                            .find(|b| b.agent_id == f.id && b.name == confirmed.name)
                        {
                            stored.apps.clone_from(&confirmed.apps);
                            stored.mail.clone_from(&confirmed.mail);
                        }
                    }
                    if saving {
                        cx.announce("Plugin access saved.");
                    }
                } else {
                    data.rows.clear();
                    cx.announce(RETRY);
                }
                data.loaded = Some(result);
            }
            _ if self.saving || f.discarding || self.review.is_some() || data.pending.is_some() => {
            }
            Event::Retry if matches!(data.loaded, Some(Err(()))) => {
                data.loaded = None;
                request(host, rev, f.id.clone(), cx);
            }
            Event::Choose(index, checked) => {
                let Some(Ok(listing)) = &data.loaded else {
                    return;
                };
                if !apps_ready(listing.protocol) || !apps_ready(profile.protocol) {
                    return;
                }
                let Some(row) = usize::try_from(index).ok().and_then(|i| data.rows.get(i)) else {
                    return;
                };
                let Some(grant) = row.grant() else { return };
                let Some(owner) = listing.bruhs.iter().find(|b| b.agent_id == f.id) else {
                    return;
                };
                let on = !grant_switch_on(owner, &grant);
                if checked.is_some_and(|value| value != on) {
                    return;
                }
                let (listing, id, state) = (listing.clone(), f.id.clone(), self.snapshot.clone());
                if cx.submit(SAVE_APP, move || {
                    action(Event::Saved(
                        rev,
                        apply_grant(host.as_ref(), &state, &id, &listing, &grant, on),
                    ))
                }) {
                    data.pending = Some((index, on));
                    cx.announce("Saving plugin access.");
                }
            }
            _ => {}
        }
    }
}

impl Profile {
    pub(in crate::dock::crew) fn saving_plugin(&self) -> bool {
        self.plugins.pending.is_some()
    }
    pub(super) fn plugins_section(&self, model: &str, narrow: bool) -> View<Action> {
        use super::panel::{section, title, wrapped};
        let data = &self.plugins;
        let mut parts = vec![
            title("crew-plugins-title", BRUH_APPS_LABEL),
            wrapped(
                "crew-plugins-hint",
                BRUH_APPS_HINT,
                if narrow { 62 } else { 38 },
            ),
        ];
        if let Some(reason) = apps_unavailable(self.access.level, AgentProvider::for_model(model)) {
            parts.push(wrapped(
                "crew-plugins-reason",
                reason,
                if narrow { 46 } else { 26 },
            ));
        }
        let version = data
            .loaded
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(self.protocol, |l| l.protocol.min(self.protocol));
        if let Some(reason) = apps_reason(Some(version)) {
            parts.push(wrapped("crew-plugins-version", reason, 48));
            return section(parts);
        }
        match &data.loaded {
            None => parts.push(caption("crew-plugins-loading", "Loading accounts…")),
            Some(Err(())) => parts.push(
                row([
                    wrapped("crew-plugins-error", RETRY, 60),
                    button("crew-plugins-retry", "Refresh", action(Event::Retry))
                        .width(84)
                        .height(30),
                ])
                .center_items()
                .height(60),
            ),
            Some(Ok(_)) => {
                if data.pending.is_some() {
                    parts.push(caption("crew-plugins-pending", "Saving plugin access…"));
                }
                let items = (0..).zip(&data.rows).map(|(id, r)| match r {
                    AppGrantRow::Own(line) => Item::new(id, line.as_str()),
                    AppGrantRow::Mailbox { label, on, .. }
                    | AppGrantRow::Account { label, on, .. } => {
                        if let Some((index, requested)) = data.pending {
                            let enabled = if index == id { requested } else { *on };
                            let status = if enabled { "On" } else { "Off" };
                            Item::new(id, format!("{label} · {status}"))
                        } else {
                            Item::new(id, label.as_str())
                                .switch(*on)
                                .check_label(label.as_str())
                        }
                    }
                });
                let rows = Rows::new(items).expect("sequential plugin rows");
                let count = rows.items().len().min(8);
                if count > 0 {
                    parts.push(
                        list_box(LIST, BRUH_APPS_LABEL, rows, |id| {
                            action(Event::Choose(id, None))
                        })
                        .on_check(|id, on| action(Event::Choose(id, Some(on))))
                        .without_default_selection()
                        .height(u16::try_from(count).unwrap_or(8) * 36 + 4),
                    );
                }
                if !data.rows.iter().any(|row| row.grant().is_some()) {
                    parts.push(wrapped(
                        "crew-plugins-none",
                        BRUH_APPS_NONE,
                        if narrow { 76 } else { 44 },
                    ));
                }
            }
        }
        section(parts)
    }
}
