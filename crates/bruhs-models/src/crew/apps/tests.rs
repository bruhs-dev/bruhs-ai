use super::*;
use crate::apps::{AppAccount, AppMailbox, AppsBruh};
use crate::apps::{APP_GRAPHQL_SHAPE, APP_PATH};
use crate::connections::ServiceProvider;
use crate::crew::{
    approval_detail, approval_fingerprint, approval_summary, BRUH_BROWSER_TOOL, DELIVERY_DENIAL,
};
use crate::secrets::SavedCredentialState;
use crate::vault::{AppTokenMeta, VaultKind};
use serde_json::json;
use std::collections::BTreeMap;

fn account(id: &str, app: &str, name: &str, scope: CredentialScope) -> AppAccount {
    AppAccount {
        id: id.into(),
        app: app.into(),
        name: name.into(),
        account: "acct".into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}

fn own(agent_id: &str) -> CredentialScope {
    CredentialScope::Bruh {
        agent_id: agent_id.into(),
    }
}

/// A grant the service took while its listing can't be read shows as
/// the service keeps it: sorted, deduped, and only for a known bruh.
#[test]
fn a_listing_grant_is_set_as_the_service_keeps_it() {
    let mut listing = AppsListing {
        bruhs: vec![AppsBruh {
            agent_id: "a".into(),
            name: "Ada".into(),
            apps: vec!["v1-c".into()],
            mail: Vec::new(),
            unavailable: None,
            look: Default::default(),
        }],
        ..AppsListing::default()
    };
    let token = |id: &str| AppGrant::Token {
        entry_id: id.into(),
    };
    set_listing_grant(&mut listing, "a", &token("v1-a"), true);
    set_listing_grant(&mut listing, "a", &token("v1-a"), true);
    assert_eq!(listing.bruhs[0].apps, ["v1-a", "v1-c"]);
    set_listing_grant(&mut listing, "a", &token("v1-c"), false);
    assert_eq!(listing.bruhs[0].apps, ["v1-a"]);
    let mailbox = AppGrant::Mailbox {
        mailbox_id: "m1".into(),
    };
    set_listing_grant(&mut listing, "a", &mailbox, true);
    assert_eq!(listing.bruhs[0].mail, ["m1"]);
    set_listing_grant(&mut listing, "gone", &mailbox, false);
    assert_eq!(listing.bruhs[0].mail, ["m1"]);
}

/// D22: its own accounts as lines, then the shared ones, then the
/// mailboxes, each switch on as the listing's grants say. Other bruhs'
/// and Project accounts never show; names show escaped.
#[test]
fn app_grant_rows_read_the_listing_for_one_bruh() {
    let listing = AppsListing {
        accounts: vec![
            account("v1-z", "stripe", "zed", CredentialScope::Global),
            account("v1-o", "github", "GitHub octo", own("a")),
            account("v1-b", "github", "Theirs", own("b")),
            account(
                "v1-p",
                "github",
                "Proj",
                CredentialScope::Project { path: "/p".into() },
            ),
            AppAccount {
                state: SavedCredentialState::NeedsAttention,
                ..account("v1-n", "linear", "Ops\u{202e}", CredentialScope::Global)
            },
            account("v1-u", "gone", "Unsupported", CredentialScope::Global),
        ],
        mailboxes: vec![AppMailbox {
            mailbox_id: "m1".into(),
            provider: ServiceProvider::Outlook,
            account: String::new(),
        }],
        bruhs: vec![AppsBruh {
            agent_id: "a".into(),
            name: "Ada".into(),
            apps: vec!["v1-z".into()],
            mail: vec!["m1".into()],
            unavailable: None,
            look: Default::default(),
        }],
        protocol: APPS_PROTOCOL,
    };
    assert_eq!(
        app_grant_rows(&listing, "a"),
        vec![
            AppGrantRow::Own("GitHub octo: its own".into()),
            AppGrantRow::Account {
                id: "v1-n".into(),
                label: "Ops\\u{202e}, Linear (needs attention)".into(),
                on: false,
            },
            AppGrantRow::Account {
                id: "v1-z".into(),
                label: "zed, Stripe".into(),
                on: true,
            },
            AppGrantRow::Mailbox {
                id: "m1".into(),
                label: "Outlook Mail account".into(),
                on: true,
            },
        ]
    );
    // A bruh the listing doesn't name holds nothing.
    assert!(app_grant_rows(&listing, "c").iter().all(|row| !matches!(
        row,
        AppGrantRow::Account { on: true, .. } | AppGrantRow::Mailbox { on: true, .. }
    )));
    let row = AppGrantRow::Mailbox {
        id: "m1".into(),
        label: String::new(),
        on: false,
    };
    assert_eq!(
        row.grant(),
        Some(AppGrant::Mailbox {
            mailbox_id: "m1".into()
        })
    );
    assert_eq!(AppGrantRow::Own(String::new()).grant(), None);
    for copy in [BRUH_APPS_LABEL, BRUH_APPS_HINT, BRUH_APPS_NONE] {
        assert!(
            !copy.contains(['–', '—', '•', '·']) && !copy.contains(" - "),
            "{copy}"
        );
    }
}

#[test]
fn a_switch_shows_the_bruhs_grant() {
    let bruh = AppsBruh {
        agent_id: "a".into(),
        name: "Ada".into(),
        apps: vec!["v1-x".into()],
        mail: vec!["m1".into()],
        unavailable: None,
        look: Default::default(),
    };
    let token = |id: &str| AppGrant::Token {
        entry_id: id.into(),
    };
    let mailbox = |id: &str| AppGrant::Mailbox {
        mailbox_id: id.into(),
    };
    assert!(grant_switch_on(&bruh, &token("v1-x")));
    assert!(!grant_switch_on(&bruh, &token("m1")));
    assert!(grant_switch_on(&bruh, &mailbox("m1")));
    assert!(!grant_switch_on(&bruh, &mailbox("v1-x")));
}

#[test]
fn grants_toggle_one_id_and_stay_bounded() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        toggle_grant(&s(&["b"]), "a", true, MAX_APP_GRANTS),
        Ok(s(&["a", "b"]))
    );
    assert_eq!(
        toggle_grant(&s(&["a", "b"]), "a", false, MAX_APP_GRANTS),
        Ok(s(&["b"]))
    );
    assert_eq!(
        toggle_grant(&s(&["a"]), "a", true, MAX_APP_GRANTS),
        Ok(s(&["a"]))
    );
    assert!(toggle_grant(&s(&[]), "../x", true, MAX_APP_GRANTS).is_err());
    let full: Vec<String> = (0..16).map(|i| format!("m{i}")).collect();
    assert_eq!(
        toggle_grant(&full, "m99", true, MAX_MAIL_GRANTS),
        Err("Grant at most 16 mail accounts.")
    );
    assert!(toggle_grant(
        &s(&[]),
        &format!("mailbox-v1-{}", "a".repeat(64)),
        true,
        MAX_MAIL_GRANTS
    )
    .is_ok());
}

