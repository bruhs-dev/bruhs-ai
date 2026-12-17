//! Every reuse test compares against what Git writes itself: a reused
//! worktree must equal `git worktree add`, or the cache must step aside.
use super::*;
use crate::git::tests::Repo;
use std::collections::BTreeMap;
use std::os::unix::fs::{symlink, PermissionsExt};

fn test_store(dir: &Path) -> Store {
    Store {
        setting: dir.join("data").join(SETTING),
        copies: dir.join("cache").join(COPIES),
    }
}

/// Kind, permission bits and contents (or link target) of every path under
/// a worktree, its `.git` file excepted.
type Snapshot = BTreeMap<Vec<u8>, (char, u32, Vec<u8>)>;

fn snapshot(root: &Path) -> Snapshot {
    let mut found = Snapshot::new();
    let mut queue = vec![root.to_owned()];
    while let Some(dir) = queue.pop() {
        for item in fs::read_dir(&dir).unwrap() {
            let path = item.unwrap().path();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .as_os_str()
                .as_bytes()
                .to_vec();
            if relative == b".git" {
                continue;
            }
            let meta = path.symlink_metadata().unwrap();
            let bits = meta.mode() & 0o7777;
            if meta.is_dir() {
                found.insert(relative, ('d', bits, Vec::new()));
                queue.push(path);
            } else if meta.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                found.insert(
                    relative,
                    ('l', bits, target.as_os_str().as_bytes().to_vec()),
                );
            } else {
                found.insert(relative, ('f', bits, fs::read(&path).unwrap()));
            }
        }
    }
    found
}

/// What `git worktree add -b <branch> <dest> <start>` writes, through the
/// same Git runner Bruhs uses.
async fn stock(project: &Path, dest: &Path, branch: &str, start: &str) -> Snapshot {
    register_checkout(project, dest.to_str().unwrap(), Some(branch), start, false)
        .await
        .unwrap();
    snapshot(dest)
}

/// Store a copy of the project's current HEAD.
async fn store_head(project: &Path, store: &Store) -> bool {
    let epoch = store.epoch().unwrap();
    store_copy(store.clone(), epoch, project.to_owned())
        .await
        .is_some()
}

/// Create `dest` from a copy, or with Git when no copy serves it. Returns
/// whether a copy was used.
async fn reuse_or_git(
    store: &Store,
    project: &Path,
    dest: &Path,
    branch: &str,
    start: &str,
) -> bool {
    let used = use_copy(store, project, dest, Some(branch), start)
        .await
        .unwrap();
    if !used {
        assert!(!dest.exists(), "a refused copy leaves nothing behind");
        register_checkout(project, dest.to_str().unwrap(), Some(branch), start, false)
            .await
            .unwrap();
    }
    used
}

async fn trusts_every_file(dest: &Path) -> bool {
    // diff-files compares stat data and reads no contents: it only passes
    // when the index already describes the cloned files.
    GitCommand::new(dest, &["diff-files", "--quiet"])
        .run()
        .await
        .unwrap()
        .success()
}

fn commit_path(repo: &Repo, path: &str, blob: &str) {
    repo.git(&[
        "-c",
        "core.precomposeunicode=false",
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("100644,{blob},{path}"),
    ]);
}

/// Run the named test alone in a child process with its own home folder,
/// for state that is global to a process (trust, the umask). Returns true
/// inside that child.
fn isolated(name: &str) -> bool {
    if std::env::var_os("BRUHS_WORKTREE_REUSE_CHILD").is_some() {
        return true;
    }
    let home = bruhs_os::temp::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads", "1"])
        .env("BRUHS_WORKTREE_REUSE_CHILD", "1")
        .env("HOME", home.path())
        .env("CFFIXED_USER_HOME", home.path())
        .status()
        .unwrap();
    assert!(status.success(), "{name} failed in its own process");
    false
}

