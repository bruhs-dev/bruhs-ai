use super::{status_code, when, ServerError};
use bruhs_models::meeting_suggestions::failure_message;

#[test]
fn failed_rounds_map_to_the_shared_words() {
    assert_eq!(
        failure_message(status_code(&ServerError::Invalid("no server"))),
        failure_message(None)
    );
    assert!(!when(1_700_000_000_000.0).is_empty());
    assert_eq!(when(f64::NAN), "");
}
