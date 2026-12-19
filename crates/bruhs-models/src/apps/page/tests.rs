use super::super::connector;
use super::*;
use serde_json::json;

fn named(app: &str, body: Value) -> Result<String, TestFailure> {
    test_account(connector(app).unwrap(), 200, &body)
}

#[test]
fn test_calls_name_the_account_or_say_why_not() {
    let github = connector("github").unwrap();
    assert_eq!(named("github", json!({"login": "octo"})), Ok("octo".into()));
    assert_eq!(
        test_account(github, 401, &json!({})),
        Err(TestFailure::Refused)
    );
    assert_eq!(
        test_account(github, 403, &json!({"login": "octo"})),
        Err(TestFailure::Refused)
    );
    assert_eq!(
        test_account(github, 500, &json!({"login": "octo"})),
        Err(TestFailure::Unexpected)
    );
    assert_eq!(
        named("github", json!({"login": ""})),
        Err(TestFailure::Unexpected)
    );
    assert_eq!(
        named("github", json!("not json")),
        Err(TestFailure::Unexpected)
    );
    // An app that echoes the token names a scrubbed account: unexpected.
    assert_eq!(
        named("github", json!({"login": "[redacted]"})),
        Err(TestFailure::Unexpected)
    );
    assert_eq!(
        named("github", json!({"login": "x [redacted] y"})),
        Err(TestFailure::Unexpected)
    );
    // Slack answers 200 with ok false on a bad token.
    assert_eq!(
        named("slack", json!({"ok": false, "user": "me"})),
        Err(TestFailure::Refused)
    );
    assert_eq!(
        named("slack", json!({"user": "me"})),
        Err(TestFailure::Unexpected)
    );
    assert_eq!(
        named("slack", json!({"ok": true, "user": "me"})),
        Ok("me".into())
    );
    // The first pointer that holds a value wins; a number counts.
    assert_eq!(
        named("stripe", json!({"email": " ", "id": "usr1"})),
        Ok("usr1".into())
    );
    assert_eq!(named("stripe", json!({"id": 42})), Ok("42".into()));
}

#[test]
fn labels_name_their_workspace() {
    // Workspaces, where the reply names one.
    assert_eq!(
        named("slack", json!({"ok": true, "user": "ann", "team": "Acme"})),
        Ok("ann in Acme".into())
    );
    assert_eq!(
        named(
            "linear",
            json!({"data": {"viewer": {"email": "a@x.test", "organization": {"urlKey": "acme"}}}})
        ),
        Ok("a@x.test in acme".into())
    );
    // A workspace is shown as stored, and a scrubbed one is refused.
    assert_eq!(
        named(
            "slack",
            json!({"ok": true, "user": "ann", "team": "A\u{202e}cme"})
        ),
        Ok("ann in A\\u{202e}cme".into())
    );
    assert_eq!(
        named(
            "slack",
            json!({"ok": true, "user": "ann", "team": "A\u{202e}"})
        ),
        Ok("ann in A\\u{202e}".into())
    );
    assert_eq!(
        named(
            "slack",
            json!({"ok": true, "user": "ann", "team": "[redacted]"})
        ),
        Err(TestFailure::Unexpected)
    );
}

#[test]
fn a_long_label_is_cut_and_its_tenant_kept() {
    let workspace = "s".repeat(40);
    let long = "e".repeat(100);
    let account = named("slack", json!({"ok":true,"user":long, "team": workspace})).unwrap();
    assert_eq!(account.chars().count(), MAX_APP_ACCOUNT_CHARS);
    assert!(account.ends_with(&format!(" in {workspace}")), "{account}");
    assert!(account.starts_with("eee"));
    // A tenant that leaves no room for any label stands alone.
    let team = "t".repeat(100);
    assert_eq!(
        named("slack", json!({"ok": true, "user": "ann", "team": team})),
        Ok("t".repeat(MAX_APP_ACCOUNT_CHARS))
    );
    // Every account fits the stored cap and shows as stored.
    for body in [
        json!({"login": "e".repeat(300)}),
        json!({"login": "a\u{7}\u{2028}b"}),
    ] {
        let account = named("github", body).unwrap();
        assert!(account.chars().count() <= MAX_APP_ACCOUNT_CHARS);
        assert_eq!(review_text(&account), account);
    }
}