#[test]
fn checkout_cache_setting_defaults_on_and_remembers_off() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert_eq!(store.epoch(), Some(Uuid::nil()), "on for a new install");
    assert!(!store.setting.exists(), "reading writes nothing");
    store.set(false).unwrap();
    assert_eq!(fs::read_to_string(&store.setting).unwrap(), "off");
    assert!(test_store(dir.path()).epoch().is_none());
    store.set(true).unwrap();
    let epoch = store.epoch().unwrap();
    assert_ne!(epoch, Uuid::nil(), "turning on again starts a new epoch");
    store.set(true).unwrap();
    assert_eq!(store.epoch(), Some(epoch));
    fs::write(&store.setting, "garbled").unwrap();
    assert!(store.epoch().is_none());
}

#[test]
fn checkout_cache_setting_keeps_the_choice_of_an_earlier_release() {
    for (earlier, lock_only, on) in [
        (Some("off"), false, false),
        (Some("garbled"), false, false),
        (Some("67e55044-10b1-426f-9247-bb680e5fe0c8"), false, true),
        (None, true, false),
        (None, false, true),
    ] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = test_store(dir.path());
        let data = store.setting.parent().unwrap();
        fs::create_dir_all(data).unwrap();
        let old = data.join(EARLIER_SETTING);
        if let Some(text) = earlier {
            fs::write(&old, text).unwrap();
            fs::write(old.with_extension("lock"), "").unwrap();
        }
        if lock_only {
            fs::write(old.with_extension("lock"), "").unwrap();
        }
        assert_eq!(store.epoch().is_some(), on, "{earlier:?} {lock_only}");
        drop(store.lock().unwrap());
        assert_eq!(store.epoch().is_some(), on, "{earlier:?} {lock_only} kept");
        assert!(store.setting.is_file());
        assert!(!old.exists() && !old.with_extension("lock").exists());
    }
}

#[test]
fn checkout_cache_deletes_earlier_copies_without_following_links() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let precious = dir.path().join("precious");
    fs::create_dir_all(cache.join(EARLIER_COPIES).join("abc/files")).unwrap();
    fs::write(cache.join(EARLIER_COPIES).join("abc/files/a"), "a").unwrap();
    fs::set_permissions(
        cache.join(EARLIER_COPIES).join("abc"),
        fs::Permissions::from_mode(0o500),
    )
    .unwrap();
    let stale = cache.join(format!("{EARLIER_RETIRED}x"));
    let recent = cache.join(format!("{EARLIER_RETIRED}y"));
    for folder in [&stale, &recent, &cache.join("unrelated"), &precious] {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join("file"), "kept?").unwrap();
    }
    File::open(&stale)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60))
        .unwrap();
    forget_earlier_copies(&cache).unwrap();
    assert!(!cache.join(EARLIER_COPIES).exists());
    assert!(!stale.exists());
    assert!(
        recent.join("file").is_file(),
        "an earlier release may still be deleting it"
    );
    assert!(cache.join("unrelated/file").is_file());
    // A symlink in place of the folder is removed, not followed.
    symlink(&precious, cache.join(EARLIER_COPIES)).unwrap();
    forget_earlier_copies(&cache).unwrap();
    assert!(cache.join(EARLIER_COPIES).symlink_metadata().is_err());
    assert!(precious.join("file").is_file());
    let leftovers: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .filter(|item| item.file_name().as_bytes().starts_with(RETIRED.as_bytes()))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[tokio::test]
async fn checkout_cache_turning_off_deletes_copies_and_earlier_copies() {
    let repo = Repo::new();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    let earlier = dir.path().join("cache").join(EARLIER_COPIES).join("abc");
    fs::create_dir_all(&earlier).unwrap();
    assert!(store_head(repo.path(), &store).await);
    assert!(store.copies.is_dir());
    store.set(false).unwrap();
    assert!(!store.copies.exists());
    assert!(!earlier.exists());
    assert!(repo.path().join("README.md").is_file());
}

