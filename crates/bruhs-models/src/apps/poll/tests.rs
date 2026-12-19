use super::*;
use crate::apps::{AppAccount, AppMailbox};
use crate::connections::ServiceProvider;
use crate::reactive::EventSource;
use crate::secrets::SavedCredentialState;
use crate::vault::CredentialScope;
use serde_json::json;

fn listing() -> AppsListing {
    let account = |id: &str, app: &str, name: &str, scope: CredentialScope| AppAccount {
        id: id.into(),
        app: app.into(),
        name: name.into(),
        account: "octo".into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    AppsListing {
        accounts: vec![
            account("v1-w", "github", "Work", CredentialScope::Global),
            account("v1-a", "github", "alt", CredentialScope::Global),
            account(
                "v1-o",
                "github",
                "Own",
                CredentialScope::Bruh {
                    agent_id: "a".into(),
                },
            ),
            account("v1-n", "figma", "Notes", CredentialScope::Global),
        ],
        mailboxes: vec![AppMailbox {
            mailbox_id: "m1".into(),
            provider: ServiceProvider::Gmail,
            account: "me@x.test".into(),
        }],
        ..AppsListing::default()
    }
}

/// D20: a GitHub watch polls with a Global GitHub account, new mail
/// with a mailbox; each list reads as the bruh's Settings read it.
#[test]
fn poll_accounts_go_with_the_watch() {
    let listing = listing();
    let github = vec![
        ("v1-a".to_owned(), "alt".to_owned()),
        ("v1-w".to_owned(), "Work".to_owned()),
    ];
    assert_eq!(
        poll_account_choices(PollWatch::GithubIssues, &listing),
        github
    );
    assert_eq!(
        poll_account_choices(PollWatch::GithubPulls, &listing),
        github
    );
    assert_eq!(
        poll_account_choices(PollWatch::NewMail, &listing),
        vec![("m1".to_owned(), "me@x.test, Gmail".to_owned())]
    );
    let mail = SourceKind::AppPoll {
        app: POLL_APP_MAIL.into(),
        account: "m1".into(),
        query: AppQuery::NewMail,
        poll_ms: APP_POLL_DEFAULT_MS,
    };
    assert_eq!(
        poll_account_label(&mail, &listing).as_deref(),
        Some("me@x.test")
    );
    assert_eq!(
        describe_app_poll(
            &AppQuery::NewMail,
            poll_account_label(&mail, &listing).as_deref()
        ),
        "Email: new mail in me@x.test"
    );
    let gone = SourceKind::AppPoll {
        app: POLL_APP_MAIL.into(),
        account: "m9".into(),
        query: AppQuery::NewMail,
        poll_ms: APP_POLL_DEFAULT_MS,
    };
    assert_eq!(poll_account_label(&gone, &listing), None);
    assert_eq!(poll_account_label(&SourceKind::Custom, &listing), None);
    let form = new_poll_form();
    assert_eq!(
        (form.watch, form.minutes.as_str()),
        (PollWatch::GithubIssues, "5")
    );
    // An account a write left unfinished says so.
    let mut attention = listing;
    attention.accounts[0].state = SavedCredentialState::NeedsAttention;
    assert_eq!(
        poll_account_choices(PollWatch::GithubIssues, &attention)[1].1,
        "Work (needs attention)"
    );
    for copy in [
        STARTS_WHEN_APP,
        NO_GITHUB_ACCOUNTS,
        CHANGE_NEWER_SOURCE,
        CHANGE_TYPE,
    ] {
        assert!(
            !copy.contains(['–', '—', '•', '·']) && !copy.contains(" - "),
            "{copy}"
        );
    }
}

/// Review refuses a poll whose account the listing no longer offers
/// for its watch, so it can't be saved only to fail later.
#[test]
fn a_gone_account_is_refused_before_saving() {
    let listing = listing();
    let form = |watch, account: &str| AppPollForm {
        watch,
        account: account.into(),
        repo: "o/r".into(),
        minutes: "5".into(),
    };
    let ok = form(PollWatch::GithubIssues, "v1-w");
    assert_eq!(check_poll_account(&ok, Some(&listing)), Ok(()));
    for gone in [
        form(PollWatch::GithubIssues, "v1-gone"),
        // A bruh's own account and another app's are never a poll's.
        form(PollWatch::GithubPulls, "v1-o"),
        form(PollWatch::GithubIssues, "v1-n"),
        // A GitHub account can't watch mail.
        form(PollWatch::NewMail, "v1-w"),
    ] {
        assert_eq!(
            check_poll_account(&gone, Some(&listing)),
            Err(APP_POLL_ACCOUNT_GONE),
            "{gone:?}"
        );
    }
    assert_eq!(
        check_poll_account(&form(PollWatch::NewMail, "m1"), Some(&listing)),
        Ok(())
    );
    // No listing yet, or no account chosen: left to the other checks.
    assert_eq!(
        check_poll_account(&form(PollWatch::GithubIssues, "v1-gone"), None),
        Ok(())
    );
    assert_eq!(
        check_poll_account(&form(PollWatch::GithubIssues, ""), Some(&listing)),
        Ok(())
    );
}

/// The account picker offers the watch's accounts after "Choose an
/// account."; an account the form holds that the listing lacks shows
/// as gone. A watch change keeps the account only where it still fits.
#[test]
fn the_account_picker_follows_the_watch() {
    let listing = listing();
    let mut form = AppPollForm::default();
    assert_eq!(
        poll_account_options(&form, &listing),
        [
            (String::new(), POLL_ACCOUNT_NEEDED.to_owned()),
            ("v1-a".to_owned(), "alt".to_owned()),
            ("v1-w".to_owned(), "Work".to_owned()),
        ]
    );
    form.watch = PollWatch::NewMail;
    assert_eq!(
        poll_account_options(&form, &listing),
        [
            (String::new(), POLL_ACCOUNT_NEEDED.to_owned()),
            ("m1".to_owned(), "me@x.test, Gmail".to_owned()),
        ]
    );
    form.account = "m9".into();
    assert_eq!(
        poll_account_options(&form, &listing)[1],
        ("m9".to_owned(), APP_POLL_ACCOUNT_GONE.to_owned())
    );
    let github = AppPollForm {
        watch: PollWatch::GithubIssues,
        account: "v1-w".into(),
        repo: "o/r".into(),
        minutes: "5".into(),
    };
    let pulls = poll_form_with_watch(&github, PollWatch::GithubPulls, Some(&listing));
    assert_eq!(
        (pulls.account.as_str(), pulls.repo.as_str()),
        ("v1-w", "o/r")
    );
    let mail = poll_form_with_watch(&github, PollWatch::NewMail, Some(&listing));
    assert_eq!(
        (mail.watch, mail.account.as_str()),
        (PollWatch::NewMail, "")
    );
    assert_eq!(
        poll_form_with_watch(&github, PollWatch::GithubPulls, None).account,
        ""
    );
}

#[test]
fn app_polls_have_stable_wire_shapes_and_limits() {
    let kind = SourceKind::AppPoll {
        app: "github".into(),
        account: "v1-g".into(),
        query: AppQuery::GithubIssues { repo: "o/r".into() },
        poll_ms: 300_000,
    };
    assert_eq!(
        serde_json::to_value(&kind).unwrap(),
        json!({"type": "app_poll", "app": "github", "account": "v1-g",
                "query": {"type": "github_issues", "repo": "o/r"}, "poll_ms": 300_000})
    );
    assert_eq!(
        serde_json::from_value::<SourceKind>(serde_json::to_value(&kind).unwrap()).unwrap(),
        kind
    );
    assert!(validate_app_poll(
        "github",
        "v1-g",
        &AppQuery::GithubPulls {
            repo: "o/r.js".into()
        },
        60_000
    )
    .is_ok());
    assert_eq!(
        validate_app_poll(
            "mail",
            "m",
            &AppQuery::GithubIssues { repo: "o/r".into() },
            60_000
        ),
        Err("That watch doesn't go with that plugin.")
    );
    assert_eq!(
        validate_app_poll("github", "m", &AppQuery::NewMail, 60_000),
        Err(POLL_WATCH_MISMATCH)
    );
    for repo in ["o", "o/r/x", "../r", "o/..", "o/r r", ""] {
        assert_eq!(
            validate_app_poll(
                "github",
                "v1-g",
                &AppQuery::GithubIssues { repo: repo.into() },
                60_000
            ),
            Err("Use owner/name for the repository."),
            "{repo}"
        );
    }
    let long = "a".repeat(101);
    assert!(validate_app_poll(
        "github",
        "v1-g",
        &AppQuery::GithubIssues {
            repo: format!("o/{long}")
        },
        60_000
    )
    .is_err());
    assert!(validate_app_poll("mail", "m", &AppQuery::NewMail, 59_999).is_err());
    assert_eq!(
        validate_app_poll("mail", "m", &AppQuery::NewMail, APP_POLL_MAX_MS + 1),
        Err("Check at most once a minute and at least once a day.")
    );
    assert!(validate_app_poll("mail", "m", &AppQuery::NewMail, APP_POLL_MAX_MS).is_ok());
    for account in ["", " m", "m\u{202e}"] {
        assert_eq!(
            validate_app_poll("mail", account, &AppQuery::NewMail, 60_000),
            Err("Choose an account."),
            "{account:?}"
        );
    }
    assert_eq!(
        describe_app_poll(&AppQuery::NewMail, None),
        "Email: new mail in your mail"
    );
    assert_eq!(
        describe_app_poll(&AppQuery::NewMail, Some("me@x.test")),
        "Email: new mail in me@x.test"
    );
    assert_eq!(
        describe_app_poll(&AppQuery::GithubIssues { repo: "o/r".into() }, None),
        "GitHub: new issues in o/r"
    );
    assert_eq!(
        describe_app_poll(&AppQuery::GithubPulls { repo: "o/r".into() }, None),
        "GitHub: new pull requests in o/r"
    );
    let form = AppPollForm {
        watch: PollWatch::NewMail,
        account: "m".into(),
        repo: String::new(),
        minutes: "5".into(),
    };
    assert_eq!(
        poll_form_kind(&form),
        Ok(SourceKind::AppPoll {
            app: "mail".into(),
            account: "m".into(),
            query: AppQuery::NewMail,
            poll_ms: 300_000
        })
    );
    assert_eq!(
        poll_form_for(&poll_form_kind(&form).unwrap())
            .unwrap()
            .minutes,
        "5"
    );
}

#[test]
fn the_poll_form_round_trips_and_names_what_to_fix() {
    let form = AppPollForm {
        watch: PollWatch::GithubPulls,
        account: " v1-g ".into(),
        repo: " o/r ".into(),
        minutes: "1440".into(),
    };
    let kind = poll_form_kind(&form).unwrap();
    assert_eq!(
        kind,
        SourceKind::AppPoll {
            app: "github".into(),
            account: "v1-g".into(),
            query: AppQuery::GithubPulls { repo: "o/r".into() },
            poll_ms: APP_POLL_MAX_MS
        }
    );
    assert_eq!(
        poll_form_for(&kind),
        Some(AppPollForm {
            watch: PollWatch::GithubPulls,
            account: "v1-g".into(),
            repo: "o/r".into(),
            minutes: "1440".into()
        })
    );
    for minutes in ["0", "1441", "1.5", "", "-1", "five"] {
        let form = AppPollForm {
            minutes: minutes.into(),
            ..form.clone()
        };
        assert_eq!(poll_form_kind(&form), Err(POLL_INTERVAL_RANGE), "{minutes}");
    }
    let bad_repo = AppPollForm {
        repo: "o".into(),
        ..form.clone()
    };
    assert_eq!(poll_form_kind(&bad_repo), Err(REPO_SHAPE));
    let no_account = AppPollForm {
        account: "  ".into(),
        ..form
    };
    assert_eq!(poll_form_kind(&no_account), Err(POLL_ACCOUNT_NEEDED));
    assert_eq!(poll_form_for(&SourceKind::Webhook), None);
    assert_eq!(PollWatch::default(), PollWatch::GithubIssues);
    assert_eq!(
        [
            PollWatch::GithubIssues,
            PollWatch::GithubPulls,
            PollWatch::NewMail
        ]
        .map(watch_label),
        ["New GitHub issues", "New GitHub pull requests", "New email"]
    );
}

#[test]
fn unknown_source_and_vault_kinds_read_as_other() {
    let source: EventSource =
        serde_json::from_value(json!({"id": "s", "name": "n", "enabled": true,
            "kind": {"type": "rss_feed", "url": "https://x.test/feed", "poll_ms": 1}}))
        .unwrap();
    assert_eq!(source.kind, SourceKind::Other);
    assert_eq!(poll_form_for(&source.kind), None);
    assert_eq!(
        source_read_only(&source.kind).as_deref(),
        Some("This source comes from a newer Bruhs. Update to change it.")
    );
    let app = SourceKind::AppPoll {
        app: "github".into(),
        account: "v1-g".into(),
        query: AppQuery::GithubPulls { repo: "o/r".into() },
        poll_ms: 60_000,
    };
    assert_eq!(
        source_read_only(&app).as_deref(),
        Some("GitHub: new pull requests in o/r")
    );
    assert_eq!(source_read_only(&SourceKind::Custom), None);
    // A known kind still refuses a field it doesn't have.
    assert!(serde_json::from_value::<SourceKind>(
        json!({"type": "http", "url": "https://x.test", "poll_ms": 1, "x": 1})
    )
    .is_err());
    assert!(serde_json::from_value::<AppQuery>(
        json!({"type": "github_issues", "repo": "o/r", "x": 1})
    )
    .is_err());
    assert!(serde_json::from_value::<AppQuery>(json!({"type": "rss"})).is_err());
    let vault: crate::vault::VaultKind =
        serde_json::from_value(json!({"kind": "passkey", "rp": "x.test"})).unwrap();
    assert_eq!(vault, crate::vault::VaultKind::Other);
}
