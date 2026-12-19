use super::*;

#[test]
fn custom_runtime_models_survive_role_storage_without_enabling_unsupported_task_jobs() {
    for model in [
        "cursor/sonnet-4",
        "antigravity/gemini-3.1-pro",
        "grok/grok-4",
        "opencode/custom/local-model",
    ] {
        let mut book = RoleBook::default();
        let role = book.add("Custom model").unwrap();
        book.update(&role, |entry| entry.model = Some(model.into()));
        let stored = serde_json::to_string(&book).unwrap();
        let restored = serde_json::from_str::<RoleBook>(&stored)
            .unwrap()
            .sanitized();
        assert_eq!(
            restored.resolve(&role, "").unwrap().model.as_deref(),
            Some(model)
        );
        let tasks = TaskModels {
            summary: Some(model.into()),
            suggestion_model: Some(model.into()),
            review_claude: Some(model.into()),
            review_codex: Some(model.into()),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(tasks.summary, None);
        assert_eq!(tasks.suggestion_model, None);
        assert_eq!(tasks.review_claude, None);
        assert_eq!(tasks.review_codex, None);
    }
    assert_eq!(known_model(Some("opencode/bad model".into())), None);
}

const CLAUDE: &str = "claude-sonnet-4-6";
const CODEX: &str = "gpt-6.1-sol";

#[test]
fn prompt_suggestions_default_on_with_lightweight_provider_models() {
    let models: TaskModels = serde_json::from_str("{}").unwrap();
    assert!(models.prompt_suggestions);
    assert_eq!(models, TaskModels::default());
    assert_eq!(models.suggestion(CLAUDE), "claude-haiku-4-5");
    assert_eq!(models.suggestion(CODEX), "gpt-6-luna");
    for model in [models.suggestion(CLAUDE), models.suggestion(CODEX)] {
        assert!(model_info(model).is_some());
    }
}

#[test]
fn prompt_suggestion_opt_out_and_explicit_model_survive_serialization() {
    let models: TaskModels =
        serde_json::from_str(r#"{"prompt_suggestions":false,"suggestion_model":"gpt-6.1-sol"}"#)
            .unwrap();
    let restored: TaskModels =
        serde_json::from_str(&serde_json::to_string(&models).unwrap()).unwrap();
    assert!(!restored.prompt_suggestions);
    assert_eq!(
        restored.suggestion(CLAUDE),
        CODEX,
        "an explicit override wins"
    );
}

fn book() -> (RoleBook, String, String) {
    let mut book = RoleBook::default();
    let writer = book.add("Writer").unwrap();
    let executor = book.add("Executor").unwrap();
    book.update(&writer, |role| {
        role.use_for = "drafting prose".into();
        role.model = Some(CLAUDE.into());
        role.effort = Some("high".into());
        role.instructions = "Write plainly.".into();
    });
    book.update(&executor, |role| {
        role.model = Some(CODEX.into());
        role.access = Some(PermissionMode::AcceptEdits);
    });
    (book, writer, executor)
}

#[test]
fn roles_are_found_by_id_or_by_name_in_any_case() {
    let (book, writer, _) = book();
    assert_eq!(book.find(&writer).unwrap().name, "Writer");
    assert_eq!(book.find("  writer ").unwrap().id, writer);
    assert_eq!(book.find("EXECUTOR").unwrap().model.as_deref(), Some(CODEX));
    assert!(book.find("Reviewer").is_none());
    assert!(RoleBook::default().is_empty() && !book.is_empty());
}

#[test]
fn a_project_overrides_only_what_it_sets() {
    let (mut book, writer, _) = book();
    assert!(book.update_override("bruhs-ai", &writer, |change| {
        change.model = Some("claude-haiku-4-5".into());
        change.instructions = Some("Write in British English.".into());
    }));
    let here = book.resolve("writer", "bruhs-ai").unwrap();
    assert_eq!(here.model.as_deref(), Some("claude-haiku-4-5"));
    assert_eq!(here.instructions, "Write in British English.");
    // What the project did not set comes from the role.
    assert_eq!(here.effort.as_deref(), Some("high"));
    assert_eq!(here.use_for, "drafting prose");
    let elsewhere = book.resolve("writer", "other").unwrap();
    assert_eq!(elsewhere.model.as_deref(), Some(CLAUDE));
    assert_eq!(elsewhere.instructions, "Write plainly.");
    assert_eq!(book.resolved("bruhs-ai").len(), 2);

    // Clearing every field drops the override, and the project with it.
    assert!(book.update_override("bruhs-ai", &writer, |change| {
        change.model = None;
        change.instructions = Some("   ".into());
    }));
    assert!(book.by_project.is_empty());
    assert!(!book.update_override(" ", &writer, |_| {}));
    assert!(!book.update_override("bruhs-ai", "missing", |_| {}));
}

#[test]
fn edits_are_cleaned_and_names_stay_unique() {
    let (mut book, writer, executor) = book();
    assert!(book.update(&executor, |role| {
        role.id = "hijacked".into();
        role.name = "  writer\n".into();
        role.model = Some("not-a-model".into());
        role.effort = Some("ludicrous".into());
        role.use_for = "x".repeat(MAX_USE_FOR_CHARS + 20);
        role.instructions = "y".repeat(MAX_INSTRUCTIONS_CHARS + 20);
    }));
    let edited = book.find(&executor).unwrap();
    assert_eq!(edited.id, executor);
    assert_eq!(edited.name, "writer 2", "the name was taken");
    assert_eq!(
        (edited.model.as_ref(), edited.effort.as_ref()),
        (None, None)
    );
    assert_eq!(edited.use_for.chars().count(), MAX_USE_FOR_CHARS);
    assert_eq!(edited.instructions.chars().count(), MAX_INSTRUCTIONS_CHARS);
    // Renaming a role to its own name keeps it.
    assert!(book.update(&writer, |role| role.name = "WRITER".into()));
    assert_eq!(book.find(&writer).unwrap().name, "WRITER");
    assert!(book.update(&writer, |role| role.name = String::new()));
    assert_eq!(book.find(&writer).unwrap().name, "Role");
    assert!(!book.update("missing", |_| {}));
}

#[test]
fn removing_a_role_removes_its_overrides_and_the_count_is_capped() {
    let (mut book, writer, executor) = book();
    book.update_override("p", &writer, |change| change.effort = Some("low".into()));
    book.update_override("p", &executor, |change| change.effort = Some("low".into()));
    assert!(book.remove(&writer));
    assert!(!book.remove(&writer));
    assert_eq!(book.by_project["p"].len(), 1);
    assert!(book.remove(&executor));
    assert!(book.by_project.is_empty());
    for n in 0..MAX_ROLES {
        assert!(book.add(&format!("Role {n}")).is_some());
    }
    assert!(book.add("One too many").is_none());
}

#[test]
fn a_stored_book_is_made_safe_to_use() {
    let stored: RoleBook = serde_json::from_value(serde_json::json!({
        "roles": [
            {"id": "a", "name": "Writer", "model": "retired-model", "effort": "high"},
            {"id": "a", "name": "Duplicate id"},
            {"id": "", "name": "No id"},
            {"id": "b", "name": "writer", "access": "plan"}
        ],
        "by_project": {
            "p": [
                {"role": "a", "model": CLAUDE},
                {"role": "gone", "model": CLAUDE},
                {"role": "b"}
            ]
        }
    }))
    .unwrap();
    let book = stored.sanitized();
    assert_eq!(book.roles.len(), 2);
    assert_eq!(book.roles[0].model, None, "an unknown model is dropped");
    assert_eq!(book.roles[0].effort.as_deref(), Some("high"));
    assert_eq!(book.roles[1].name, "writer 2");
    assert_eq!(book.roles[1].access, Some(PermissionMode::Plan));
    assert_eq!(book.by_project["p"].len(), 1);
    assert_eq!(
        book.resolve("a", "p").unwrap().model.as_deref(),
        Some(CLAUDE)
    );
    // An untouched book serializes to almost nothing, and back.
    assert_eq!(
        serde_json::to_string(&RoleBook::default()).unwrap(),
        r#"{"roles":[]}"#
    );
    let round: RoleBook = serde_json::from_str(&serde_json::to_string(&book).unwrap()).unwrap();
    assert_eq!(round, book);
    assert_eq!(
        serde_json::from_str::<RoleBook>("{}").unwrap(),
        RoleBook::default()
    );
}

#[test]
fn a_role_can_narrow_access_but_never_widen_it() {
    use PermissionMode::{AcceptEdits, BypassPermissions, Default, Plan};
    assert_eq!(narrow_access(AcceptEdits, Some(Plan)), Plan);
    assert_eq!(narrow_access(BypassPermissions, Some(Default)), Default);
    assert_eq!(narrow_access(Default, Some(BypassPermissions)), Default);
    assert_eq!(narrow_access(Plan, Some(AcceptEdits)), Plan);
    assert_eq!(narrow_access(AcceptEdits, Some(AcceptEdits)), AcceptEdits);
    assert_eq!(narrow_access(AcceptEdits, None), AcceptEdits);
}

#[test]
fn the_role_command_shows_sets_and_removes_a_threads_role() {
    let (mut book, writer, executor) = book();
    let none = RoleBook::default();
    let keep = |command: RoleCommand| {
        assert_eq!(command.write, RoleWrite::Keep);
        command.notice
    };
    // No argument shows the role, or the roles there are.
    assert_eq!(
        keep(role_command(&none, "", None, "")),
        "No roles yet. Add one in Settings → General."
    );
    assert_eq!(
        keep(role_command(&book, "", None, "  ")),
        "No role. Set one with /role <name>: Writer, Executor."
    );
    assert_eq!(
        keep(role_command(&book, "", Some(&writer), "")),
        "Role: Writer (Claude Sonnet 4.6). /role none removes it."
    );
    // A deleted role reads as no role.
    assert!(keep(role_command(&book, "", Some("gone"), "")).starts_with("No role."));

    // A name, in any case, sets the role as it runs in the project.
    book.update_override("p", &writer, |change| {
        change.model = Some("claude-haiku-4-5".into());
    });
    let set = role_command(&book, "p", None, " WRITER ");
    let RoleWrite::Set(role) = &set.write else {
        panic!("expected a role, got {set:?}");
    };
    assert_eq!(
        (role.id.as_str(), role.model.as_deref()),
        (writer.as_str(), Some("claude-haiku-4-5"))
    );
    assert_eq!(set.notice, "Role: Writer. Model: Claude Haiku 4.5.");
    book.update(&executor, |role| role.model = None);
    assert_eq!(
        role_command(&book, "", Some(&writer), "executor").notice,
        "Role: Executor."
    );

    // An unknown name changes nothing and lists the roles.
    assert_eq!(
        keep(role_command(&book, "", Some(&writer), "Reviewer")),
        "No role named “Reviewer”. Roles: Writer, Executor."
    );
    assert_eq!(
        keep(role_command(&none, "", None, "Reviewer")),
        "No role named “Reviewer”. Add one in Settings → General."
    );

    // none, off and clear remove it; a role with such a name is set.
    for word in ["none", "OFF", "clear"] {
        let removed = role_command(&book, "", Some(&writer), word);
        assert_eq!(removed.write, RoleWrite::Remove);
        assert_eq!(removed.notice, "Role removed.");
    }
    assert_eq!(
        keep(role_command(&book, "", None, "none")),
        "No role is set."
    );
    let odd = book.add("None").unwrap();
    let named = role_command(&book, "", Some(&writer), "none");
    assert!(matches!(named.write, RoleWrite::Set(role) if role.id == odd));
}

#[test]
fn a_session_is_restarted_when_its_instructions_change() {
    // No instructions, before and after: the session resumes.
    assert_eq!(instructions_stamp(None), None);
    assert_eq!(instructions_stamp(Some("  \n")), None);
    assert!(!instructions_changed(None, None));
    // A stamp is the same in every build, and ignores outer whitespace.
    let stamp = instructions_stamp(Some("Write plainly.")).unwrap();
    assert_eq!(stamp, "81ff4a13c3429acb");
    assert_eq!(
        instructions_stamp(Some(" Write plainly.\n")),
        Some(stamp.clone())
    );
    assert!(!instructions_changed(Some(&stamp), Some("Write plainly.")));
    // Set, edited or removed since the session started: restart.
    assert!(instructions_changed(None, Some("Write plainly.")));
    assert!(instructions_changed(Some(&stamp), Some("Be brief.")));
    assert!(instructions_changed(Some(&stamp), None));
}

#[test]
fn task_models_keep_only_what_each_job_can_run() {
    let stored = TaskModels {
        summary: Some(CODEX.into()),
        review_claude: Some(CLAUDE.into()),
        review_codex: Some(CLAUDE.into()),
        ..TaskModels::default()
    };
    let models = stored.sanitized();
    assert_eq!(models.summary, None, "summaries run on Claude");
    assert_eq!(models.review(AgentProvider::Claude), Some(CLAUDE));
    assert_eq!(models.review(AgentProvider::Codex), None);
    assert!(TaskModels::default().is_default() && !models.is_default());
    assert_eq!(serde_json::to_string(&TaskModels::default()).unwrap(), "{}");
    let kept = TaskModels {
        summary: Some("claude-haiku-4-5".into()),
        review_codex: Some(CODEX.into()),
        ..TaskModels::default()
    }
    .sanitized();
    assert_eq!(kept.summary.as_deref(), Some("claude-haiku-4-5"));
    assert_eq!(kept.review(AgentProvider::Codex), Some(CODEX));
}