#[tokio::test]
async fn checkout_cache_reuse_writes_what_git_writes() {
    let repo = Repo::new();
    let project = repo.path();
    fs::write(project.join("tool.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(project.join("tool.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("tool.sh", project.join("alias")).unwrap();
    fs::create_dir_all(project.join("deep/er")).unwrap();
    fs::write(project.join("deep/er/.hidden"), "dot\n").unwrap();
    fs::write(project.join(".gitignore"), "ignored\n").unwrap();
    fs::write(project.join("ignored"), "private").unwrap();
    let head = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{},module", head.trim()),
    ]);
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "kinds"]);
    fs::write(project.join("README.md"), "uncommitted edit").unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    let dest = dir.path().join("reused");
    assert!(reuse_or_git(&store, project, &dest, "reused", "main").await);
    assert_eq!(snapshot(&dest), want);
    assert!(trusts_every_file(&dest).await);
    assert_eq!(
        text(&dest, &["branch", "--show-current"]).await.as_deref(),
        Some("reused")
    );
    assert_eq!(
        text(&dest, &["status", "--porcelain"]).await.as_deref(),
        Some("")
    );
    // Edits stay in the worktree they were made in.
    fs::write(dest.join("README.md"), "only here").unwrap();
    let second = dir.path().join("second");
    assert!(reuse_or_git(&store, project, &second, "second", "main").await);
    assert_eq!(
        fs::read_to_string(second.join("README.md")).unwrap(),
        "hello\n"
    );
}

#[tokio::test]
async fn checkout_cache_updates_a_near_copy_to_the_target_tree() {
    let repo = Repo::new();
    let project = repo.path();
    fs::write(project.join("old"), "old\n").unwrap();
    repo.git(&["add", "old"]);
    repo.git(&["commit", "-qm", "old"]);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    repo.git(&["rm", "-q", "old"]);
    fs::write(project.join("new"), "new\n").unwrap();
    fs::write(project.join("README.md"), "changed\n").unwrap();
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "advance"]);
    repo.git(&["branch", "existing"]);
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    let dest = dir.path().join("reused");
    assert!(use_copy(&store, project, &dest, None, "existing")
        .await
        .unwrap());
    assert_eq!(snapshot(&dest), want);
    assert!(trusts_every_file(&dest).await);
    assert_eq!(
        text(&dest, &["rev-parse", "HEAD"]).await,
        text(project, &["rev-parse", "main"]).await
    );
}

#[tokio::test]
async fn checkout_cache_private_build_leaves_submodules_unpopulated() {
    let sub = Repo::new();
    let repo = Repo::new();
    let project = repo.path();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        sub.path().to_str().unwrap(),
        "sub",
    ]);
    repo.git(&["commit", "-qm", "submodule"]);
    // git-config(1): read-tree follows submodule.recurse; worktree add does
    // not populate submodules.
    repo.git(&["config", "submodule.recurse", "true"]);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    assert!(fs::read_dir(dir.path().join("stock/sub"))
        .unwrap()
        .next()
        .is_none());
    let dest = dir.path().join("reused");
    assert!(reuse_or_git(&store, project, &dest, "reused", "main").await);
    assert_eq!(snapshot(&dest), want);
}

#[tokio::test]
async fn checkout_cache_refuses_names_apfs_would_merge() {
    let repo = Repo::new();
    let project = repo.path();
    let blob = repo.git(&["hash-object", "-w", "README.md"]);
    commit_path(&repo, "readme.md", blob.trim());
    repo.git(&["commit", "-qm", "two spellings"]);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(!store_head(project, &store).await, "nothing stored");
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    let dest = dir.path().join("reused");
    assert!(!reuse_or_git(&store, project, &dest, "reused", "main").await);
    assert_eq!(snapshot(&dest), want);
}

#[tokio::test]
async fn checkout_cache_lets_git_write_a_spelling_change() {
    for (before, after) in [
        ("d\u{e9}/x", "de\u{301}/x"),
        ("Docs/x", "docs/x"),
        ("caf\u{e9}", "cafe\u{301}"),
    ] {
        let repo = Repo::new();
        let project = repo.path();
        let blob = repo.git(&["hash-object", "-w", "README.md"]);
        commit_path(&repo, before, blob.trim());
        repo.git(&["commit", "-qm", "before"]);
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = test_store(dir.path());
        assert!(store_head(project, &store).await);
        repo.git(&[
            "-c",
            "core.precomposeunicode=false",
            "rm",
            "-q",
            "--cached",
            before,
        ]);
        commit_path(&repo, after, blob.trim());
        repo.git(&["commit", "-qm", "after"]);
        let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
        assert!(want.contains_key(after.as_bytes()), "{after:?}");
        let dest = dir.path().join("reused");
        assert!(
            !reuse_or_git(&store, project, &dest, "reused", "main").await,
            "{after:?}"
        );
        assert_eq!(snapshot(&dest), want, "{after:?}");
    }
}

