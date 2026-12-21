use super::*;
use bruhs_mock_http::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::backup::{
    BackupJob, BackupOptions, JobState, PreRestoreInfo, RestorePreview, StagedRestore,
};
use serde_json::json;

const ID: &str = "0123456789abcdef0123456789abcdef";
const STAMP: &str = "2026-12-21-1200-12ab";

fn client(server: &MockServer) -> ServerClient {
    ServerClient::new(server.uri(), server.uri())
        .expect("mock HTTP client")
        .local_owner_client()
        .expect("local fixture address")
}

#[test]
fn settings_backup_refuses_remote_or_path_based_endpoints() {
    for url in ["https://example.invalid", "http://127.0.0.1:3000/untrusted"] {
        assert!(ServerClient::new(url, url)
            .unwrap()
            .local_owner_client()
            .is_err());
    }
}

#[tokio::test]
async fn settings_backup_rechecks_the_reviewed_copy_before_each_destructive_call() {
    let server = MockServer::start().await;
    let client = client(&server);
    let mut preview = RestorePreview {
        id: ID.into(),
        bytes: 1200,
        ..Default::default()
    };
    let mut set = PreRestoreInfo {
        stamp: STAMP.into(),
        bytes: 3700,
        ..Default::default()
    };
    let overview = BackupOverview {
        supported: true,
        staged: Some(StagedRestore {
            preview: preview.clone(),
        }),
        pre_restores: vec![set.clone()],
        ..Default::default()
    };
    Mock::given(method("GET"))
        .and(path("/api/backup"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&overview))
        .expect(6)
        .mount(&server)
        .await;
    for source in [
        RestoreSource::Staged { id: ID.into() },
        RestoreSource::PreRestore {
            stamp: STAMP.into(),
        },
    ] {
        Mock::given(method("POST"))
            .and(path("/api/backup/restore/apply"))
            .and(body_json(ApplyRestore {
                source,
                replace: true,
                from_desktop: true,
            }))
            .respond_with(ResponseTemplate::new(200).set_body_json(model::ApplyAccepted::default()))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("DELETE"))
        .and(path(format!("/api/backup/pre-restore/{STAMP}")))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    assert!(matches!(
        execute(&client, Request::Replace(Box::new(preview.clone()))).await,
        Ok(Reply::Accepted)
    ));
    assert!(matches!(
        execute(&client, Request::PutBack(set.clone())).await,
        Ok(Reply::Accepted)
    ));
    assert!(matches!(
        execute(&client, Request::Delete(set.clone())).await,
        Ok(Reply::Changed)
    ));
    set.bytes += 1;
    preview.bytes += 1;
    for request in [
        Request::Replace(Box::new(preview)),
        Request::PutBack(set.clone()),
        Request::Delete(set),
    ] {
        assert!(matches!(
            execute(&client, request).await,
            Err(ServerError::Invalid(model::GONE))
        ));
    }
}

#[tokio::test]
async fn settings_backup_uses_the_owner_header_and_only_hands_a_path_to_the_local_service() {
    let server = MockServer::start().await;
    let root = bruhs_os::temp::tempdir().unwrap();
    let token = root.path().join("owner-fixture");
    let owner = "c".repeat(64);
    std::fs::write(&token, &owner).unwrap();
    let client = client(&server).with_owner_token_file(Some(token));
    let file = root.path().join("none.bruhsbak");
    let password = "synthetic phrase";
    let options = BackupOptions {
        keychain: false,
        audio: false,
        browser_profiles: false,
    };
    let job = BackupJob {
        id: ID.into(),
        state: JobState::Failed {
            message: model::BACKUP_STOPPED.into(),
        },
    };
    for (endpoint, body) in [
        (
            "/api/backup",
            json!({"app":"desktop","destination":file,"overwrite":false,"options":options,"password":password}),
        ),
        (
            "/api/backup/restore",
            json!({"source":{"type":"path","path":file},"password":password}),
        ),
    ] {
        Mock::given(method("POST"))
            .and(path(endpoint))
            .and(header(bruhs_core::owner_token::HEADER, owner.clone()))
            .and(body_json(body))
            .respond_with(ResponseTemplate::new(200).set_body_json(&job))
            .expect(1)
            .mount(&server)
            .await;
    }
    for request in [
        Request::Make {
            destination: file.clone(),
            overwrite: false,
            options,
            password: password.into(),
        },
        Request::Open {
            file: file.clone(),
            password: password.into(),
        },
    ] {
        assert!(matches!(execute(&client,request).await,Ok(Reply::Job(answer)) if answer==job));
    }
    assert!(!file.exists());
}
