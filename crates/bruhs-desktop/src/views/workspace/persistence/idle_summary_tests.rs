use super::{decode_desktop_state, saved_idle_summary, IdleSummary, PersistedWorkspaceState};

fn saved(json: &str) -> IdleSummary {
    let state = decode_desktop_state(json.as_bytes()).expect("saved state");
    saved_idle_summary(Some(&state))
}

#[test]
fn idle_summary_choices_saved_by_earlier_builds_still_load() {
    assert_eq!(
        saved(r#"{"compact_idle":"before"}"#),
        IdleSummary::WhileWarm
    );
    assert_eq!(saved(r#"{"compact_idle":"never"}"#), IdleSummary::Off);
    assert_eq!(saved(r#"{"compact_idle":"return"}"#), IdleSummary::Offer);
    assert_eq!(saved("{}"), IdleSummary::Offer);
    assert_eq!(saved_idle_summary(None), IdleSummary::Offer);
}

#[test]
fn idle_summary_choices_save_and_load_back() {
    for choice in [IdleSummary::WhileWarm, IdleSummary::Off] {
        let state = PersistedWorkspaceState {
            compact_idle: Some(choice.as_str().to_owned()),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&state).expect("encode");
        let back = decode_desktop_state(&bytes).expect("decode");
        assert_eq!(saved_idle_summary(Some(&back)), choice);
    }
}