#[tokio::test]
async fn checkout_cache_never_bases_an_update_on_changed_attributes() {
    let repo = Repo::new();
    let project = repo.path();
    fs::write(project.join("notes.txt"), "a\nb\n").unwrap();
    fs::write(project.join(".gitattributes"), "# none\n").unwrap();
    repo.git(&["add", "."]);
    repo.git(&["commit", "-qm", "lf"]);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    fs::write(project.join(".gitattributes"), "*.txt eol=crlf\n").unwrap();
    repo.git(&["add", ".gitattributes"]);
    repo.git(&["commit", "-qm", "crlf"]);
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    assert_eq!(want[b"notes.txt".as_slice()].2, b"a\r\nb\r\n");
    let dest = dir.path().join("reused");
    assert!(!reuse_or_git(&store, project, &dest, "reused", "main").await);
    assert_eq!(snapshot(&dest), want);
}

#[tokio::test]
async fn checkout_cache_serves_filters_only_when_no_program_runs() {
    // (driver config, reused)
    for (config, reused) in [
        (&[("filter.lint.clean", "cat")][..], true),
        (&[][..], true),
        (&[("filter.lint.smudge", "sed s/hello/smudged/")][..], false),
        (&[("filter.lint.process", "true")][..], false),
        (&[("filter.lint.required", "true")][..], false),
    ] {
        let repo = Repo::new();
        let project = repo.path();
        fs::write(project.join(".gitattributes"), "*.md filter=lint\n").unwrap();
        repo.git(&["add", ".gitattributes"]);
        repo.git(&["commit", "-qm", "attributes"]);
        for (key, value) in config {
            repo.git(&["config", key, value]);
        }
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = test_store(dir.path());
        assert_eq!(store_head(project, &store).await, reused, "{config:?}");
        let dest = dir.path().join("reused");
        let used = use_copy(&store, project, &dest, Some("reused"), "main")
            .await
            .unwrap();
        assert_eq!(used, reused, "{config:?}");
    }
}

#[tokio::test]
async fn checkout_cache_keeps_copies_across_unrelated_settings() {
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    for (key, value) in [
        ("core.editor", "true"),
        ("user.name", "Other"),
        ("checkout.workers", "4"),
    ] {
        repo.git(&["config", key, value]);
    }
    let dest = dir.path().join("reused");
    assert!(use_copy(&store, project, &dest, Some("reused"), "main")
        .await
        .unwrap());
    repo.git(&["config", "core.autocrlf", "true"]);
    let missed = dir.path().join("missed");
    assert!(!use_copy(&store, project, &missed, Some("missed"), "main")
        .await
        .unwrap());
}

#[tokio::test]
async fn checkout_cache_refuses_a_damaged_copy() {
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let target = describe(&store, project, "main").await.unwrap();
    fs::write(target.entry().join("files/README.md"), "tampered\n").unwrap();
    let dest = dir.path().join("reused");
    assert!(!use_copy(&store, project, &dest, Some("reused"), "main")
        .await
        .unwrap());
    assert!(!dest.exists());
    assert!(!target.entry().exists(), "a damaged copy is deleted");
}

#[tokio::test]
async fn checkout_cache_falls_back_to_git_when_the_branch_moves() {
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let target = describe(&store, project, "main").await.unwrap();
    let stage = bruhs_os::temp::tempdir_in(dir.path()).unwrap();
    prepare(project, &target, stage.path()).await.unwrap();
    fs::write(project.join("README.md"), "later\n").unwrap();
    repo.git(&["commit", "-qam", "later"]);
    let dest = dir.path().join("moved");
    publish(
        &store,
        project,
        &dest,
        stage.path(),
        &target,
        Some("moved"),
        "main",
    )
    .await
    .unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("README.md")).unwrap(),
        "later\n"
    );
    assert_eq!(
        text(&dest, &["status", "--porcelain"]).await.as_deref(),
        Some("")
    );
}