#[test]
fn full_lists_refuse_new_ids_but_keep_the_rest() {
    let apps: Vec<String> = (0..MAX_APP_GRANTS).map(|i| format!("v1-{i:02}")).collect();
    assert_eq!(
        toggle_grant(&apps, "v1-zz", true, MAX_APP_GRANTS),
        Err("Grant at most 64 plugin accounts.")
    );
    let mut sorted = apps.clone();
    sorted.sort();
    assert_eq!(
        toggle_grant(&apps, "v1-00", true, MAX_APP_GRANTS),
        Ok(sorted.clone()),
        "a grant already on is no change"
    );
    assert_eq!(
        toggle_grant(&apps, "v1-00", false, MAX_APP_GRANTS).map(|list| list.len()),
        Ok(MAX_APP_GRANTS - 1)
    );
    assert_eq!(
        toggle_grant(&[], "../x", true, MAX_APP_GRANTS),
        Err("That isn't a plugin account.")
    );
    assert_eq!(
        toggle_grant(
            &["b".into(), "a".into(), "b".into()],
            "c",
            true,
            MAX_APP_GRANTS
        ),
        Ok(vec!["a".into(), "b".into(), "c".into()])
    );
    let too_long = "a".repeat(81);
    assert!(toggle_grant(&[], &too_long, true, MAX_APP_GRANTS).is_err());
    assert!(toggle_grant(&[], "", false, MAX_APP_GRANTS).is_err());
}

