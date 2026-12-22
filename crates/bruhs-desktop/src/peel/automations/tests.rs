use super::private_work;

#[test]
fn crew_private_work_requires_an_owned_real_folder_for_the_selected_bruh() {
    let root = bruhs_os::temp::tempdir().expect("isolated root");
    let home = root.path().canonicalize().expect("resolved home");
    let db = home.join("synthetic.db");
    std::fs::write(&db, []).expect("database marker");
    let tree = home.join("bruhs/ada");
    let folder = tree.join("work");
    std::fs::create_dir_all(&folder).expect("synthetic work");
    assert!(!private_work(&db, "ada", &folder));
    let marker = tree.join(".bruhs-owned");
    std::fs::write(&marker, "other").expect("foreign marker");
    assert!(!private_work(&db, "ada", &folder));
    std::fs::write(&marker, "ada").expect("owned marker");
    assert!(private_work(&db, "ada", &folder));
    assert!(!private_work(&db, "sol", &folder));
    assert!(!private_work(&db, "ada", &home));
    #[cfg(unix)]
    {
        std::fs::remove_dir(&folder).expect("replace synthetic work");
        std::os::unix::fs::symlink(&home, &folder).expect("linked work");
        assert!(!private_work(&db, "ada", &folder));
    }
}

#[test]
fn crew_changes_restrict_resume_all_to_mac_and_reject_vault() {
    use super::{supported, ReactiveCommand};
    assert_eq!(
        supported(&ReactiveCommand::RunScheduledTask {
            id: "orchard".into(),
            run_id: bruhs_models::Uuid::new_v4().to_string(),
        }),
        cfg!(target_os = "macos")
    );
    assert_eq!(
        supported(&ReactiveCommand::Apply {
            change: bruhs_models::reactive::ReactiveChange::DeleteSubscription {
                id: "orchard".into()
            }
        }),
        cfg!(target_os = "macos")
    );
    assert!(supported(&ReactiveCommand::SetBruh {
        agent_id: "ada".into(),
        look: Default::default(),
        access: Default::default(),
        effort: None
    }));
    assert!(supported(&ReactiveCommand::SetComputer {
        agent_id: "ada".into(),
        on: false
    }));
    assert!(supported(&ReactiveCommand::DeleteRoom {
        id: "harvest".into()
    }));
    assert!(!supported(&ReactiveCommand::SetVault {
        agent_id: "ada".into(),
        entries: vec![]
    }));
    assert_eq!(
        supported(&ReactiveCommand::ResumeAll),
        cfg!(target_os = "macos")
    );
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn agent_notifications_use_only_the_reactive_snapshot_and_selected_settings_command() {
    use super::{notification_preferences, ReactiveCommand, ReactiveSnapshot, ServerClient};
    use bruhs_mock_http::{
        matchers::{body_json, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    use bruhs_models::reactive::{NotificationSettings, QuietHours};
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri())
        .unwrap()
        .local_owner_client()
        .unwrap();
    let original = ReactiveSnapshot::default();
    let settings = NotificationSettings {
        system_notify: false,
        system_ask: true,
        quiet_hours: Some(QuietHours {
            start: "21:30".into(),
            end: "08:00".into(),
            time_zone: "UTC".into(),
        }),
    };
    Mock::given(method("GET"))
        .and(path("/api/reactive"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&original))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/reactive/commands"))
        .and(body_json(ReactiveCommand::SetNotificationSettings {
            settings: settings.clone(),
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(ReactiveSnapshot {
            notification_settings: settings.clone(),
            ..Default::default()
        }))
        .expect(1)
        .mount(&server)
        .await;
    assert_eq!(
        notification_preferences(&client, None).await.unwrap(),
        original.notification_settings
    );
    assert_eq!(
        notification_preferences(&client, Some(settings.clone()))
            .await
            .unwrap(),
        settings
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn crew_vault_requires_a_local_owner_and_sends_only_the_reviewed_ids() {
    use super::{crew_owner, set_vault, ReactiveCommand, ReactiveSnapshot, ServerClient};
    use bruhs_core::owner_token::{OwnerToken, HEADER};
    use bruhs_mock_http::{
        matchers::{body_json, header, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    let server = MockServer::start().await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("synthetic-owner");
    let token = OwnerToken::generate();
    token.write_to(&file).unwrap();
    let client = ServerClient::new(server.uri(), server.uri())
        .unwrap()
        .with_owner_token_file(None);
    assert!(crew_owner(client.clone()).is_err());
    let foreign = ServerClient::new("https://example.invalid", server.uri())
        .unwrap()
        .with_owner_token_file(Some(file.clone()));
    assert!(crew_owner(foreign).is_err());
    let client = crew_owner(client.with_owner_token_file(Some(file))).unwrap();
    let entries = vec!["v1-deploy".to_owned()];
    Mock::given(method("GET"))
        .and(path("/api/vault"))
        .and(header(HEADER, token.as_str().to_owned()))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(bruhs_models::vault::VaultListing::default()),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/reactive/commands"))
        .and(header(HEADER, token.as_str().to_owned()))
        .and(body_json(ReactiveCommand::SetVault {
            agent_id: "ada".into(),
            entries: entries.clone(),
        }))
        .respond_with(ResponseTemplate::new(200).set_body_json(ReactiveSnapshot::default()))
        .expect(1)
        .mount(&server)
        .await;
    assert!(client.vault_listing().await.unwrap().entries.is_empty());
    set_vault(&client, "ada", entries).await.unwrap();
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn crew_plugin_and_mailbox_grants_change_only_the_named_account_then_reload() {
    use super::{plugin_accounts, ReactiveCommand, ServerClient};
    use bruhs_mock_http::{
        matchers::{body_json, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    use bruhs_models::{
        apps::AppsListing,
        crew::{AppGrant, CREW_PROTOCOL},
    };
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri())
        .unwrap()
        .local_owner_client()
        .unwrap();
    let expected = AppsListing {
        protocol: CREW_PROTOCOL,
        ..Default::default()
    };
    Mock::given(method("GET"))
        .and(path("/api/apps"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&expected))
        .expect(3)
        .mount(&server)
        .await;
    assert_eq!(plugin_accounts(&client, None).await.unwrap(), expected);
    for (grant, on) in [
        (
            AppGrant::Token {
                entry_id: "v1-figma".into(),
            },
            true,
        ),
        (
            AppGrant::Mailbox {
                mailbox_id: "mailbox-v1-gmail".into(),
            },
            false,
        ),
    ] {
        Mock::given(method("POST"))
            .and(path("/api/reactive/commands"))
            .and(body_json(ReactiveCommand::SetAppGrant {
                agent_id: "ada".into(),
                grant: grant.clone(),
                granted: on,
            }))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server)
            .await;
        assert_eq!(
            plugin_accounts(&client, Some(("ada", &grant, on)))
                .await
                .unwrap(),
            expected
        );
    }
    let requests = server.received_requests().await.unwrap();
    let paths: Vec<_> = requests.iter().map(|request| request.url.path()).collect();
    assert_eq!(
        paths,
        [
            "/api/apps",
            "/api/reactive/commands",
            "/api/apps",
            "/api/reactive/commands",
            "/api/apps"
        ]
    );
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn scheduled_conversation_host_scopes_both_history_pages_and_the_reply() {
    use super::{AutomationHost, Host, ReactiveCommand, ReactiveSnapshot};
    use bruhs_mock_http::{
        matchers::{body_json, method, path, query_param, query_param_is_missing},
        Mock, MockServer, ResponseTemplate,
    };
    use std::{env, process::Command};
    let reply = ReactiveCommand::ChatInTaskThread {
        task_id: "harvest".into(),
        thread_id: bruhs_models::ids::ThreadId::try_from("orchard-report").unwrap(),
        message: "Which trees need attention first?".into(),
    };
    const CHILD: &str = "BRUHS_SCHEDULE_HISTORY_TEST";
    if let Ok(origin) = env::var(CHILD) {
        assert!(origin.starts_with("http://127.0.0.1:"));
        assert_eq!(env::var("BRUHS_SERVER_URL").unwrap(), origin);
        let host = Host(tokio::runtime::Handle::current());
        tokio::task::spawn_blocking(move || {
            for (before, expected) in [(None, "second"), (Some("second"), "first")] {
                let runs = host
                    .scheduled_thread_runs("scout", "orchard-report", before)
                    .unwrap();
                assert_eq!(runs.len(), 1);
                assert_eq!(runs[0].id, expected);
            }
            assert!(host
                .scheduled_thread_runs("scout", "orchard-report", Some(".."))
                .is_err());
            host.change(reply).unwrap();
        })
        .await
        .unwrap();
        return;
    }
    let server = MockServer::start().await;
    let page = || {
        Mock::given(method("GET"))
            .and(path("/api/reactive/agents/scout/runs"))
            .and(query_param("thread", "orchard-report"))
    };
    let response = |id: &str| {
        ResponseTemplate::new(200).set_body_json(serde_json::json!([{
            "id": id, "agent_id": "scout", "subscription_id": "harvest",
            "thread_id": "orchard-report", "status": "completed", "prompt": "Report",
            "created_at": 1000, "not_before": 1000, "updated_at": 2000
        }]))
    };
    page()
        .and(query_param_is_missing("before"))
        .respond_with(response("second"))
        .expect(1)
        .mount(&server)
        .await;
    page()
        .and(query_param("before", "second"))
        .respond_with(response("first"))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/reactive/commands"))
        .and(body_json(reply))
        .respond_with(ResponseTemplate::new(200).set_body_json(ReactiveSnapshot::default()))
        .expect(1)
        .mount(&server)
        .await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let origin = server.uri();
    let mut probe = Command::new(env::current_exe().unwrap());
    let test =
        "automations::tests::scheduled_conversation_host_scopes_both_history_pages_and_the_reply";
    probe
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, &origin)
        .env("BRUHS_SERVER_URL", &origin)
        .env("BRUHS_SERVER_TOKEN_FILE", root.path().join("missing"))
        .env("BRUHS_CAPTURE_URL", "http://127.0.0.1:0")
        .env("NO_PROXY", "127.0.0.1")
        .env("HOME", root.path());
    let status = tokio::task::spawn_blocking(move || probe.status().unwrap())
        .await
        .unwrap();
    assert!(status.success());
    server.verify().await;
}
