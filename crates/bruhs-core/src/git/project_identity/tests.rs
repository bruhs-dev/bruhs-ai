use super::*;

#[tokio::test]
async fn project_identity_matches_worktrees_and_local_clones_without_an_origin_on_the_source() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let main = temp.path().join("main");
    let worktree = temp.path().join("topic");
    let clone = temp.path().join("copy");
    tokio::fs::create_dir(&main).await.unwrap();
    for args in [
        vec!["init", "-q"],
        vec![
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "Initial",
        ],
        vec!["worktree", "add", "--detach", worktree.to_str().unwrap()],
        vec!["clone", "--local", ".", clone.to_str().unwrap()],
    ] {
        assert!(git(&main, &args).await.unwrap().success());
    }
    let source = project_identity(&main).await.unwrap();
    for checkout in [worktree, clone] {
        tokio::fs::create_dir(checkout.join("docs")).await.unwrap();
        let copy = project_identity(&checkout.join("docs")).await.unwrap();
        assert_eq!(copy.repository, source.repository);
        assert_eq!(copy.relative_path, "docs");
    }
    assert!(project_identity(temp.path()).await.is_none());
}

#[test]
fn origin_keys_handle_credentials_default_ports_and_distinct_servers() {
    let https = network_origin("https://name:secret@EXAMPLE.org/group/app.git?q=secret").unwrap();
    assert_eq!(https, "example.org/group/app");
    assert_eq!(
        network_origin("ssh://user@example.org:22/group/app/").unwrap(),
        https
    );
    assert_eq!(
        network_origin("git@example.org:group/app.git").unwrap(),
        https
    );
    assert_ne!(
        network_origin("ssh://git@example.org:2222/group/app").unwrap(),
        https
    );
    assert!(network_origin("/srv/host/repo.git").is_none());
}
