use super::inventory::file_id;
use super::*;
use bruhs_models::logic::run_place::{worktree_branch, worktree_dir_name, worktree_project_dir};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DeletedCheckout {
    pub thread_id: ThreadId,
    pub path: PathBuf,
    pub project: PathBuf,
    pub branch: String,
    pub keep_when: KeepWhen,
    identity: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct CleanupResult {
    pub request: DeletedCheckout,
    pub message: String,
    pub finished: bool,
}

fn identity(checkout: &Path, original: &Path, project: &Path) -> Option<String> {
    let link = checkout.join(".git");
    let folder = file_id(checkout, true)?;
    let link_id = file_id(&link, false)?;
    let text = fs::read_to_string(&link).ok()?;
    let admin = Path::new(text.trim_end().strip_prefix("gitdir: ")?);
    let parent = project.join(".git/worktrees");
    if !admin.is_absolute() || admin.parent()?.canonicalize().ok()? != parent.canonicalize().ok()? {
        return None;
    }
    let registration = file_id(admin, true)?;
    let back = admin.join("gitdir");
    let back_id = file_id(&back, false)?;
    let target = fs::read_to_string(&back).ok()?;
    if resolve(Path::new(target.trim_end())) != resolve(&original.join(".git")) {
        return None;
    }
    let key = format!("{folder}/{link_id}/{registration}/{back_id}/{text}/{target}");
    Some(format!("{:x}", Sha256::digest(key.as_bytes())))
}

impl DeletedCheckout {
    pub fn capture(
        id: &str,
        path: &Path,
        project: &Path,
        branch: String,
        keep_when: KeepWhen,
    ) -> Option<Self> {
        let path = path.to_owned();
        let project = project.to_owned();
        let identity = identity(&path, &path, &project)?;
        Some(Self {
            thread_id: ThreadId::try_from(id).ok()?,
            path,
            project,
            branch,
            keep_when,
            identity,
        })
    }

    pub(super) fn candidate(&self) -> Candidate {
        Candidate {
            id: self.thread_id.clone(),
            members: BTreeMap::from([(self.thread_id.clone(), (0, None))]),
            path: resolve(&self.path),
            branch: Some(self.branch.clone()),
            scope: self.project.clone(),
            keep: self.keep_when,
            activity: 0,
            settled: false,
            settled_at: None,
            archived: false,
            rules: WorktreeRetention::default(),
            deleted: Some(self.clone()),
        }
    }

    fn permitted(&self, ws: &Workspace) -> Result<(), String> {
        if !ws.pending_worktree_cleanups.contains(self)
            || !ws
                .policy(&self.project)
                .is_some_and(|(on, _, keep)| on && keep == self.keep_when)
        {
            return Err("Cleanup settings or the pending request changed.".into());
        }
        let path = resolve(&self.path);
        if ws.threads().any(|(t, _)| t.id == self.thread_id.as_str())
            || ws.occupied_paths().any(|p| p.starts_with(&path))
        {
            return Err("Another thread or project uses this checkout.".into());
        }
        Ok(())
    }

    async fn verify(&self, checkout: &Path) -> Result<(), String> {
        let owner = worktree_branch(self.thread_id.as_str());
        if identity(checkout, &self.path, &self.project).as_ref() != Some(&self.identity)
            || !crate::git::main_checkout(checkout)
                .await
                .is_some_and(|main| resolve(&main) == resolve(&self.project))
            || !crate::git::thread_owns_branch(&self.project, &self.branch, &owner).await?
        {
            return Err("The checkout was replaced or its Git owner changed.".into());
        }
        Ok(())
    }
}

pub fn cleanup_results(file: &Path) -> std::io::Result<Vec<CleanupResult>> {
    match fs::read(file.with_extension("worktree-cleanups.json")) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn save_results(file: &Path, results: &[CleanupResult]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut temp = bruhs_os::temp::NamedTempFile::new_in(
        file.parent()
            .ok_or_else(|| std::io::Error::other("Missing workspace directory"))?,
    )?;
    temp.write_all(&serde_json::to_vec(results)?)?;
    temp.as_file().sync_all()?;
    temp.persist(file.with_extension("worktree-cleanups.json"))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(())
}

impl RetentionHost {
    pub(super) async fn sweep_deleted(
        &self,
        file: &Path,
        candidates: &[Candidate],
        roots: &[PathBuf],
    ) -> Result<(), String> {
        let previous = cleanup_results(file).map_err(|e| e.to_string())?;
        let mut results = Vec::new();
        for c in candidates {
            let Some(request) = &c.deleted else { continue };
            if let Some(done) = previous
                .iter()
                .find(|r| r.finished && r.request == *request)
            {
                results.push(done.clone());
                continue;
            }
            let result = match roots.iter().find(|root| inside(root, &request.path)) {
                Some(root) => self.remove_deleted(file, root, c, request).await,
                None => Err("Managed folder unavailable. Waiting for reconnection.".to_owned()),
            };
            let (finished, message) = match result {
                Ok(message) => (true, message),
                Err(reason) => (false, format!("Cleanup pending. {reason}")),
            };
            results.push(CleanupResult {
                request: request.clone(),
                finished,
                message,
            });
        }
        if !results.is_empty() || !previous.is_empty() {
            save_results(file, &results).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[expect(
        clippy::significant_drop_tightening,
        reason = "The borrowed checkout guard must survive the final check after the rename"
    )]
    async fn remove_deleted(
        &self,
        file: &Path,
        root: &Path,
        c: &Candidate,
        request: &DeletedCheckout,
    ) -> Result<String, String> {
        let _lock = lock(root).await?;
        let path = &request.path;
        let project = &request.project;
        let kept = |why: String| format!("The worktree was kept. {why}");
        if let Err(reason) = request.permitted(&Workspace::load(file).await?) {
            return Ok(kept(reason));
        }
        let expected = root
            .join(worktree_project_dir(&project.to_string_lossy()))
            .join(worktree_dir_name(&worktree_branch(c.id.as_str())));
        if !inside(root, path) || expected != *path || path.parent().is_none_or(|p| p.is_symlink())
        {
            return Ok(kept(
                "The path is not the thread’s managed checkout.".into(),
            ));
        }
        if !project.is_dir() {
            return Err("The original project is unavailable.".into());
        }
        if !path.try_exists().map_err(|e| e.to_string())? {
            let pending = pending_path(path)?;
            if !pending.try_exists().map_err(|e| e.to_string())? {
                return Ok("The checkout is already absent. Its branch was left alone.".into());
            }
            if path.symlink_metadata().is_ok()
                || request.verify(&pending).await.is_err()
                || crate::git::worktree_branch(project, path)
                    .await
                    .map_err(|e| e.to_string())?
                    .flatten()
                    != c.branch
                || !crate::git::current_branch_matches(&pending, &request.branch)
                    .await
                    .map_err(|e| e.to_string())?
            {
                return Ok(kept(
                    "An interrupted removal needs review in Worktrees.".into(),
                ));
            }
            fs::rename(pending, path).map_err(|e| e.to_string())?;
            forget(root, path).await?;
        }
        if let Err(reason) = request.verify(path).await {
            return Ok(kept(reason));
        }
        let tip = git::head(path).await.map_err(|e| e.to_string())?;
        let guard = Check {
            host: self,
            file,
            project,
            candidate: c,
            tip: &tip,
        };
        let branch = match check_with(root, project, path, &programs().await?, Some(c.keep)).await {
            Ok(branch) if branch == request.branch => branch,
            Ok(_) => return Ok(kept("The active branch changed.".into())),
            Err(reason) => return Ok(kept(reason)),
        };
        if let Err(reason) = guard.validate(path).await {
            return Ok(kept(reason));
        }
        unregister_with_policy(root, project, path, &branch, Some(c.keep), Some(&guard)).await?;
        Ok("The unused checkout was removed. Its Git branch was kept.".into())
    }
}

impl Check<'_> {
    pub(super) async fn validate_deleted(
        &self,
        request: &DeletedCheckout,
        checkout: &Path,
    ) -> Result<(), String> {
        let c = self.candidate;
        request.permitted(&Workspace::load(self.file).await?)?;
        request.verify(checkout).await?;
        if self.host.busy(c) || git::head(checkout).await.map_err(|e| e.to_string())? != self.tip {
            return Err("A turn, task or terminal is active, or the checkout changed.".into());
        }
        self.host
            .folder_available(&c.path, vec![c.id.to_string()])
            .await
    }
}

#[cfg(test)]
#[expect(
    clippy::significant_drop_tightening,
    reason = "Each fixture owns the isolated repository through its final filesystem assertions"
)]
mod tests {
    use super::*;
    use crate::worktrees::tests::git;
    use serde_json::json;

    struct Fixture {
        _dir: bruhs_os::temp::TempDir,
        host: RetentionHost,
        root: PathBuf,
        file: PathBuf,
        request: DeletedCheckout,
    }

    impl Fixture {
        async fn new() -> Self {
            let dir = bruhs_os::temp::tempdir().unwrap();
            let base = dir.path();
            let file = base.join("desktop.json");
            let project = base.join("project");
            let root = base.join("worktrees");
            let path = root.join("project/bruhs-abc");
            fs::create_dir(&project).unwrap();
            inventory::create_project_dir(path.parent().unwrap()).unwrap();
            git(&project, &["init", "-q", "-b", "main"]);
            fs::write(project.join(".gitignore"), "target/\n").unwrap();
            git(&project, &["add", ".gitignore"]);
            git(&project, &["commit", "-qm", "init"]);
            git(
                &project,
                &[
                    "worktree",
                    "add",
                    "-qb",
                    "bruhs/abc",
                    path.to_str().unwrap(),
                ],
            );
            git(
                &project,
                &["config", "branch.bruhs/abc.bruhs-thread", "bruhs/abc"],
            );
            let request = DeletedCheckout::capture(
                "abc",
                &path,
                &project,
                "bruhs/abc".into(),
                KeepWhen::default(),
            )
            .unwrap();
            fs::write(
                &file,
                json!({"pending_worktree_cleanups":[request], "cleanup_deleted_worktrees":true})
                    .to_string(),
            )
            .unwrap();
            let state = Arc::new(AppState::new());
            let coordination = CoordinationRuntime::open(base.join("tasks.json"), state.clone())
                .await
                .unwrap();
            let delivery = DeliveryService::open(base.join("delivery")).await.unwrap();
            Self {
                _dir: dir,
                host: RetentionHost::new(state, coordination, delivery),
                root,
                file,
                request,
            }
        }

        async fn attempt(&self) -> String {
            let candidates = Workspace::load_candidates(&self.file, None).await.unwrap();
            self.host
                .remove_deleted(&self.file, &self.root, &candidates[0], &self.request)
                .await
                .unwrap()
        }
    }

    #[tokio::test]
    async fn offline_deletion_reloads_and_removes_only_the_original_checkout() {
        let f = Fixture::new().await;
        fs::create_dir(f.request.path.join("target")).unwrap();
        fs::write(f.request.path.join("target/build"), "artifact").unwrap();
        let candidates = Workspace::load_candidates(&f.file, None).await.unwrap();
        f.host
            .sweep_deleted(&f.file, &candidates, &[])
            .await
            .unwrap();
        assert!(!cleanup_results(&f.file).unwrap()[0].finished);
        let restarted = Workspace::load_candidates(&f.file, None).await.unwrap();
        f.host
            .sweep_deleted(&f.file, &restarted, std::slice::from_ref(&f.root))
            .await
            .unwrap();
        let outcome = cleanup_results(&f.file).unwrap().remove(0);
        assert!(
            outcome.finished && outcome.message.contains("was removed"),
            "{}",
            outcome.message
        );
        assert!(!f.request.path.exists());
        assert!(crate::git::branch_exists(&f.request.project, "bruhs/abc")
            .await
            .unwrap());
        assert!(f.attempt().await.contains("already absent"));
    }

    #[tokio::test]
    async fn interrupted_move_recovers_the_same_checkout_and_rechecks_files() {
        let f = Fixture::new().await;
        let path = &f.request.path;
        let staging = pending_path(path).unwrap();
        fs::rename(path, &staging).unwrap();
        fs::write(staging.join("late"), "mine").unwrap();
        assert!(f.attempt().await.contains("protection"));
        assert_eq!(fs::read(path.join("late")).unwrap(), b"mine");
        fs::remove_file(path.join("late")).unwrap();
        fs::rename(path, &staging).unwrap();
        assert!(f.attempt().await.contains("was removed"));
    }

    #[tokio::test]
    async fn rejects_same_path_and_branch_after_replacement() {
        let f = Fixture::new().await;
        let r = &f.request;
        git(
            &r.project,
            &["worktree", "remove", r.path.to_str().unwrap()],
        );
        git(
            &r.project,
            &["worktree", "add", r.path.to_str().unwrap(), "bruhs/abc"],
        );
        assert!(f.attempt().await.contains("replaced"));
        assert!(r.path.is_dir());
    }

    #[tokio::test]
    async fn rechecks_project_rules_shared_paths_local_files_branch_and_owner() {
        let f = Fixture::new().await;
        let r = &f.request;
        let original = fs::read_to_string(&f.file).unwrap();
        for update in [
            json!({"cleanup_deleted_worktrees":false}),
            json!({"project_defaults":{(r.project.to_str().unwrap()):{"cleanup_mode":"off"}}}),
            json!({"cleanup_keep_when":"tracked-changes"}),
            json!({"threads":[{"id":"other","worktree_path":r.path}]}),
            json!({"archived_threads":[{"thread":{"id":"other","project_path":r.path.join("subdir")}}]}),
            json!({"project_list":{"entries":[{"path":r.path}]}}),
        ] {
            let mut state: serde_json::Value = serde_json::from_str(&original).unwrap();
            state
                .as_object_mut()
                .unwrap()
                .extend(update.as_object().unwrap().clone());
            fs::write(&f.file, state.to_string()).unwrap();
            assert!(f.attempt().await.contains("kept"));
        }
        fs::write(&f.file, original).unwrap();
        fs::write(r.path.join("notes"), "mine").unwrap();
        assert!(f.attempt().await.contains("protection"));
        fs::remove_file(r.path.join("notes")).unwrap();
        git(&r.path, &["checkout", "-qb", "different"]);
        assert!(f.attempt().await.contains("branch changed"));
        git(&r.path, &["checkout", "-q", "bruhs/abc"]);
        git(
            &r.project,
            &["config", "branch.bruhs/abc.bruhs-thread", "bruhs/other"],
        );
        assert!(f.attempt().await.contains("owner changed"));
        assert!(r.path.is_dir());
    }
}