#[tokio::test]
async fn checkout_cache_untrusted_reuse_runs_no_hooks() {
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let marker = dir.path().join("ran");
    for name in ["post-index-change", "post-checkout"] {
        let hook = project.join(".git/hooks").join(name);
        fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(!crate::workspace_trust::is_trusted(project));
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let dest = dir.path().join("reused");
    assert!(use_copy(&store, project, &dest, Some("reused"), "main")
        .await
        .unwrap());
    assert!(!marker.exists());
}

/// Every hook githooks(5) lists, each logging its name, folder and arguments.
const ALL_HOOKS: [&str; 28] = [
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "pre-receive",
    "update",
    "proc-receive",
    "post-receive",
    "post-update",
    "reference-transaction",
    "push-to-checkout",
    "pre-auto-gc",
    "post-rewrite",
    "sendemail-validate",
    "fsmonitor-watchman",
    "p4-changelist",
    "p4-prepare-changelist",
    "p4-post-changelist",
    "p4-pre-submit",
    "post-index-change",
];

#[tokio::test]
async fn checkout_cache_runs_hooks_like_git_worktree_add() {
    if !isolated("git::checkout_cache::tests::checkout_cache_runs_hooks_like_git_worktree_add") {
        return;
    }
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let log = dir.path().join("hooks");
    let hooks = project.join(".git/hooks");
    for name in ALL_HOOKS {
        let line = format!(
            "#!/bin/sh\necho \"{name} $(basename \"$PWD\") $*\" >> '{}'\n",
            log.display()
        );
        fs::write(hooks.join(name), line).unwrap();
        fs::set_permissions(hooks.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    }
    crate::workspace_trust::set_trusted(project, true).unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    assert!(!log.exists(), "building a copy runs no hooks");
    let dest = dir.path().join("first");
    // reference-transaction runs during the checkout with updates reuse
    // cannot replay, so Git checks out.
    assert!(!use_copy(&store, project, &dest, Some("same"), "main")
        .await
        .unwrap());
    assert!(!dest.exists() && !log.exists());
    stock(project, &dest, "same", "main").await;
    let want = fs::read_to_string(&log).unwrap();
    assert!(want.contains("post-index-change first 1 0"), "{want}");
    // Without it, the hooks that run and their order and arguments match a
    // stock checkout into the same folder name on the same new branch.
    fs::remove_file(hooks.join("reference-transaction")).unwrap();
    repo.git(&["worktree", "remove", "--force", dest.to_str().unwrap()]);
    repo.git(&["branch", "-D", "same"]);
    fs::remove_file(&log).unwrap();
    stock(project, &dest, "same", "main").await;
    let want = fs::read_to_string(&log).unwrap();
    repo.git(&["worktree", "remove", "--force", dest.to_str().unwrap()]);
    repo.git(&["branch", "-D", "same"]);
    fs::remove_file(&log).unwrap();
    assert!(use_copy(&store, project, &dest, Some("same"), "main")
        .await
        .unwrap());
    assert_eq!(fs::read_to_string(&log).unwrap(), want);
}

#[tokio::test]
async fn checkout_cache_hook_failures_end_like_git_worktree_add() {
    if !isolated(
        "git::checkout_cache::tests::checkout_cache_hook_failures_end_like_git_worktree_add",
    ) {
        return;
    }
    let repo = Repo::new();
    let project = repo.path();
    crate::workspace_trust::set_trusted(project, true).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    let hooks = project.join(".git/hooks");
    let fail = |name: &str, code: u8| {
        fs::write(hooks.join(name), format!("#!/bin/sh\nexit {code}\n")).unwrap();
        fs::set_permissions(hooks.join(name), fs::Permissions::from_mode(0o755)).unwrap();
    };
    // A failing post-index-change does not fail the checkout.
    fail("post-index-change", 3);
    let stock_dest = dir.path().join("stock-index");
    register_checkout(
        project,
        stock_dest.to_str().unwrap(),
        Some("stock-index"),
        "main",
        false,
    )
    .await
    .unwrap();
    let dest = dir.path().join("reused-index");
    assert!(
        use_copy(&store, project, &dest, Some("reused-index"), "main")
            .await
            .unwrap()
    );
    // A failing post-checkout fails it, and the worktree stays.
    fs::remove_file(hooks.join("post-index-change")).unwrap();
    fail("post-checkout", 4);
    let stock_dest = dir.path().join("stock-checkout");
    assert!(register_checkout(
        project,
        stock_dest.to_str().unwrap(),
        Some("stock-checkout"),
        "main",
        false
    )
    .await
    .is_err());
    assert!(stock_dest.join("README.md").is_file());
    let dest = dir.path().join("reused-checkout");
    assert!(
        use_copy(&store, project, &dest, Some("reused-checkout"), "main")
            .await
            .is_err()
    );
    assert!(dest.join("README.md").is_file());
}

#[tokio::test]
async fn checkout_cache_reads_relative_hook_folders_from_the_target_tree() {
    if !isolated(
        "git::checkout_cache::tests::checkout_cache_reads_relative_hook_folders_from_the_target_tree",
    ) {
        return;
    }
    let repo = Repo::new();
    let project = repo.path();
    crate::workspace_trust::set_trusted(project, true).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    repo.git(&["config", "core.hooksPath", "tools/hooks"]);
    let plain = dir.path().join("plain");
    assert!(use_copy(&store, project, &plain, Some("plain"), "main")
        .await
        .unwrap());
    fs::create_dir_all(project.join("tools/hooks")).unwrap();
    fs::write(
        project.join("tools/hooks/reference-transaction"),
        "#!/bin/sh\n",
    )
    .unwrap();
    fs::set_permissions(
        project.join("tools/hooks/reference-transaction"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let untracked = dir.path().join("untracked");
    assert!(
        use_copy(&store, project, &untracked, Some("untracked"), "main")
            .await
            .unwrap(),
        "a hook only in this worktree does not run in a new one"
    );
    repo.git(&["add", "tools"]);
    repo.git(&["commit", "-qm", "hooks"]);
    let tracked = dir.path().join("tracked");
    assert!(
        !use_copy(&store, project, &tracked, Some("tracked"), "main")
            .await
            .unwrap()
    );
    repo.git(&["config", "core.hooksPath", "../hooks"]);
    let outside = dir.path().join("outside");
    assert!(
        !use_copy(&store, project, &outside, Some("outside"), "main")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn checkout_cache_follows_the_umask() {
    if !isolated("git::checkout_cache::tests::checkout_cache_follows_the_umask") {
        return;
    }
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = test_store(dir.path());
    assert!(store_head(project, &store).await);
    // SAFETY: umask(2) takes a plain mode and cannot fail. This process runs
    // only this test.
    unsafe { libc::umask(0o077) };
    let want = stock(project, &dir.path().join("stock"), "stock", "main").await;
    assert_eq!(want[b"README.md".as_slice()].1, 0o600);
    let dest = dir.path().join("reused");
    reuse_or_git(&store, project, &dest, "reused", "main").await;
    assert_eq!(snapshot(&dest), want);
    // A copy stored under this umask serves it.
    assert!(store_head(&dest, &store).await);
    let again = dir.path().join("again");
    assert!(reuse_or_git(&store, project, &again, "again", "main").await);
    assert_eq!(snapshot(&again), want);
}

#[tokio::test]
async fn checkout_cache_serves_the_next_worktree_after_a_checkout() {
    if !isolated(
        "git::checkout_cache::tests::checkout_cache_serves_the_next_worktree_after_a_checkout",
    ) {
        return;
    }
    assert!(enabled());
    let repo = Repo::new();
    let project = repo.path();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let first = dir.path().join("first");
    super::super::add_worktree(project, "main", &first, "bruhs/first")
        .await
        .unwrap();
    let store = Store::local().unwrap();
    assert!(store.copies.starts_with(std::env::var_os("HOME").unwrap()));
    let target = describe(&store, project, "main").await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), async {
        while !target.entry().join("fingerprint").is_file() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let second = dir.path().join("second");
    assert!(try_checkout(project, &second, Some("bruhs/second"), "main")
        .await
        .unwrap());
    assert_eq!(snapshot(&second), snapshot(&first));
    assert!(trusts_every_file(&second).await);
    set_enabled(false).await.unwrap();
    assert!(!enabled() && !store.copies.exists());
    assert!(second.join("README.md").is_file());
}
