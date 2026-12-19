use bruhs_models::agent::AgentProvider;
use bruhs_peel::chat::{ComposerHints, GitHost, GitSummary, PullRequest, PullRequests, Skill};
use std::path::Path;
use tokio::runtime::Handle;

pub(super) struct Host {
    pub(super) runtime: Handle,
}

impl GitHost for Host {
    fn summary(&self, dir: &Path) -> GitSummary {
        let (branches, status) = self.runtime.block_on(async {
            tokio::join!(bruhs_core::git::branches(dir), bruhs_core::git::status(dir))
        });
        let (current, branches) = match branches {
            Ok(branches) => (branches.current, branches.branches),
            Err(error) => {
                tracing::debug!("no branches for {}: {error}", dir.display());
                (None, Vec::new())
            }
        };
        let dirty = match status {
            Ok(status) => status.dirty.len(),
            Err(error) => {
                tracing::debug!("no git status for {}: {error}", dir.display());
                0
            }
        };
        GitSummary {
            current,
            branches,
            dirty,
        }
    }

    fn switch_branch(&self, dir: &Path, branch: &str) -> Result<(), String> {
        self.runtime
            .block_on(bruhs_core::git::checkout(dir, branch))
            .map_err(|error| {
                tracing::warn!("switching to branch {branch:?} failed: {error}");
                error.to_string()
            })
    }
}

impl ComposerHints for Host {
    fn pull_requests(&self, project: &Path, query: &str) -> PullRequests {
        let list = self
            .runtime
            .block_on(bruhs_core::list_pulls(project, query));
        PullRequests {
            pulls: list
                .pulls
                .into_iter()
                .map(|pull| PullRequest {
                    number: pull.number,
                    title: pull.title,
                    url: pull.url,
                    state: pull.state,
                })
                .collect(),
            error: list.error,
        }
    }

    fn skills(&self, model: &str, project: Option<&Path>, query: &str) -> Vec<Skill> {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        bruhs_core::list_skills(
            AgentProvider::for_model(model),
            home.as_deref(),
            project,
            query,
        )
        .into_iter()
        .map(|skill| Skill {
            name: skill.name,
            description: skill.description,
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                command.env_remove(key);
            }
        }
        let result = command
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", dir.join(".empty-config"))
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }

    #[test]
    fn the_branch_chip_reads_branches_and_dirty_files_and_switches_safely() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "--quiet", "--template=", "-b", "main"]);
        git(repo, &["config", "user.email", "test@example.test"]);
        git(repo, &["config", "user.name", "Test"]);
        std::fs::write(repo.join("a.txt"), "a").unwrap();
        git(repo, &["add", "a.txt"]);
        git(repo, &["commit", "--quiet", "-m", "first"]);
        git(repo, &["branch", "release"]);
        std::fs::write(repo.join("b.txt"), "b").unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let host = Host {
            runtime: runtime.handle().clone(),
        };
        let summary = host.summary(repo);
        assert_eq!(summary.current.as_deref(), Some("main"));
        assert!(summary.branches.contains(&"release".to_owned()));
        assert!(summary.dirty >= 1, "{summary:?}");
        host.switch_branch(repo, "release").unwrap();
        assert_eq!(host.summary(repo).current.as_deref(), Some("release"));
        assert!(host.switch_branch(repo, "--orphan").is_err());
        assert!(host.switch_branch(repo, "missing").is_err());
        let outside = bruhs_os::temp::tempdir().unwrap();
        assert_eq!(host.summary(outside.path()), GitSummary::default());
    }
}