#[test]
fn a_bruh_uses_its_own_app_tokens_and_granted_shared_ones() {
    let token = |id: &str, scope| VaultEntry {
        id: id.into(),
        name: id.into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
        kind: VaultKind::AppToken(AppTokenMeta {
            app: "github".into(),
            account: "me".into(),
            params: BTreeMap::new(),
        }),
    };
    let own = token(
        "v1-own",
        CredentialScope::Bruh {
            agent_id: "a".into(),
        },
    );
    let mut retired = token("retired", CredentialScope::Global);
    let VaultKind::AppToken(meta) = &mut retired.kind else {
        unreachable!()
    };
    meta.app = "gone".into();
    assert!(!usable_app_token(&retired, "a", &["retired".into()]));
    assert_eq!(app_choices(&[retired], "a"), AppChoices::default());
    let shared = token("v1-g", CredentialScope::Global);
    assert!(usable_app_token(&own, "a", &[]) && !usable_app_token(&shared, "a", &[]));
    assert!(
        usable_app_token(&shared, "a", &["v1-g".into()])
            && !usable_app_token(&own, "b", &["v1-own".into()])
    );
    assert_eq!(
        app_choices(&[shared.clone(), own.clone()], "a"),
        AppChoices {
            own: vec![own.clone()],
            shared: vec![shared]
        }
    );

    // Never a key, a Project token or another bruh's token.
    let key = VaultEntry {
        kind: VaultKind::Value,
        ..token("v1-k", CredentialScope::Global)
    };
    let project = token(
        "v1-p",
        CredentialScope::Project {
            path: "/work".into(),
        },
    );
    let granted = ["v1-k".to_owned(), "v1-p".to_owned()];
    assert!(!usable_app_token(&key, "a", &granted) && !usable_app_token(&project, "a", &granted));
    let zed = VaultEntry {
        name: "Zed".into(),
        ..token("v1-z", CredentialScope::Global)
    };
    let ada = VaultEntry {
        name: "ada".into(),
        ..token("v1-y", CredentialScope::Global)
    };
    assert_eq!(
        app_choices(&[zed.clone(), key, project, own, ada.clone()], "b"),
        AppChoices {
            own: Vec::new(),
            shared: vec![ada, zed]
        }
    );
}

#[test]
fn app_calls_follow_the_access_level_and_send_as_me() {
    let found = |app: &str| {
        AppLookup::Found(AppTarget {
            entry_id: format!("v1-{app}"),
            app: app.into(),
            account: "me".into(),
        })
    };
    let at = |level, send_as_me, can_deliver| BruhAccess {
        level,
        send_as_me,
        can_deliver,
    };
    let claude = AgentProvider::Claude;
    let slack = |method: &str, path: &str| json!({"app": "slack", "method": method, "path": path, "body": {}});
    let read = slack("POST", "/api/conversations.history");
    let post = slack("POST", "/api/chat.postMessage");
    assert_eq!(
        app_gate(
            &at(AccessLevel::Ask, false, false),
            claude,
            &read,
            &found("slack")
        ),
        Gate::Allow
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Ask, true, false),
            claude,
            &post,
            &found("slack")
        ),
        Gate::Approve
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, false, false),
            claude,
            &post,
            &found("slack")
        ),
        Gate::Approve
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, false),
            claude,
            &post,
            &found("slack")
        ),
        Gate::Allow
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::ReadOnly, true, true),
            claude,
            &read,
            &found("slack")
        ),
        Gate::Deny(APPS_NEED_ASK)
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, true),
            AgentProvider::Codex,
            &read,
            &found("slack")
        ),
        Gate::Deny(APPS_NEED_ASK)
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, true),
            claude,
            &read,
            &AppLookup::Missing(APP_NOT_GRANTED)
        ),
        Gate::Deny(APP_NOT_GRANTED)
    );
    let merge = json!({"app": "github", "method": "PUT", "path": "/repos/o/r/pulls/1/merge"});
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, false),
            claude,
            &merge,
            &found("github")
        ),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, false, true),
            claude,
            &merge,
            &found("github")
        ),
        Gate::Allow
    );
    // Final review A1 I1: at Full with Can deliver but not Send as me, a
    // comment sent over GraphQL never skips the card its REST form gets.
    let graphql_comment = json!({"app": "github", "method": "POST", "path": "/graphql", "body": {
        "query": "mutation{addComment(input:{subjectId:\"I_1\",body:\"fixed\"}){clientMutationId}}"
    }});
    let rest_comment = json!({"app": "github", "method": "POST", "path": "/repos/o/r/issues/1/comments", "body": {"body": "fixed"}});
    let deliverer = at(AccessLevel::Full, false, true);
    assert_eq!(
        app_gate(&deliverer, claude, &rest_comment, &found("github")),
        Gate::Approve
    );
    assert_eq!(
        app_gate(&deliverer, claude, &graphql_comment, &found("github")),
        Gate::Deny(crate::apps::APP_GITHUB_GRAPHQL_WRITES)
    );
    let patch = json!({"app": "stripe", "method": "POST", "path": "/v1/products/p", "query": {"active":false}});
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, false, false),
            claude,
            &patch,
            &found("stripe")
        ),
        Gate::Allow
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Ask, false, false),
            claude,
            &patch,
            &found("stripe")
        ),
        Gate::Approve
    );
    // A target for another app never serves the call; a bad call is
    // refused with its reason.
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, true),
            claude,
            &patch,
            &found("github")
        ),
        Gate::Deny(APP_NOT_GRANTED)
    );
    assert_eq!(
        app_gate(
            &at(AccessLevel::Full, true, true),
            claude,
            &json!({"app": "stripe", "method": "GET", "path": "x"}),
            &found("stripe")
        ),
        Gate::Deny(APP_PATH)
    );
    assert_eq!(
        list_apps_gate(&at(AccessLevel::Ask, false, false), claude),
        Gate::Allow
    );
}

