use super::*;
use bruhs_models::{agent::AgentProvider, vault::VaultListing};
use std::collections::HashSet;

pub(in crate::dock::crew) const READ_VAULT: Key = "crew-vault-load";
const CHANGED: &str = "Vault access changed. Refresh and review the entries before trying again.";

#[derive(Default)]
pub(in crate::dock::crew) struct Grants {
    listing: Option<Result<Arc<VaultListing>, ()>>,
    rows: Vec<VaultGrantRow>,
    saved: Vec<String>,
    edited: Vec<String>,
}

pub(in crate::dock::crew) fn request(
    host: Arc<dyn AutomationHost>,
    rev: u64,
    cx: &mut Context<Action>,
) {
    cx.latest(READ_VAULT, move || {
        let answer = listing(host.as_ref()).map(Arc::new);
        edit(Edit::VaultReady(rev, answer))
    });
}

fn listing(host: &dyn AutomationHost) -> Result<VaultListing, ()> {
    let listing = host.crew_vault().map_err(|_| ())?;
    let mut seen = HashSet::new();
    for entry in &listing.entries {
        if entry.id.is_empty() || !seen.insert(&entry.id) {
            return Err(());
        }
    }
    Ok(listing)
}

impl Grants {
    pub(super) fn existing(saved: &[String]) -> Self {
        Self {
            saved: saved.to_owned(),
            edited: saved.to_owned(),
            ..Default::default()
        }
    }
    fn refresh(&mut self, id: &str) {
        if let Some(Ok(ref listing)) = self.listing {
            self.rows = vault_grant_rows(listing, id, &self.edited);
        }
    }
    pub(in crate::dock::crew) fn receive(
        &mut self,
        id: &str,
        answer: Result<Arc<VaultListing>, ()>,
    ) {
        self.listing = Some(answer);
        self.refresh(id);
    }
    pub(in crate::dock::crew) fn retry(&mut self) -> bool {
        if matches!(self.listing, Some(Err(()))) {
            self.listing = None;
            return true;
        }
        false
    }
}