#[test]
fn account_labels_show_as_stored_and_fit() {
    assert_eq!(account_label("  octo "), Some("octo".into()));
    assert_eq!(account_label("   "), None);
    assert_eq!(account_label("a\u{202e}b"), Some("a\\u{202e}b".into()));
    let long = "x".repeat(MAX_APP_ACCOUNT_CHARS + 10);
    assert_eq!(
        account_label(&long).map(|label| label.chars().count()),
        Some(MAX_APP_ACCOUNT_CHARS)
    );
    let name = default_account_name("GitHub", &"y".repeat(MAX_APP_ACCOUNT_CHARS));
    assert_eq!(name.chars().count(), 7 + MAX_APP_ACCOUNT_CHARS);
    assert!(name.chars().count() <= MAX_NAME_CHARS);
    assert_eq!(
        default_account_name(&"N".repeat(78), "ab cd")
            .chars()
            .count(),
        MAX_NAME_CHARS
    );
    // A cut that lands on a space leaves no trailing space.
    assert_eq!(default_account_name(&"N".repeat(78), " b"), "N".repeat(78));
    assert_eq!(default_account_name("GitHub", "octo"), "GitHub octo");
}

#[test]
fn the_page_copy_reads_as_written() {
    assert_eq!(
        test_failure_message("GitHub", TestFailure::Refused),
        "GitHub refused the token. Check it and what it may do."
    );
    assert_eq!(
        test_failure_message("Slack", TestFailure::Unreachable),
        "Bruhs couldn't reach Slack. Check your connection and try again."
    );
    assert_eq!(
        test_failure_message("GitHub", TestFailure::Unexpected),
        "GitHub answered in a way Bruhs didn't expect. Check the token's account and try again."
    );
    assert_eq!(connected_as("octo"), "Connected as octo.");
    assert_eq!(
        disconnect_confirm("GitHub octo"),
        "Disconnect GitHub octo? Bruhs lose it, and routines that watch it stop."
    );
    assert_eq!(own_app_line("GitHub octo"), "GitHub octo: its own");
    assert_eq!(mailbox_account(ServiceProvider::Gmail, ""), "Gmail account");
    assert_eq!(
        mailbox_account(ServiceProvider::Outlook, " me@x.test "),
        "me@x.test"
    );
    for copy in [
        APPS_DESCRIPTION,
        APP_NAME_HINT,
        OPEN_APPS_FROM_OWN_ADDRESS,
        ANOTHER_ACCOUNT,
        ACCOUNT_CONNECTED,
        MAILBOXES_UNAVAILABLE,
    ] {
        assert!(
            !copy.contains(" - ") && !copy.contains('\u{2014}') && !copy.contains('\u{b7}'),
            "{copy}"
        );
    }
}

#[test]
fn the_wire_reads_old_and_new_and_refuses_strays() {
    let listing: AppsListing = serde_json::from_value(json!({"newer": 1})).unwrap();
    assert_eq!(listing, AppsListing::default());
    let account: AppAccount = serde_json::from_value(json!({
        "id": "v1-a",
        "app": "github",
        "name": "GitHub octo",
        "account": "octo",
        "scope": {"type": "global"},
        "state": "saved",
    }))
    .unwrap();
    assert_eq!(account.attention, None);
    let bruh: AppsBruh = serde_json::from_value(json!({"agent_id": "a", "name": "Ann"})).unwrap();
    assert!(bruh.apps.is_empty() && bruh.mail.is_empty() && bruh.unavailable.is_none());
    let connect: AppConnect = serde_json::from_value(json!({
        "app": "github",
        "scope": {"type": "global"},
        "token": "tok12345678",
    }))
    .unwrap();
    assert_eq!((connect.name, connect.key), (None, None));
    assert!(serde_json::from_value::<AppConnect>(json!({
        "app": "github",
        "scope": {"type": "global"},
        "token": "tok12345678",
        "host": "evil.test",
    }))
    .is_err());
    assert!(serde_json::from_value::<AppReplace>(json!({
        "token": "tok12345678",
        "account": "other",
    }))
    .is_err());
    let result = AppTestResult {
        ok: false,
        account: None,
        message: "m".into(),
    };
    assert_eq!(
        json!(result),
        json!({"ok": false, "account": null, "message": "m"})
    );
}