#[test]
fn the_app_gate_refuses_before_it_looks_and_classifies_the_normalized_call() {
    let full = BruhAccess {
        level: AccessLevel::Full,
        send_as_me: true,
        can_deliver: false,
    };
    let claude = AgentProvider::Claude;
    let github = AppLookup::Found(AppTarget {
        entry_id: "v1-gh".into(),
        app: "github".into(),
        account: "octo".into(),
    });
    let gate_of = |input: Value| app_gate(&full, claude, &input, &github);
    // An escape can't hide a merge (F4), nor a lower-case method.
    assert_eq!(
        gate_of(json!({"app": "github", "method": "PUT", "path": "/repos/o/r/pulls/1/%6Derge"})),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        gate_of(json!({"app": "github", "method": "PUT", "path": "/REPOS/o/r/PULLS/1/MERGE"})),
        Gate::Deny(DELIVERY_DENIAL)
    );
    // GraphQL only as a POST with no URL query (ruling A over F5).
    assert_eq!(
        gate_of(json!({"app": "github", "method": "GET", "path": "/graphql",
                "query": {"query": "mutation{x}"}})),
        Gate::Deny(APP_GRAPHQL_SHAPE)
    );
    assert_eq!(
        gate_of(
            json!({"app": "github", "method": "POST", "path": "/graphql",
                "body": {"query": "mutation{mergePullRequest(input:{}){clientMutationId}}"}})
        ),
        Gate::Deny(crate::apps::APP_GITHUB_GRAPHQL_WRITES)
    );
    // An endpoint the allowlist doesn't name is refused with its copy.
    assert_eq!(
        gate_of(json!({"app": "github", "method": "POST", "path": "/user/keys", "body": {}})),
        Gate::Deny("Bruhs can't call that endpoint of GitHub yet.")
    );
    // A model-written "as", a header or a host is refused by the parse.
    for input in [
        json!({"app": "github", "method": "GET", "path": "/user", "as": "work"}),
        json!({"app": "github", "method": "GET", "path": "/user", "headers": {}}),
        json!({"app": "github", "method": "GET"}),
        json!("GET /user"),
    ] {
        assert_eq!(gate_of(input), Gate::Deny(APP_CALL_SHAPE));
    }
    // An unknown app is refused before the lookup, which would refuse
    // it too.
    assert_eq!(
        app_gate(
            &full,
            claude,
            &json!({"app": "myspace", "method": "GET", "path": "/x"}),
            &AppLookup::Missing(APP_NOT_GRANTED)
        ),
        Gate::Deny(UNKNOWN_APP)
    );
    // Unavailable comes first, even for a call that doesn't parse.
    assert_eq!(
        app_gate(
            &BruhAccess::default(),
            claude,
            &json!(null),
            &AppLookup::Missing(APP_NOT_GRANTED)
        ),
        Gate::Deny(APPS_NEED_ASK)
    );
    assert_eq!(
        list_apps_gate(&full, AgentProvider::Codex),
        Gate::Deny(APPS_NEED_ASK)
    );
    assert_eq!(
        apps_unavailable(AccessLevel::Ask, AgentProvider::Codex),
        Some(APPS_NEED_ASK)
    );
    assert_eq!(apps_unavailable(AccessLevel::Ask, claude), None);
    // Delivery never asks: at Ask it is refused (D7).
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        send_as_me: true,
        can_deliver: true,
    };
    assert_eq!(
        app_gate(
            &ask,
            claude,
            &json!({"app": "github", "method": "PUT", "path": "/repos/o/r/pulls/1/merge"}),
            &github
        ),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        list_apps_gate(&BruhAccess::default(), claude),
        Gate::Deny(APPS_NEED_ASK)
    );
    // Only Claude asks before each call, so every other runtime is out,
    // for all three tools.
    let read = json!({"app": "github", "method": "GET", "path": "/user"});
    let mail = json!({"to": "ann@x.test", "subject": "s", "body": "b"});
    let mailbox = MailLookup::Found(MailTarget {
        mailbox_id: "m".into(),
        account: "me@x.test".into(),
        reply_subject: None,
    });
    for provider in AgentProvider::ALL
        .into_iter()
        .filter(|provider| *provider != claude)
    {
        assert_eq!(
            apps_unavailable(AccessLevel::Full, provider),
            Some(APPS_NEED_ASK)
        );
        assert_eq!(
            app_gate(&full, provider, &read, &github),
            Gate::Deny(APPS_NEED_ASK)
        );
        assert_eq!(list_apps_gate(&full, provider), Gate::Deny(APPS_NEED_ASK));
        assert_eq!(
            mail_gate(&full, provider, &mail, &mailbox),
            Gate::Deny(APPS_NEED_ASK)
        );
    }
    assert_eq!(apps_unavailable(AccessLevel::Full, claude), None);
}

