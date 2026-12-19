use super::{
    access_groups, chosen, chosen_access, model_groups, role_model_groups, suggestion_model_groups,
    AgentProvider, PermissionMode, DEFAULT_ROLE_MODEL, INHERIT, MAX_ROLES, MODEL_CATALOG,
    ROLE_SLOTS,
};

#[test]
fn custom_role_models_and_the_custom_default_remain_selectable() {
    let groups = role_model_groups(
        "Inherit",
        Some("opencode/local/one"),
        "cursor/custom-model",
        &[],
    );
    let options = &groups[0].options;
    assert!(options
        .iter()
        .any(|option| option.value == "opencode/local/one" && option.label.contains("local/one")));
    assert!(options
        .iter()
        .any(|option| option.value == DEFAULT_ROLE_MODEL && option.label.contains("custom-model")));
}

#[test]
fn a_role_is_never_offered_the_loosest_access() {
    let groups = access_groups("Your access mode");
    let values: Vec<&str> = groups[0]
        .options
        .iter()
        .map(|option| option.value.as_ref())
        .collect();
    assert_eq!(values, [INHERIT, "plan", "default", "acceptEdits"]);
    assert_eq!(chosen_access(INHERIT), None);
    assert_eq!(chosen_access("bypassPermissions"), None);
    assert_eq!(chosen_access("plan"), Some(PermissionMode::Plan));
    assert_eq!(chosen(INHERIT), None);
    assert_eq!(chosen("high").as_deref(), Some("high"));
}

#[test]
fn task_models_offer_only_what_the_job_can_run_and_every_role_has_a_slot() {
    let claude = &model_groups("Default", Some(AgentProvider::Claude))[0].options;
    assert_eq!(claude[0].value, INHERIT);
    assert!(claude[1..]
        .iter()
        .all(|option| option.value.starts_with("claude-")));
    let all = &model_groups("The sender's model", None)[0].options;
    assert_eq!(all.len(), MODEL_CATALOG.len() + 1);
    assert!(suggestion_model_groups()[0]
        .options
        .iter()
        .all(|option| !AgentProvider::for_model(option.value.as_ref()).is_external()));
    assert_eq!(ROLE_SLOTS.len(), MAX_ROLES);
}
