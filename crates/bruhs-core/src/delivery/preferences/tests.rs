use super::*;
use crate::agent::providers::writer_catalog_test_listings;
use bruhs_models::agent::AgentProvider;
use serde_json::json;

#[tokio::test]
async fn concurrent_writer_options_snapshot_the_inherited_model_and_reject_stale_edits() {
    use bruhs_models::delivery::{
        generation::{GenerationTarget, OptionKind},
        WriterModel,
    };
    // Validate against a fixed Codex listing, not the host's installed CLI.
    let _listings = writer_catalog_test_listings::install(vec![(
        AgentProvider::Codex,
        json!({"models":[
            {"slug":"gpt-6.1-sol","visibility":"list",
             "supported_reasoning_levels":[{"effort":"medium"},{"effort":"high"},{"effort":"ultra"}],
             "service_tiers":[{"id":"priority","name":"Priority"}]},
            {"slug":"gpt-6-luna","visibility":"list",
             "supported_reasoning_levels":[{"effort":"medium"},{"effort":"high"}]}
        ]}),
    )]);
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    let host = DeliveryService::open(root.path()).await.unwrap();
    let legacy =
        serde_json::from_value(serde_json::json!({"kind":"separate","model":"gpt-6.1-sol"}))
            .unwrap();
    host.set_preference(None, DeliveryPreferenceChange::WriterModel(Some(legacy)))
        .await
        .unwrap();
    let edit = |model: &str, kind, value: &str| DeliveryPreferenceChange::GenerationOption {
        target: GenerationTarget::Writer,
        model: model.to_owned(),
        kind,
        value: value.to_owned(),
    };
    let (effort, tier) = tokio::join!(
        host.set_preference(
            Some(&project),
            edit("gpt-6.1-sol", OptionKind::Effort, "ultra")
        ),
        host.set_preference(
            Some(&project),
            edit("gpt-6.1-sol", OptionKind::ServiceTier, "priority")
        ),
    );
    effort.unwrap();
    tier.unwrap();
    for invalid in [
        edit("gpt-6-luna", OptionKind::Effort, "max"),
        edit("gpt-6.1-sol", OptionKind::ContextWindow, "1m"),
    ] {
        assert!(host.set_preference(Some(&project), invalid).await.is_err());
    }
    drop(host);
    let host = DeliveryService::open(root.path()).await.unwrap();
    let env = host.preferences(None).await;
    let repo = host.preferences(Some(&project)).await;
    assert!(matches!(env.writer_model, WriterModel::Separate { options,.. } if options.is_empty()));
    let (model, options) = GenerationTarget::Writer.selection(&repo).unwrap();
    assert_eq!(options.value(model, OptionKind::Effort), Some("ultra"));
    assert_eq!(
        options.value(model, OptionKind::ServiceTier),
        Some("priority")
    );
}

#[tokio::test]
async fn writer_settings_inherit_field_by_field_in_a_linked_checkout() {
    use bruhs_models::delivery::{WriterModel, WritingStyle};
    // Validate against a fixed Claude listing, not the host's installed CLI.
    let _listings = writer_catalog_test_listings::install(vec![(
        AgentProvider::Claude,
        json!({"models":[{"value":"claude-haiku-4-5","displayName":"Haiku 4.5"}]}),
    )]);
    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().join("project");
    let linked = root.path().join("linked");
    let host = DeliveryService::open(root.path()).await.unwrap();
    let separate = WriterModel::Separate {
        options: Default::default(),
        model: "claude-haiku-4-5".into(),
    };
    for (path, change) in [
        (
            None,
            DeliveryPreferenceChange::WriterModel(Some(separate.clone())),
        ),
        (
            Some(project.as_path()),
            DeliveryPreferenceChange::WritingStyle(Some(WritingStyle::Custom)),
        ),
        (
            Some(project.as_path()),
            DeliveryPreferenceChange::WriterInstructions(Some("  Keep issue IDs.  ".into())),
        ),
        (
            Some(linked.as_path()),
            DeliveryPreferenceChange::WriterModel(Some(WriterModel::TextGeneration)),
        ),
    ] {
        host.set_preference(path, change).await.unwrap();
    }
    drop(host);
    let host = DeliveryService::open(root.path()).await.unwrap();
    let read = || async {
        effective_writer(
            &host.state.lock().await.preferences,
            &linked,
            Some(&project),
        )
    };
    let p = read().await;
    assert_eq!(p.writer_model, WriterModel::TextGeneration);
    assert_eq!(p.writing_style, WritingStyle::Custom);
    assert_eq!(p.writer_instructions, "Keep issue IDs.");
    assert!(host
        .set_preference(
            Some(&linked),
            DeliveryPreferenceChange::WriterModel(Some(WriterModel::Separate {
                options: Default::default(),
                model: "missing-model".into()
            }))
        )
        .await
        .is_err());
    host.set_preference(Some(&linked), DeliveryPreferenceChange::WriterModel(None))
        .await
        .unwrap();
    assert_eq!(read().await.writer_model, separate);
    host.set_preference(Some(&project), DeliveryPreferenceChange::ResetWritingStyle)
        .await
        .unwrap();
    assert_eq!(read().await.writing_style, WritingStyle::Repository);
    assert!(read().await.writer_instructions.is_empty());
}
#[tokio::test]
async fn repository_preferences_inherit_and_survive_reopening_the_host() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let repo = tmp.path().join("checkout");
    let svc = DeliveryService::open(tmp.path()).await.unwrap();
    svc.set_preference(
        None,
        DeliveryPreferenceChange::MergeMethod(Some(MergeMethod::Rebase)),
    )
    .await
    .unwrap();
    svc.set_preference(
        Some(&repo),
        DeliveryPreferenceChange::FollowTemplates(Some(false)),
    )
    .await
    .unwrap();
    drop(svc);
    let svc = DeliveryService::open(tmp.path()).await.unwrap();
    assert_eq!(
        svc.preferences(Some(&repo)).await.merge_method,
        MergeMethod::Rebase
    );
    assert!(!svc.preferences(Some(&repo)).await.follow_templates);
    assert!(svc.preferences(None).await.follow_templates);
    let reset = svc
        .set_preference(Some(&repo), DeliveryPreferenceChange::FollowTemplates(None))
        .await
        .unwrap();
    assert!(reset.follow_templates);
}
#[tokio::test]
async fn template_comes_from_a_tracked_blob_in_the_selected_checkout() {
    let repo = bruhs_os::temp::tempdir().unwrap();
    let store = bruhs_os::temp::tempdir().unwrap();
    let git = |args: &[&str]| {
        assert!(std::process::Command::new("git")
            .args(args)
            .current_dir(repo.path())
            .output()
            .unwrap()
            .status
            .success())
    };
    git(&["init", "-q"]);
    std::fs::create_dir(repo.path().join(".github")).unwrap();
    std::fs::write(
        repo.path().join(".github/PULL_REQUEST_TEMPLATE.md"),
        "## Summary\n\n## Tests\n",
    )
    .unwrap();
    git(&["add", ".github"]);
    git(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "template",
    ]);
    let service = DeliveryService::open(store.path()).await.unwrap();
    assert!(service
        .pull_template(repo.path())
        .await
        .unwrap()
        .unwrap()
        .contains("## Tests"));
    service
        .set_preference(None, DeliveryPreferenceChange::FollowTemplates(Some(false)))
        .await
        .unwrap();
    assert_eq!(service.pull_template(repo.path()).await.unwrap(), None);
}