#[test]
fn the_card_input_adds_the_account_it_goes_as() {
    let target = AppTarget {
        entry_id: "v1-gh".into(),
        app: "github".into(),
        account: "octo".into(),
    };
    let input = json!({"app": "github", "method": "GET", "path": "/user"});
    assert_eq!(
        app_card_input(&input, &target),
        json!({"app": "github", "method": "GET", "path": "/user", "as": "octo",
                "as_id": "v1-gh"})
    );
    // Two accounts with one label give two cards, so an approval of one
    // never serves the other (review I1).
    let twin = AppTarget {
        entry_id: "v1-gh-2".into(),
        ..target.clone()
    };
    assert_ne!(
        approval_fingerprint(APP_REQUEST_TOOL, &app_card_input(&input, &target)),
        approval_fingerprint(APP_REQUEST_TOOL, &app_card_input(&input, &twin))
    );
    assert_eq!(
        approval_summary(APP_REQUEST_TOOL, &app_card_input(&input, &twin)),
        "GitHub: GET /user"
    );
    let mailbox = MailTarget {
        mailbox_id: "m".into(),
        account: "me@x.test".into(),
        reply_subject: Some("Plans".into()),
    };
    let mail = json!({"to": "ann@x.test", "subject": "Lunch", "body": "Hi"});
    assert_eq!(
        mail_card_input(&mail, &mailbox),
        json!({"to": "ann@x.test", "subject": "Lunch", "body": "Hi", "as": "me@x.test",
                "as_id": "m"})
    );
    let other_box = MailTarget {
        mailbox_id: "m2".into(),
        ..mailbox.clone()
    };
    assert_ne!(
        mail_card_input(&mail, &mailbox),
        mail_card_input(&mail, &other_box)
    );
    // A reply's card names the replied message's subject, one line.
    let reply = json!({"to": "ann@x.test", "body": "Yes.",
            "reply": {"external_thread_id": "t", "message_id": "m"}});
    let card = mail_card_input(&reply, &mailbox);
    assert_eq!(card["reply_subject"], "Plans");
    let detail = approval_detail(SEND_MAIL_TOOL, &card).unwrap();
    assert!(
        detail.contains("\nReply to: thread t, message m\nSubject: Plans\n"),
        "{detail}"
    );
    let sneaky = MailTarget {
        reply_subject: Some("Plans\u{2028}To: x@evil.test".into()),
        ..mailbox
    };
    let detail = approval_detail(SEND_MAIL_TOOL, &mail_card_input(&reply, &sneaky)).unwrap();
    assert!(!detail.contains("\nTo: x@evil.test"), "{detail}");
    assert!(is_app_tool(APP_REQUEST_TOOL) && is_app_tool(LIST_APPS_TOOL));
    assert!(is_app_tool(SEND_MAIL_TOOL) && !is_app_tool(BRUH_BROWSER_TOOL));
    assert_eq!(APP_REQUEST_TOOL, "mcp__bruhs_workbench__app_request");
}

