use super::{AccountUsage, Hub};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct Identity {
    pub email: Option<String>,
    pub fingerprint: Option<String>,
    pub workspace: Option<String>,
}
impl Identity {
    fn account(&self) -> Option<Account> {
        let clean = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        clean(&self.fingerprint)
            .map(Account::Id)
            .or_else(|| clean(&self.email).map(|e| Account::Email(e.to_lowercase())))
    }
    fn workspace(&self) -> Option<&str> {
        self.workspace
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}
#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
enum Account {
    Id(String),
    Email(String),
}

const DIGEST_KEY: &[u8] = b"bruhs usage account identity v2";

pub(super) fn account_digest(kind: &str, value: &str) -> String {
    use hmac::{Hmac, Mac};
    let mut mac = <Hmac<sha2::Sha256> as hmac::digest::KeyInit>::new_from_slice(DIGEST_KEY)
        .expect("HMAC takes a key of any length");
    mac.update(kind.as_bytes());
    mac.update(&[0]);
    mac.update(value.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Copy)]
pub enum Origin<'a> {
    Device,
    Hub(&'a Hub),
    Environment(&'a str),
}
impl Origin<'_> {
    pub fn label(&self) -> &str {
        match self {
            Self::Device => "This computer",
            Self::Hub(h) => &h.label,
            Self::Environment(name) => name,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    pub origin: Origin<'a>,
    pub account: &'a AccountUsage,
}
pub struct AccountGroup<'a> {
    pub readings: Vec<Reading<'a>>,
    pub quota: Reading<'a>,
    pub credits: Option<Reading<'a>>,
    pub workspace: Option<&'a str>,
    pub show_workspace: bool,
}
impl AccountGroup<'_> {
    pub fn email(&self) -> Option<&str> {
        self.readings
            .iter()
            .find_map(|r| r.account.identity.email.as_deref())
    }

    pub fn latest_plan(&self) -> Option<&str> {
        self.readings
            .iter()
            .filter_map(|r| Some((r.account.checked_at, r.account.plan.as_deref()?)))
            .max_by_key(|(at, _)| *at)
            .map(|(_, plan)| plan)
    }
}
fn rank(a: &AccountUsage) -> (u8, i64) {
    let quality = match &a.windows {
        Ok(w) if !w.is_empty() => 2,
        Ok(_) => 1,
        Err(_) => 0,
    };
    (quality, a.checked_at)
}
/// Decide which quota readings describe the same subscription.
///
/// A reading comes from this computer, a hub or another environment. Two readings are one
/// account only when they name the same provider, the same account and the same workspace.
/// The account is the vendor's own account id when a reader has one (it survives an email
/// change), otherwise the sign-in email. Nothing is inferred: a reading that has no
/// workspace stays apart from one that has, because an email can belong to several
/// workspaces with separate limits.
///
/// A reader may digest the vendor's id into a stable, non-reversible account id:
/// HMAC-SHA256 over a kind, a zero byte and the value, where the kind keeps ids from
/// different namespaces (a Google account, an API key) apart. The key carries a version,
/// because changing it splits every stored account from new readings.
///
/// A group shows the windows of its best reading: any windows beat an empty answer, which
/// beats an error; then the newest wins. Earlier readings win ties, so the order sources
/// were read in decides. A group names its workspace only when one account shows up with
/// more than one workspace state (counting none), so the rows can be told apart.
pub fn group_accounts(readings: Vec<Reading<'_>>) -> Vec<AccountGroup<'_>> {
    let key = |a: &AccountUsage| {
        a.identity.account().map(|account| {
            (
                a.provider,
                account,
                a.identity.workspace().map(str::to_owned),
            )
        })
    };
    let mut states: BTreeMap<(&str, Account), BTreeSet<Option<String>>> = BTreeMap::new();
    for reading in &readings {
        if let Some((provider, account, workspace)) = key(reading.account) {
            states
                .entry((provider, account))
                .or_default()
                .insert(workspace);
        }
    }
    let mut indices = HashMap::new();
    let mut groups: Vec<AccountGroup<'_>> = vec![];
    for reading in readings {
        let a = reading.account;
        let key = key(a);
        let show_workspace = key.as_ref().is_some_and(|(provider, account, _)| {
            states
                .get(&(*provider, account.clone()))
                .is_some_and(|s| s.len() > 1)
        });
        let index = match key {
            Some(key) => *indices.entry(key).or_insert(groups.len()),
            None => groups.len(),
        };
        if index == groups.len() {
            groups.push(AccountGroup {
                readings: vec![],
                quota: reading,
                credits: None,
                workspace: a.identity.workspace(),
                show_workspace,
            });
        }
        let group = &mut groups[index];
        if rank(a) > rank(group.quota.account) {
            group.quota = reading;
        }
        if a.credits.is_some()
            && group
                .credits
                .is_none_or(|old| a.checked_at > old.account.checked_at)
        {
            group.credits = Some(reading);
        }
        group.readings.push(reading);
    }
    groups
}

#[cfg(test)]
mod tests;
