use super::{custom_model_match, listed_models};

#[test]
fn custom_models_accept_explicit_runtimes_and_survive_an_empty_search() {
    let all = listed_models(&[]);
    assert_eq!(
        custom_model_match("cursor/my-model", "gpt-5.5", &all),
        Some("cursor/my-model".into())
    );
    assert_eq!(
        custom_model_match("", "opencode/local/my-model", &all),
        Some("opencode/local/my-model".into())
    );
    assert_eq!(
        custom_model_match("local", "opencode/local/my-model", &all),
        Some("opencode/local/my-model".into())
    );
    assert!(custom_model_match("unknown/my-model", "gpt-5.5", &all).is_none());
    assert!(custom_model_match("cursor/default", "gpt-5.5", &all).is_none());
}