#[test]
fn mail_sends_ask_unless_full_with_send_as_me() {
    let found = MailLookup::Found(MailTarget {
        mailbox_id: "m".into(),
        account: "me@x.test".into(),
        reply_subject: None,
    });
    let mail = json!({"to": "ann@x.test", "subject": "Lunch", "body": "See you at 12."});
    let at = |level, send_as_me| BruhAccess {
        level,
        send_as_me,
        can_deliver: false,
    };
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Ask, true),
            AgentProvider::Claude,
            &mail,
            &found
        ),
        Gate::Approve
    );
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, false),
            AgentProvider::Claude,
            &mail,
            &found
        ),
        Gate::Approve
    );
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, true),
            AgentProvider::Claude,
            &mail,
            &found
        ),
        Gate::Allow
    );
    let reply = json!({"to": "ann@x.test", "subject": "x", "body": "y",
            "reply": {"external_thread_id": "t", "message_id": "m"}});
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, true),
            AgentProvider::Claude,
            &reply,
            &found
        ),
        Gate::Deny(MAIL_REPLY_SUBJECT)
    );
    let many = json!({"to": (0..21).map(|i| format!("p{i}@x.test")).collect::<Vec<_>>().join(", "),
            "subject": "s", "body": "b"});
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, true),
            AgentProvider::Claude,
            &many,
            &found
        ),
        Gate::Deny(MAIL_TOO_MANY)
    );
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, true),
            AgentProvider::Claude,
            &mail,
            &MailLookup::Missing(MAIL_FROM_NEEDED)
        ),
        Gate::Deny(MAIL_FROM_NEEDED)
    );
    assert_eq!(
        mail_gate(
            &at(AccessLevel::ReadOnly, true),
            AgentProvider::Claude,
            &mail,
            &found
        ),
        Gate::Deny(APPS_NEED_ASK)
    );
    assert_eq!(
        mail_gate(
            &at(AccessLevel::Full, true),
            AgentProvider::Claude,
            &json!({"to": "ann@x.test", "body": "b", "as": "me@x.test"}),
            &found
        ),
        Gate::Deny(MAIL_CALL_SHAPE)
    );
    // from must name the mailbox the lookup found, in any case.
    let from =
        |from: &str| json!({"from": from, "to": "ann@x.test", "subject": "Lunch", "body": "Hi"});
    let me = at(AccessLevel::Full, true);
    let claude = AgentProvider::Claude;
    assert_eq!(
        mail_gate(&me, claude, &from("Me@X.test"), &found),
        Gate::Allow
    );
    assert_eq!(
        mail_gate(&me, claude, &from("you@x.test"), &found),
        Gate::Deny(MAIL_NOT_GRANTED)
    );
    assert_eq!(
        mail_gate(&me, claude, &from(""), &found),
        Gate::Deny(MAIL_FROM_SHAPE)
    );
}

