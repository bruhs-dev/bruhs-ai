//! Decide which quota readings describe the same subscription.
//!
//! A reading comes from this computer, a hub or another environment. Two readings are one
//! account only when they name the same provider, the same account and the same workspace.
//! The account is the vendor's own account id when a reader has one (it survives an email
//! change), otherwise the sign-in email. Nothing is inferred: a reading that has no
//! workspace stays apart from one that has, because an email can belong to several
//! workspaces with separate limits.
use super::{AccountUsage, Hub};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct Identity {
    pub email: Option<String>,
    /// The vendor's account id, or a digest of it from [`account_digest`].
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

/// Key for account digests. Changing it splits every stored account from new readings, so it
/// carries a version.
const DIGEST_KEY: &[u8] = b"bruhs usage account identity v2";

/// A stable, non-reversible account id: HMAC-SHA256 over `kind`, a zero byte and `value`.
/// `kind` keeps ids from different namespaces (a Google account, an API key) apart.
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
/// Which reading's windows to show: any windows beat an empty answer, which beats an
/// error; then the newest.
fn rank(a: &AccountUsage) -> (u8, i64) {
    let quality = match &a.windows {
        Ok(w) if !w.is_empty() => 2,
        Ok(_) => 1,
        Err(_) => 0,
    };
    (quality, a.checked_at)
}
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
    // Name the workspace only when one account shows up with more than one workspace
    // state (counting "none"), so the rows can be told apart.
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
        // Earlier readings win ties, so the order sources were read in decides.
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
mod tests {
    use super::*;
    use crate::usage_hubs::ResetCredits;
    use bruhs_models::agent_extensions::QuotaWindow;

    fn reading(provider: &'static str, at: i64) -> AccountUsage {
        AccountUsage {
            zero_spend_cap: false,
            external: None,
            plan: None,
            id: "pool-7.json".into(),
            label: "Pool seven".into(),
            provider,
            checked_at: at,
            identity: Identity::default(),
            windows: Ok(vec![QuotaWindow {
                window_id: Some("w-7".into()),
                provider: provider.into(),
                account: "pool".into(),
                name: "Weekly limit".into(),
                duration_minutes: Some(10080),
                used_percent: 40.,
                observed_at: at,
                resets_at: None,
            }]),
            credits: None,
        }
    }
    fn with(
        mut a: AccountUsage,
        email: Option<&str>,
        workspace: Option<&str>,
        fingerprint: Option<&str>,
    ) -> AccountUsage {
        a.identity = Identity {
            email: email.map(str::to_owned),
            workspace: workspace.map(str::to_owned),
            fingerprint: fingerprint.map(str::to_owned),
        };
        a
    }
    fn device<'a>(accounts: &[&'a AccountUsage]) -> Vec<Reading<'a>> {
        accounts
            .iter()
            .map(|&account| Reading {
                origin: Origin::Device,
                account,
            })
            .collect()
    }

    #[test]
    fn a_vendor_account_id_outranks_the_email_it_carries() {
        let renamed = with(
            reading("Antigravity", 1),
            Some("old@example.test"),
            None,
            Some("g-55"),
        );
        let current = with(
            reading("Antigravity", 2),
            Some("new@example.test"),
            None,
            Some("g-55"),
        );
        let email_only = with(
            reading("Antigravity", 3),
            Some("new@example.test"),
            None,
            None,
        );
        let groups = group_accounts(device(&[&renamed, &current, &email_only]));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].readings.len(), 2);
        assert!(std::ptr::eq(groups[0].quota.account, &current));
    }

    #[test]
    fn a_reading_without_a_workspace_never_joins_one_that_has_it() {
        let hub = with(
            reading("Codex", 5),
            Some("Dev@Example.test"),
            Some("acct-31"),
            None,
        );
        let local = with(reading("Codex", 9), Some(" dev@example.test "), None, None);
        let same = with(
            reading("Codex", 4),
            Some("dev@example.test"),
            Some("acct-31"),
            None,
        );
        let groups = group_accounts(device(&[&hub, &local, &same]));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].readings.len(), 2);
        assert_eq!(groups[0].workspace, Some("acct-31"));
        assert_eq!(groups[1].workspace, None);
        assert!(groups.iter().all(|g| g.show_workspace));
        // One workspace state needs no hint.
        let groups = group_accounts(device(&[&hub, &same]));
        assert_eq!(groups.len(), 1);
        assert!(!groups[0].show_workspace);
    }

    #[test]
    fn providers_and_unidentified_readings_stay_apart() {
        let codex = with(reading("Codex", 1), Some("dev@example.test"), None, None);
        let claude = with(reading("Claude", 1), Some("dev@example.test"), None, None);
        let blank = with(reading("Codex", 1), Some("  "), None, Some(""));
        let nameless = reading("Codex", 1);
        let groups = group_accounts(device(&[&codex, &claude, &blank, &nameless, &nameless]));
        assert_eq!(groups.len(), 5);
    }

    #[test]
    fn quota_credits_and_plan_each_come_from_the_newest_reading_that_has_them() {
        let mut failed = with(
            reading("Codex", 50),
            Some("dev@example.test"),
            Some("acct-31"),
            None,
        );
        failed.windows = Err(std::io::Error::other("offline"));
        let mut old_plan = with(
            reading("Codex", 10),
            Some("dev@example.test"),
            Some("acct-31"),
            None,
        );
        old_plan.plan = Some("plus".into());
        old_plan.credits = Some(ResetCredits {
            count: 1,
            next: None,
        });
        let mut new_plan = with(
            reading("Codex", 30),
            Some("dev@example.test"),
            Some("acct-31"),
            None,
        );
        new_plan.plan = Some("pro".into());
        new_plan.credits = Some(ResetCredits {
            count: 2,
            next: None,
        });
        let fresh = with(
            reading("Codex", 40),
            Some("dev@example.test"),
            Some("acct-31"),
            None,
        );
        let groups = group_accounts(device(&[&old_plan, &failed, &new_plan, &fresh]));
        assert_eq!(groups.len(), 1);
        assert!(std::ptr::eq(groups[0].quota.account, &fresh));
        assert!(std::ptr::eq(groups[0].credits.unwrap().account, &new_plan));
        assert_eq!(groups[0].latest_plan(), Some("pro"));
        assert_eq!(groups[0].email(), Some("dev@example.test"));
    }

    #[test]
    fn an_older_environment_report_still_loads_and_stands_alone() {
        // Shape a Bruhs release before this change sent: an unkeyed SHA-256 fingerprint.
        let shared: crate::usage_hubs::linked::SharedAccount = serde_json::from_value(serde_json::json!({
            "provider":"antigravity","label":"Antigravity","email":null,"workspace":null,
            "fingerprint":"0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0",
            "plan":null,"checked_at":3,"zero_spend_cap":false,
            "windows":[{"window_id":"gemini-argon-legacy","name":"Old label","provider":"Antigravity",
                "account":"Antigravity","used_percent":10.0,"duration_minutes":300,"resets_at":null,"observed_at":3}]
        }))
        .unwrap();
        let remote = shared.into_account();
        let local = with(reading("Antigravity", 4), None, None, Some("g-55"));
        let groups = group_accounts(vec![
            Reading {
                origin: Origin::Device,
                account: &local,
            },
            Reading {
                origin: Origin::Environment("Studio"),
                account: &remote,
            },
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1].quota.origin.label(), "Studio");
    }
}
