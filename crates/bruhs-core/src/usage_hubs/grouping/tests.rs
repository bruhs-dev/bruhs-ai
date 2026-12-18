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
    let one_workspace_state = group_accounts(device(&[&hub, &same]));
    assert_eq!(one_workspace_state.len(), 1);
    assert!(!one_workspace_state[0].show_workspace);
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
    let shared_with_unkeyed_sha256_fingerprint: crate::usage_hubs::linked::SharedAccount = serde_json::from_value(serde_json::json!({
            "provider":"antigravity","label":"Antigravity","email":null,"workspace":null,
            "fingerprint":"db4fd4424aaace8068f61bf6e1e46b9cb13b8937f016a881a058ea7260ab10ac",
            "plan":null,"checked_at":3,"zero_spend_cap":false,
            "windows":[{"window_id":"gemini-argon-legacy","name":"Old label","provider":"Antigravity",
                "account":"Antigravity","used_percent":10.0,"duration_minutes":300,"resets_at":null,"observed_at":3}]
        }))
        .unwrap();
    let remote = shared_with_unkeyed_sha256_fingerprint.into_account();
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
