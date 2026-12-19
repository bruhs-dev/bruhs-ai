use super::*;

#[test]
fn missing_project_branch_generator_uses_the_thread_provider_default() {
    use std::{env, fs, process::Command};

    const CHILD: &str = "BRUHS_WORKTREE_GENERATOR_TEST";
    if let Some(root) = env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let state = root.join("desktop-state.json");
        fs::write(
            &state,
            br#"{"text_generation_model":"local","project_defaults":{
                "/repo":{"text_generation_model":"generator:11111111-1111-4111-8111-111111111111/vendor/editor"}
            }}"#,
        )
        .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let host = Host {
            runtime: runtime.handle().clone(),
            state: Some(state),
        };
        let mut request = WorktreeRequest {
            project: "/repo".into(),
            base: "main".into(),
            identity: "bruhs/thread".into(),
            prompt: "Fix search".into(),
            files: Vec::new(),
            model: "claude/sonnet".into(),
            prefs: WorktreePreferences::default(),
            naming: Naming::default(),
        };
        let (_, _, model) = host.resolve(&request);
        request.project = "/other".into();
        assert_eq!(host.resolve(&request).2, "local");
        fs::write(root.join("selected"), model).unwrap();
        return;
    }

    let dir = bruhs_os::temp::tempdir().unwrap();
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "worktrees::tests::missing_project_branch_generator_uses_the_thread_provider_default",
        ])
        .env(CHILD, dir.path())
        .env("BRUHS_GENERATORS_DB", dir.path().join("generators.sqlite3"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(dir.path().join("selected")).unwrap(),
        default_suggestion_model(AgentProvider::Claude),
        "missing project branch generator must use the thread provider default"
    );
}

#[test]
fn branch_generator_fallback_requires_confirmed_unavailability() {
    let generator = "generator:11111111-1111-4111-8111-111111111111/vendor/editor";
    let saved = serde_json::json!({
        "text_generation_model": generator,
        "project_defaults": {
            "/local": {"text_generation_model": "local"},
            "/id": {"branch_mode": "thread_id"}
        }
    })
    .to_string();
    for (active, expected) in [
        (Ok(true), generator),
        (Err("store unavailable".to_owned()), generator),
        (Ok(false), default_suggestion_model(AgentProvider::Codex)),
    ] {
        let (_, _, model) = resolve(
            Some(saved.as_bytes()),
            Path::new("/repo"),
            WorktreePreferences::default(),
            Naming::default(),
            "codex/mini",
            |selection| {
                assert_eq!(selection, generator);
                active
            },
        );
        assert_eq!(model, expected);
    }
    for (project, expected) in [("/local", "local"), ("/id", generator)] {
        let (_, _, model) = resolve(
            Some(saved.as_bytes()),
            Path::new(project),
            WorktreePreferences::default(),
            Naming::default(),
            "codex/mini",
            |_| panic!("local and thread ID naming must skip the generator store"),
        );
        assert_eq!(model, expected);
    }
}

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
        |_| panic!("explicit CLI model"),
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
        |_| panic!("inherited CLI model"),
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
        |_| panic!("automatic model"),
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