#[test]
fn mail_input_follows_its_limits() {
    let input = |value: Value| serde_json::from_value::<MailSendInput>(value).unwrap();
    let ok = input(
        json!({"to": "Ann <ann@x.test>", "cc": "bo@x.test; cy@x.test",
            "subject": "Lunch", "body": "Hi\nthere\tyou"}),
    );
    assert_eq!(ok.validate(), Ok(()));
    let reply = input(json!({"to": "ann@x.test", "body": "y",
            "reply": {"external_thread_id": "t", "message_id": "m"}}));
    assert_eq!(reply.validate(), Ok(()));
    let cases = [
        (
            json!({"to": "ann@x.test", "body": "b"}),
            MAIL_SUBJECT_NEEDED,
        ),
        (
            json!({"to": "ann@x.test", "subject": "  ", "body": "b"}),
            MAIL_SUBJECT_NEEDED,
        ),
        (
            json!({"to": "ann@x.test", "subject": "s".repeat(999), "body": "b"}),
            MAIL_SUBJECT_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "subject": "a\nBcc: x@y.test", "body": "b"}),
            MAIL_SUBJECT_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "subject": "s", "body": ""}),
            MAIL_BODY_SIZE,
        ),
        (
            json!({"to": "ann@x.test", "subject": "s", "body": "x".repeat(MAIL_BODY_MAX_BYTES + 1)}),
            MAIL_BODY_SIZE,
        ),
        (
            json!({"to": "ann@x.test", "subject": "s", "body": "a\u{7}b"}),
            MAIL_BODY_TEXT,
        ),
        // Final review A1 M7: a mailbox label is an address, up to 254.
        (
            json!({"from": format!("{}@x.test", "x".repeat(MAIL_FROM_MAX_CHARS - 6)), "to": "ann@x.test", "subject": "s", "body": "b"}),
            MAIL_FROM_SHAPE,
        ),
        (
            json!({"from": "", "to": "ann@x.test", "subject": "s", "body": "b"}),
            MAIL_FROM_SHAPE,
        ),
        (
            json!({"from": "me\u{202e}@x.test", "to": "ann@x.test", "subject": "s", "body": "b"}),
            MAIL_FROM_SHAPE,
        ),
        // Final review A1 M8: reply ids are bounded and read as one id.
        (
            json!({"to": "ann@x.test", "body": "y",
                    "reply": {"external_thread_id": "t".repeat(MAIL_REPLY_ID_MAX_BYTES + 1), "message_id": "m"}}),
            MAIL_CALL_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "body": "y",
                    "reply": {"external_thread_id": "t", "message_id": "m, message n"}}),
            MAIL_CALL_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "body": "y",
                    "reply": {"external_thread_id": "t,u", "message_id": "m"}}),
            MAIL_CALL_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "body": "y",
                    "reply": {"external_thread_id": "t", "message_id": ""}}),
            MAIL_CALL_SHAPE,
        ),
        (
            json!({"to": "ann@x.test", "body": "y",
                    "reply": {"external_thread_id": "t\u{202e}", "message_id": "m"}}),
            MAIL_CALL_SHAPE,
        ),
        (
            json!({"to": "", "cc": "bo@x.test", "subject": "s", "body": "b"}),
            MAIL_RECIPIENTS,
        ),
        (
            json!({"to": "not an address", "subject": "s", "body": "b"}),
            MAIL_RECIPIENTS,
        ),
        (
            json!({"to": "ann@x.test", "subject": "s", "body": "b",
                "bcc": (0..20).map(|i| format!("p{i}@x.test")).collect::<Vec<_>>().join(",")}),
            MAIL_TOO_MANY,
        ),
    ];
    for (value, reason) in cases {
        assert_eq!(input(value.clone()).validate(), Err(reason), "{value}");
    }
    // A 254-character address names its mailbox; ids of 256 bytes, of
    // the characters Gmail and Outlook use, name a reply.
    let long_from = format!("{}@x.test", "x".repeat(MAIL_FROM_MAX_CHARS - 7));
    assert_eq!(long_from.chars().count(), MAIL_FROM_MAX_CHARS);
    let named = input(json!({"from": long_from, "to": "ann@x.test", "subject": "s", "body": "b"}));
    assert_eq!(named.validate(), Ok(()));
    let long_reply = input(json!({"to": "ann@x.test", "body": "y", "reply": {
            "external_thread_id": "AAQkAD+/=_-".repeat(24).get(..MAIL_REPLY_ID_MAX_BYTES).unwrap(),
            "message_id": "<CAB1=x@mail.gmail.com>"}}));
    assert_eq!(long_reply.validate(), Ok(()));
    // The body may fill 8 KB; the same address twice counts once.
    let full = input(json!({"to": "ann@x.test, ann@X.TEST", "subject": "s",
            "body": "x".repeat(MAIL_BODY_MAX_BYTES)}));
    assert_eq!(full.validate(), Ok(()));
}
