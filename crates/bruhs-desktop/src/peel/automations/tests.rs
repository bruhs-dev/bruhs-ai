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
