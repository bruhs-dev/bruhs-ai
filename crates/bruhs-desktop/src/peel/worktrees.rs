use bruhs_core::worktrees::retention::{cleanup_results, CleanupResult, DeletedCheckout};
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        prompt_suggestion::default_suggestion_model,
        run_place::{
            branch_naming::{Mode, Naming},
            WorkspaceChoice, WorktreePreferences, WorktreeSubmodules,
        },
    },
};
use bruhs_peel::chat::{
    CleanupOutcome, CleanupRequest, CreatedWorktree, WorktreeHost, WorktreeRequest,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;

pub(super) struct Host {
    pub(super) runtime: Handle,
    pub(super) state: Option<PathBuf>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    text_generation_model: Option<String>,
    project_defaults: HashMap<String, Project>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Project {
    text_generation_model: Option<String>,
    submodules: Option<WorktreeSubmodules>,
    start_from_remote: Option<bool>,
    branch_mode: Option<Mode>,
    branch_prefix: Option<String>,
    branch_instructions: Option<String>,
}

fn resolve(
    bytes: Option<&[u8]>,
    project: &Path,
    mut prefs: WorktreePreferences,
    mut naming: Naming,
    thread_model: &str,
) -> (WorktreePreferences, Naming, String) {
    let saved: Saved = bytes
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_default();
    let scoped = project
        .to_str()
        .and_then(|path| saved.project_defaults.get(path));
    if let Some(scoped) = scoped {
        if let Some(mode) = scoped.submodules {
            prefs.submodules = mode;
        }
        if let Some(remote) = scoped.start_from_remote {
            prefs.start_from_remote = remote;
        }
        if let Some(mode) = scoped.branch_mode {
            naming.mode = mode;
        }
        if let Some(prefix) = &scoped.branch_prefix {
            naming.prefix.clone_from(prefix);
        }
        if let Some(instructions) = &scoped.branch_instructions {
            naming.instructions.clone_from(instructions);
        }
    }
    let selected = scoped
        .and_then(|p| p.text_generation_model.as_deref())
        .or(saved.text_generation_model.as_deref());
    let model = match selected {
        None | Some("automatic") => {
            default_suggestion_model(AgentProvider::for_model(thread_model)).to_owned()
        }
        Some(model) => model.to_owned(),
    };
    (prefs, naming, model)
}

impl Host {
    fn saved(&self) -> Option<Vec<u8>> {
        std::fs::read(self.state.as_deref()?).ok()
    }
}

impl WorktreeHost for Host {
    fn repo_placement(&self, project: &Path) -> Option<WorkspaceChoice> {
        bruhs_core::git::project_checkout_defaults(project).placement
    }

    fn current_branch(&self, project: &Path) -> Option<String> {
        self.runtime
            .block_on(bruhs_core::git::branches(project))
            .ok()?
            .current
    }

    fn create(&self, request: &WorktreeRequest) -> Result<CreatedWorktree, String> {
        let saved = self.saved();
        let (prefs, naming, model) = resolve(
            saved.as_deref(),
            &request.project,
            request.prefs,
            request.naming.clone(),
            &request.model,
        );
        let checkout = self.runtime.block_on(async {
            let first = bruhs_core::thread_title::FirstMessage {
                text: &request.prompt,
                files: &request.files,
            };
            let checkout = bruhs_core::git::prepare_thread_worktree(
                &request.project,
                &request.base,
                &request.identity,
                prefs,
                &naming,
                first,
                &model,
            )
            .await?;
            let setup = bruhs_core::git::load_project_setup(&request.project).await?;
            bruhs_core::git::run_project_setup(&checkout.path, &setup).await?;
            Ok::<_, bruhs_core::git::GitError>(checkout)
        });
        let checkout = checkout.map_err(|error| error.to_string())?;
        Ok(CreatedWorktree {
            path: checkout.path,
            branch: checkout.branch,
            notice: checkout.naming_notice,
        })
    }

    fn reuse(&self, project: &Path, worktree: &Path) -> Result<Option<String>, String> {
        if !worktree.is_dir() {
            return Err("The previous worktree folder is missing.".to_owned());
        }
        self.runtime
            .block_on(bruhs_core::git::worktree_branch(project, worktree))
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                "The previous worktree belongs to a different project or was removed.".to_owned()
            })
    }

    fn capture_cleanup(&self, request: &CleanupRequest) -> Option<serde_json::Value> {
        let checkout = DeletedCheckout::capture(
            &request.thread_id,
            &request.path,
            &request.project,
            request.branch.clone(),
            request.keep_when,
        )?;
        serde_json::to_value(checkout).ok()
    }

    fn cleanup_results(&self) -> Vec<CleanupOutcome> {
        let Some(state) = self.state.as_deref() else {
            return Vec::new();
        };
        cleanup_results(state)
            .unwrap_or_default()
            .into_iter()
            .filter_map(outcome)
            .collect()
    }
}

fn outcome(result: CleanupResult) -> Option<CleanupOutcome> {
    Some(CleanupOutcome {
        branch: result.request.branch.clone(),
        request: serde_json::to_value(&result.request).ok()?,
        message: result.message,
        finished: result.finished,
    })
}

#[cfg(test)]
mod tests {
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
}
