use super::*;

/// A git repository with `files` staged (no commit, so no user
/// configuration is needed).
async fn repo(files: &[&str]) -> bruhs_os::temp::TempDir {
    let dir = bruhs_os::temp::tempdir().unwrap();
    git_in(dir.path(), &["init", "-q"]).await;
    add(dir.path(), files).await;
    dir
}

async fn add(root: &Path, files: &[&str]) {
    for file in files {
        let path = root.join(file);
        tokio::fs::create_dir_all(path.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&path, b"x").await.unwrap();
    }
    let mut args = vec!["add", "--"];
    args.extend(files);
    git_in(root, &args).await;
}

async fn git_in(root: &Path, args: &[&str]) {
    let status = tokio::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .await
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn paths(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.path.as_str()).collect()
}

#[tokio::test]
async fn fuzzy_search_matches_tracked_paths_with_directories_first() {
    let repo = repo(&["src/main.rs", "src/lib.rs", "docs/readme.md", "Cargo.toml"]).await;
    let search = FileSearch::default();

    let found = search.search(repo.path(), "MAIN").await.unwrap();
    assert_eq!(paths(&found), ["src/main.rs"]);
    assert_eq!(found[0].name, "main.rs");

    let found = search.search(repo.path(), "src").await.unwrap();
    assert_eq!(paths(&found), ["src/", "src/lib.rs", "src/main.rs"]);
    assert!(found[0].is_directory && found[0].name == "src/");

    let all = search.search(repo.path(), "").await.unwrap();
    assert_eq!(all.len(), 6, "{all:?}");
}

#[tokio::test]
async fn directory_queries_list_children_and_stay_inside_the_root() {
    let repo = repo(&["src/main.rs", "src/nested/mod.rs"]).await;
    let search = FileSearch::default();

    let found = search.search(repo.path(), "src/").await.unwrap();
    assert_eq!(paths(&found), ["src/nested/", "src/main.rs"]);
    let found = search.search(repo.path(), "src/MA").await.unwrap();
    assert_eq!(paths(&found), ["src/main.rs"]);
    // Still being typed, a file, or outside the root: no matches.
    for query in ["missing/", "src/main.rs/", "../", "src/../../"] {
        assert!(
            search.search(repo.path(), query).await.unwrap().is_empty(),
            "{query}"
        );
    }
}

/// Failures are errors, not an empty list that reads as "no matches".
#[tokio::test]
async fn failures_are_reported() {
    let search = FileSearch::default();
    let plain = bruhs_os::temp::tempdir().unwrap();
    assert!(matches!(
        search.search(plain.path(), "x").await,
        Err(FileSearchError::NotARepository(_))
    ));
    assert!(matches!(
        search.search(&plain.path().join("gone"), "x").await,
        Err(FileSearchError::Root(_))
    ));
}

/// Per-keystroke searches reuse the index until it expires.
#[tokio::test]
async fn the_index_is_reused_within_its_ttl() {
    let repo = repo(&["first.rs"]).await;
    let cached = FileSearch::with_ttl(Duration::from_secs(3600));
    let fresh = FileSearch::with_ttl(Duration::ZERO);
    assert_eq!(
        paths(&cached.search(repo.path(), "").await.unwrap()),
        ["first.rs"]
    );

    add(repo.path(), &["second.rs"]).await;
    assert_eq!(
        paths(&cached.search(repo.path(), "").await.unwrap()),
        ["first.rs"],
        "served from the cache"
    );
    assert_eq!(
        paths(&fresh.search(repo.path(), "").await.unwrap()),
        ["first.rs", "second.rs"]
    );
}

#[test]
fn partial_ranking_matches_a_full_sort_on_tied_and_overfull_pages() {
    for size in [0, 1, 10, 29, 30, 31, 1000] {
        for limit in [0, 1, 10, MAX_RESULTS] {
            let mut values: Vec<_> = (0..size).rev().map(|i| (i % 7, i)).collect();
            let mut expected = values.clone();
            expected.sort();
            expected.truncate(limit);
            keep_best(&mut values, limit, Ord::cmp);
            assert_eq!(values, expected);
        }
    }
}

#[test]
fn ranking_prefers_name_matches_then_recent_changes() {
    let index = RepoIndex {
        files: vec![
            "a/zz_config.rs".into(),
            "config/x.rs".into(),
            "b/config.rs".into(),
        ],
        dirs: vec!["a".into(), "b".into(), "config".into()],
        hotspots: HashMap::from([("b/config.rs".to_string(), 50)]),
    };
    let found = rank(&index, "config");
    assert_eq!(
        paths(&found),
        ["config/", "b/config.rs", "a/zz_config.rs", "config/x.rs"]
    );
}

#[test]
fn entries_keep_the_web_wire_shape() {
    let entry = FileEntry {
        path: "src/".into(),
        name: "src/".into(),
        is_directory: true,
    };
    assert_eq!(
        serde_json::to_value(&entry).unwrap(),
        serde_json::json!({"path": "src/", "name": "src/", "isDirectory": true})
    );
}

#[tokio::test]
async fn list_children_skips_hidden_and_heavy_directories() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    tokio::fs::create_dir_all(root.join("src")).await.unwrap();
    tokio::fs::write(root.join("src/lib.rs"), b"x")
        .await
        .unwrap();
    tokio::fs::write(root.join("readme.md"), b"x")
        .await
        .unwrap();
    tokio::fs::write(root.join(".secret"), b"x").await.unwrap();
    tokio::fs::create_dir_all(root.join("node_modules/pkg"))
        .await
        .unwrap();

    let listed = list_children(root, "").await.unwrap();
    assert_eq!(paths(&listed), ["src/", "readme.md"]);
    let nested = list_children(root, "src").await.unwrap();
    assert_eq!(paths(&nested), ["src/lib.rs"]);
    assert!(list_children(root, "src/../..").await.unwrap().is_empty());
}
