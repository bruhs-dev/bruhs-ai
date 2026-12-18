use super::*;
#[test]
fn host_folder_layout_handles_nested_groups_and_ssh() {
    assert_eq!(
        folder_names("git@example.org:design/mobile/client.git", true).unwrap(),
        ["example.org", "design", "mobile", "client"]
    );
    assert_eq!(
        folder_names("https://example.org/team/repo.git", false).unwrap(),
        ["repo"]
    );
    assert!(folder_names("https://example.org/team/%2Fbad", true).is_err());
    assert!(folder_names("https://user:token@example.org/repo", true).is_err());
    assert!(folder_names("ssh://-oProxyCommand=id/repo.git", false).is_err());
    assert!(folder_names("git@-oProxyCommand=id:team/repo.git", false).is_err());
    assert!(folder_names("ssh://-oBad@example.org/team/repo.git", false).is_err());
}
#[tokio::test]
async fn clone_preserves_an_existing_checkout_and_returns_the_actual_path() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let src = dir.path().join("source");
    tokio::fs::create_dir(&src).await.unwrap();
    assert!(GitCommand::new(&src, &["init", "-q"])
        .run()
        .await
        .unwrap()
        .success());
    let folders = folder_names("https://example.org/team/repo", true).unwrap();
    let checkout = clone_to(dir.path(), src.to_str().unwrap(), &folders)
        .await
        .unwrap();
    assert!(checkout.join(".git").is_dir());
    assert!(clone_to(dir.path(), src.to_str().unwrap(), &folders)
        .await
        .is_err());
    assert!(checkout.join(".git").is_dir());
}

#[tokio::test]
async fn prompt_clone_retry_recovers_only_its_completed_checkout() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let src = dir.path().join("source");
    tokio::fs::create_dir(&src).await.unwrap();
    assert!(git(&src, &["init", "-q"]).await.unwrap().success());
    let root = tokio::fs::canonicalize(dir.path()).await.unwrap();
    let dest = clone_to(&root, src.to_str().unwrap(), &["docs".into()])
        .await
        .unwrap();
    let repository = PromptRepository::parse("example/docs").unwrap();
    assert!(git(
        &dest,
        &["remote", "set-url", "origin", &repository.clone_url()]
    )
    .await
    .unwrap()
    .success());
    let id = bruhs_models::Uuid::new_v4();
    assert!(!completed_prompt_clone(&dest, &repository, id).await);
    tokio::fs::write(dest.join(PROMPT_CLONE_RECEIPT), id.to_string())
        .await
        .unwrap();
    assert_eq!(
        clone_prompt_repository(&root, &repository, id)
            .await
            .unwrap(),
        dest
    );
    assert!(
        clone_prompt_repository(&root, &repository, bruhs_models::Uuid::new_v4())
            .await
            .is_err()
    );
    assert!(git(
        &dest,
        &[
            "remote",
            "set-url",
            "origin",
            "https://github.com/other/docs.git"
        ]
    )
    .await
    .unwrap()
    .success());
    assert!(clone_prompt_repository(&root, &repository, id)
        .await
        .is_err());
}