impl Profile {
    fn vault_block(&self, model: &str) -> Option<&'static str> {
        vault_unavailable(self.access.level, AgentProvider::for_model(model))
            .or_else(|| vault_reason(Some(self.protocol)))
    }

    pub(super) fn reset_disabled_grants(&mut self, model: &str, id: &str) {
        if self.vault_block(model).is_some() && self.grants.edited != self.grants.saved {
            self.grants.edited.clone_from(&self.grants.saved);
            self.grants.refresh(id);
        }
    }

    pub(super) fn grant(
        &mut self,
        agent: &str,
        model: &str,
        index: u64,
        checked: Option<bool>,
    ) -> bool {
        if self.vault_block(model).is_some() {
            return false;
        }
        let Some(VaultGrantRow::Shared { id, on, .. }) = usize::try_from(index)
            .ok()
            .and_then(|i| self.grants.rows.get(i))
        else {
            return false;
        };
        if checked == Some(*on) {
            return false;
        }
        toggle_vault_grant(&mut self.grants.edited, id, !*on);
        self.grants.refresh(agent);
        true
    }

    pub(super) fn vault_section(&self, model: &str, narrow: bool) -> View<Action> {
        use super::panel::{section, title, wrapped};
        let block = self.vault_block(model);
        let mut parts = vec![
            title("crew-vault-title", VAULT_GRANTS_LABEL),
            wrapped(
                "crew-vault-hint",
                VAULT_GRANTS_HINT,
                if narrow { 60 } else { 38 },
            ),
        ];
        if let Some(reason) = block {
            parts.push(wrapped(
                "crew-vault-reason",
                reason,
                if narrow { 50 } else { 32 },
            ));
        }
        if vault_ready(self.protocol) {
            match &self.grants.listing {
                None => parts.push(caption("crew-vault-loading", bruhs_models::vault::LOADING)),
                Some(Err(())) => parts.push(
                    row([
                        wrapped(
                            "crew-vault-error",
                            "Couldn’t load Vault entries from the local owner service.",
                            50,
                        ),
                        button("crew-vault-retry", "Refresh", edit(Edit::RetryVault))
                            .width(86)
                            .height(32),
                    ])
                    .center_items()
                    .height(50),
                ),
                Some(Ok(_)) => {
                    let mut shared = false;
                    let items = (0..).zip(&self.grants.rows).map(|(index, row)| match row {
                        VaultGrantRow::Own { line, .. } => Item::new(index, line.as_str()),
                        VaultGrantRow::Shared { label, on, .. } => {
                            shared = true;
                            if block.is_some() {
                                let status = if *on { "On" } else { "Off" };
                                Item::new(index, format!("{label} · {status}"))
                            } else {
                                Item::new(index, label.as_str())
                                    .switch(*on)
                                    .check_label(label.as_str())
                            }
                        }
                    });
                    let rows = Rows::new(items).expect("sequential Vault rows");
                    let count = rows.items().len().min(8);
                    if count > 0 {
                        parts.push(
                            list_box("crew-vault", VAULT_GRANTS_LABEL, rows, |i| {
                                change(Change::Vault(i, None))
                            })
                            .on_check(|i, on| change(Change::Vault(i, Some(on))))
                            .without_default_selection()
                            .height(u16::try_from(count).unwrap_or(8) * 36 + 4),
                        );
                    }
                    if !shared {
                        parts.push(wrapped(
                            "crew-vault-none",
                            VAULT_GRANTS_NONE,
                            if narrow { 48 } else { 32 },
                        ));
                    }
                }
            }
        }
        section(parts)
    }

    pub(super) fn review_grants(
        &self,
        settings: &mut BruhSettings,
    ) -> Result<String, &'static str> {
        let grants = &self.grants;
        if grants.edited == grants.saved {
            return Ok(String::new());
        }
        if let Some(reason) = self.vault_block(&settings.model) {
            return Err(reason);
        }
        if grants.saved != settings.vault {
            return Err(CHANGED);
        }
        settings.vault = normalize_grants(grants.edited.clone())?;
        let mut lines = vec![];
        for row in &grants.rows {
            if let VaultGrantRow::Shared { id, label, on } = row {
                if grants.saved.contains(id) != *on {
                    lines.push(format!(
                        "{} · {label}",
                        if *on { "Grant" } else { "Revoke" }
                    ));
                }
            }
        }
        Ok(format!("\n\nVault\n{}", lines.join("\n")))
    }

    pub(in crate::dock::crew) fn reviewed_entries(&self) -> Option<Arc<VaultListing>> {
        self.grants.listing.as_ref()?.as_ref().ok().cloned()
    }
}

pub(in crate::dock::crew) fn save(
    host: &dyn AutomationHost,
    before: &ReactiveSnapshot,
    expected: &BruhSettings,
    id: &str,
    entries: Vec<String>,
    reviewed: Option<&VaultListing>,
) -> Result<Arc<ReactiveSnapshot>, String> {
    let reviewed = reviewed.ok_or(CHANGED)?;
    let latest = listing(host).map_err(|_| CHANGED)?;
    let now = service::load(host)?;
    let agent = now.agents.iter().find(|a| a.id == id).ok_or(CHANGED)?;
    let original = before.agents.iter().find(|a| a.id == id).ok_or(CHANGED)?;
    if now.protocol != before.protocol
        || !vault_ready(now.protocol)
        || agent.project_path != original.project_path
        || !service::same_plugins(before, &now, id)
        || current_settings(&now, id).as_ref() != Some(expected)
        || vault_unavailable(
            expected.access.level,
            AgentProvider::for_model(&expected.model),
        )
        .is_some()
        || normalize_grants(entries.clone())? != entries
        || entries == expected.vault
    {
        return Err(CHANGED.into());
    }
    let available = vault_choices(&reviewed.entries, id);
    for key in entries.iter().chain(&expected.vault) {
        if entries.contains(key) == expected.vault.contains(key) {
            continue;
        }
        let approved = available
            .shared
            .iter()
            .find(|e| &e.id == key)
            .ok_or(CHANGED)?;
        if !latest.entries.contains(approved) {
            return Err(CHANGED.into());
        }
    }
    if entries.iter().any(|key| !expected.vault.contains(key)) {
        service::trusted(host, id, &agent.project_path)?;
    }
    let result = service::checked(
        host.set_crew_vault(id, entries.clone())
            .map_err(|_| CHANGED)?,
    )?;
    if !result
        .bruhs
        .iter()
        .any(|b| b.agent_id == id && b.vault == entries)
    {
        return Err(CHANGED.into());
    }
    Ok(result)
}
