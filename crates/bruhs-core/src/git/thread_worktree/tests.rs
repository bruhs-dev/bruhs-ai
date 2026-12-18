use super::*;
use crate::git::tests::Repo;

#[test]
fn local_text_mode_names_branches_without_a_provider() {
    assert_eq!(
        local_suggestion("Fix search", Mode::Static).unwrap(),
        "Fix search"
    );
    assert_eq!(
        local_suggestion("Fix search", Mode::Semantic).unwrap(),
        "fix/Fix search"
    );
    assert!(local_suggestion("Fix search", Mode::Custom).is_err());
}

#[tokio::test]
async fn generated_branches_disambiguate_without_replacing_refs_and_keep_their_owner() {
    let repo = Repo::new();
    let area = bruhs_os::temp::tempdir().unwrap();
    let path = area.path().join("bruhs-abc");
    add_worktree_inner(
        repo.path(),
        "main",
        &path,
        "bruhs/abc",
        Default::default(),
        Some("bruhs/abc"),
    )
    .await
    .unwrap();
    repo.git(&["branch", "team/Add-Search"]);
    let branch = rename_generated(&path, "bruhs/abc", "team/add-search", Mode::Static)
        .await
        .unwrap();
    assert_eq!(branch, "team/add-search-1");
    assert_eq!(
        owned_branch(repo.path(), &path, "bruhs/abc").await.unwrap(),
        branch
    );
    assert!(owned_branch(repo.path(), &path, "bruhs/def").await.is_err());
    repo.git(&["branch", "fix"]);
    assert_eq!(
        available_name(&path, "fix/broken-tab").await.unwrap(),
        "fix-broken-tab"
    );
    assert_eq!(available_name(&path, "team").await.unwrap(), "team-1");
    assert!(rename_generated(&path, &branch, "main", Mode::Custom)
        .await
        .is_err());
    let exact = rename_generated(&path, &branch, "Issues/BR-42/修正", Mode::Custom)
        .await
        .unwrap();
    assert_eq!(exact, "Issues/BR-42/修正");
    assert_eq!(
        owned_branch(repo.path(), &path, "bruhs/abc").await.unwrap(),
        exact
    );
    assert!(branch_exists(repo.path(), "team/Add-Search").await.unwrap());
    let legacy = area.path().join("legacy");
    add_worktree(repo.path(), "main", &legacy, "team/old-abc")
        .await
        .unwrap();
    assert!(owned_branch(repo.path(), &legacy, "bruhs/abc")
        .await
        .is_ok());
    assert!(owned_branch(repo.path(), &legacy, "bruhs/def")
        .await
        .is_err());
}
