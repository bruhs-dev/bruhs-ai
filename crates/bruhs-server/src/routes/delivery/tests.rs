use super::*;
use axum::http::StatusCode;

#[tokio::test]
async fn repository_reads_and_actions_reject_paths_outside_home_before_running_clis() {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let service = DeliveryService::open(directory.path()).await.unwrap();
    let error = read(
        State(service.clone()),
        Json(ReadRequest {
            forge: Forge::GitHub,
            path: "/tmp".into(),
            query: DeliveryQuery::Pulls,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), StatusCode::FORBIDDEN);
    let error = prepare(
        State(service.clone()),
        Json(PrepareRequest {
            forge: Forge::GitHub,
            path: "/tmp".into(),
            action: DeliveryAction::Comment {
                number: 1,
                body: "review".into(),
            },
            timeout_seconds: 5,
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), StatusCode::FORBIDDEN);
    assert!(service.snapshot().await.actions.is_empty());
}

#[tokio::test]
async fn an_unknown_or_client_invented_action_id_cannot_execute() {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let service = DeliveryService::open(directory.path()).await.unwrap();
    let error = execute(
        State(service),
        Json(ActionId {
            id: "invented-by-client".into(),
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(error.status(), StatusCode::NOT_FOUND);
}
