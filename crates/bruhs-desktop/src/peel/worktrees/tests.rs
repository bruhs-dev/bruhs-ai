use super::*;

#[test]
fn project_overrides_replace_the_environment_worktree_settings() {
    let saved = br#"{"text_generation_model":"claude/haiku","project_defaults":{
        "/work/a":{"submodules":"top-level","start_from_remote":true,
        "branch_mode":"custom","branch_prefix":"","branch_instructions":"key first",
        "text_generation_model":"codex/mini"},
        "/work/b":{"model":"x"}}}"#;
    let naming = Naming::default();
    let (prefs, scoped, model) = resolve(
        Some(saved),
        Path::new("/work/a"),
        WorktreePreferences::default(),
        naming.clone(),
        "claude/sonnet",
    );
    assert_eq!(
        prefs,
        WorktreePreferences {
            start_from_remote: true,
            submodules: WorktreeSubmodules::TopLevel,
        }
    );
    assert_eq!(scoped.mode, Mode::Custom);
    assert_eq!(scoped.prefix, "");
    assert_eq!(scoped.instructions, "key first");
    assert_eq!(model, "codex/mini");
    let (prefs, other, model) = resolve(
        Some(saved),
        Path::new("/work/b"),
        WorktreePreferences::default(),
        naming.clone(),
        "claude/sonnet",
    );
    assert_eq!(prefs, WorktreePreferences::default());
    assert_eq!(other, naming);
    assert_eq!(model, "claude/haiku");
    let (_, _, model) = resolve(
        None,
        Path::new("/work/b"),
        WorktreePreferences::default(),
        naming,
        "claude/sonnet",
    );
    assert_eq!(
        model,
        default_suggestion_model(AgentProvider::for_model("claude/sonnet"))
    );
}

#[test]
fn reusing_a_missing_folder_says_so_like_the_desktop() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let host = Host {
        runtime: runtime.handle().clone(),
        state: None,
    };
    let dir = bruhs_os::temp::tempdir().expect("temp dir");
    assert_eq!(
        host.reuse(dir.path(), &dir.path().join("gone")),
        Err("The previous worktree folder is missing.".to_owned())
    );
    assert!(host.cleanup_results().is_empty());
}