#[test]
fn the_page_says_who_uses_an_account_and_why_it_waits() {
    use crate::vault::{VaultBusy, WAIT_FOR_CHANGE, WAIT_FOR_CHECK};
    let bruhs = [AppsBruh {
        agent_id: "a".into(),
        name: "A\u{202e}da".into(),
        apps: Vec::new(),
        mail: Vec::new(),
        unavailable: None,
        look: BruhLook::default(),
    }];
    assert_eq!(
        app_scope_line(&CredentialScope::Global, &bruhs),
        SCOPE_SHARED
    );
    assert_eq!(
        app_scope_line(
            &CredentialScope::Bruh {
                agent_id: "a".into()
            },
            &bruhs
        ),
        "A\\u{202e}da's own"
    );
    assert_eq!(
        app_scope_line(
            &CredentialScope::Bruh {
                agent_id: "gone".into()
            },
            &bruhs
        ),
        "gone's own"
    );
    assert_eq!(apps_wait_reason(VaultBusy::Idle, true), None);
    assert_eq!(
        apps_wait_reason(VaultBusy::Changing, true),
        Some(APPS_LOADING)
    );
    assert_eq!(
        apps_wait_reason(VaultBusy::Changing, false),
        Some(WAIT_FOR_CHANGE)
    );
    assert_eq!(
        apps_wait_reason(VaultBusy::Checking, false),
        Some(WAIT_FOR_CHECK)
    );
    // Owner-only pages name the exact address (rereview I1 of p4).
    assert_eq!(
        open_apps_from_own_address("http://127.0.0.1:3001"),
        "Open Bruhs at http://127.0.0.1:3001 to see and change plugins."
    );
    assert_eq!(
        open_apps_from_own_address("https://bruhs.localhost"),
        OPEN_APPS_FROM_OWN_ADDRESS
    );
}

#[test]
fn a_bruh_access_line_names_up_to_three() {
    let names = |count: usize| -> Vec<String> {
        ["Ash", "Cody", "Dee", "Eli", "Fox"][..count]
            .iter()
            .map(|name| (*name).to_owned())
            .collect()
    };
    assert_eq!(bruh_access_names(&names(0)), NO_BRUH_ACCESS);
    assert_eq!(bruh_access_names(&names(3)), "Ash, Cody, Dee");
    assert_eq!(bruh_access_names(&names(5)), "Ash, Cody, Dee and 2 more");
}

#[test]
fn a_failing_account_names_its_fix() {
    let mut account = AppAccount {
        id: "v1".into(),
        app: "github".into(),
        name: "GitHub".into(),
        account: "octo".into(),
        scope: CredentialScope::Global,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    assert_eq!(account_trouble(&account, None), None);
    assert_eq!(
        account_trouble(&account, Some(false)),
        Some((TEST_FAILED, AccountFix::Reconnect))
    );
    account.attention = Some(VaultAttention::KeychainNeedsYou);
    assert_eq!(
        account_trouble(&account, None),
        Some((TOKEN_LOCKED, AccountFix::CheckAgain))
    );
    assert_eq!(account_trouble(&account, Some(true)), None);
    account.state = SavedCredentialState::NeedsAttention;
    assert_eq!(
        account_trouble(&account, Some(true)),
        Some((CHANGE_UNFINISHED, AccountFix::Reconnect))
    );
    let github = crate::apps::connector("github").unwrap();
    assert_eq!(app_account_line(github, &account, &[]), "octo");
    account.name = default_account_name("GitHub", "octo");
    assert_eq!(app_account_line(github, &account, &[]), "octo");
    account.name = "Work".into();
    assert_eq!(app_account_line(github, &account, &[]), "Work, octo");
}

#[test]
fn plugin_rows_group_by_state_then_name() {
    let account = |id: &str, app: &str| AppAccount {
        id: id.into(),
        app: app.into(),
        name: app.into(),
        account: "sample".into(),
        scope: CredentialScope::Global,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let mut listing = AppsListing {
        accounts: vec![account("v1", "slack"), account("v2", "github")],
        ..AppsListing::default()
    };
    let [attention, active, inactive] = plugin_groups(&listing, "", |id| Some(id != "v1"));
    assert_eq!(
        attention,
        [PluginRow::Account {
            app: "slack",
            id: "v1".into()
        }]
    );
    assert_eq!(
        active,
        [PluginRow::Account {
            app: "github",
            id: "v2".into()
        }]
    );
    assert_eq!(inactive.len(), CONNECTORS.len() - 2);
    assert_eq!(inactive.first(), Some(&PluginRow::App("cloudflare")));

    // Mailboxes and calendars live in Settings, Inbox: a mailbox adds
    // no row, and a search for them finds no plugin.
    listing.mailboxes.push(AppMailbox {
        mailbox_id: "m1".into(),
        provider: ServiceProvider::Gmail,
        account: "sample@example.com".into(),
    });
    let [attention, active, inactive] = plugin_groups(&listing, " mail ", |_| None);
    assert!(attention.is_empty() && active.is_empty() && inactive.is_empty());
    let [_, active, _] = plugin_groups(&listing, "", |_| None);
    assert_eq!(active.len(), 2);
    assert!(plugin_groups(&listing, "calendar", |_| None)
        .iter()
        .all(Vec::is_empty));
}
