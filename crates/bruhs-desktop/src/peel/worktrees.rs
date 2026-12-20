use bruhs_core::{
    text_generators,
    worktrees::retention::{cleanup_results, CleanupResult, DeletedCheckout},
};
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
    generator_active: impl FnOnce(&str) -> Result<bool, String>,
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
        .or(saved.text_generation_model.as_deref())
        .filter(|model| {
            naming.mode == Mode::ThreadId
                || text_generators::split_selection(model).is_none()
                || !matches!(generator_active(model), Ok(false))
        });
    let model = match selected {
        None | Some("automatic") => {
            default_suggestion_model(AgentProvider::for_model(thread_model)).to_owned()
        }
        Some(model) => model.to_owned(),
    };
    (prefs, naming, model)
}

impl Host {
    fn resolve(&self, request: &WorktreeRequest) -> (WorktreePreferences, Naming, String) {
        let saved = self
            .state
            .as_deref()
            .and_then(|path| std::fs::read(path).ok());
        resolve(
            saved.as_deref(),
            &request.project,
            request.prefs,
            request.naming.clone(),
            &request.model,
            |model| self.runtime.block_on(text_generators::active(model)),
        )
    }
}

pub(super) struct Scratch(pub(super) Handle);

impl bruhs_peel::chat::ScratchHost for Scratch {
    fn cleanup(
        &self,
        request: &bruhs_models::coordination::worktree::ScratchCleanup,
    ) -> Option<Result<(), String>> {
        let client = super::server_client::ServerClient::workbench_client();
        match self.0.block_on(client.clean_deleted_scratch(request)) {
            Ok(()) => Some(Ok(())),
            Err(error) => error.conflict_message().map(Err),
        }
    }

    fn managed(&self, path: &Path) -> bool {
        bruhs_core::worktrees::scratch::is_managed_path(path)
    }

    fn create(&self, id: &str) -> Result<PathBuf, String> {
        bruhs_core::worktrees::scratch::create(id).map_err(|error| error.to_string())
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
        let (prefs, naming, model) = self.resolve(request);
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
#[path = "worktrees/tests.rs"]
mod tests;
