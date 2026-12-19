use super::*;
use serde_json::Value;

async fn body(response: Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn errors_keep_the_error_body_shape() {
    let response = AppError::NotFound("meeting m".into()).into_response();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(body(response).await, json!({ "error": "meeting m" }));
}

/// The cause of a 500 is kept for the log instead of being discarded.
#[test]
fn internal_errors_keep_their_cause() {
    let error = AppError::internal_in("list meetings", std::io::Error::other("disk gone"));
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(error.to_string(), "list meetings: disk gone");
    assert_eq!(cause_chain(&error), "disk gone");
    assert_eq!(cause_chain(&AppError::Conflict("busy".into())), "-");
}

#[test]
fn store_errors_map_to_their_status() {
    use bruhs_core::MeetingStoreError as E;
    for (error, status) in [
        (E::MeetingNotFound { id: "m".into() }, StatusCode::NOT_FOUND),
        (E::InvalidInput("bad".into()), StatusCode::BAD_REQUEST),
        (E::Conflict("merged".into()), StatusCode::CONFLICT),
        (
            E::PersistenceFailed("io".into()),
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ] {
        assert_eq!(AppError::from(error).status(), status);
    }
}
