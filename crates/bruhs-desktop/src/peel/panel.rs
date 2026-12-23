#[path = "panel/api.rs"]
mod api;
#[path = "panel/database.rs"]
mod database;
#[cfg(all(test, target_os = "macos"))]
#[path = "panel/reader_tests.rs"]
mod reader_tests;
use super::{AppState, Arc, Handle, Path};
use bruhs_peel::panel::{Backend, Entry, Image, Page, Read, Snapshot, Task};
use std::{future::Future, pin::Pin};

pub(super) struct Tools(pub Handle, pub Arc<AppState>);

fn project_root(root: &str) -> Result<&Path, String> {
    let root = Path::new(root);
    if !root.canonicalize().is_ok_and(|p| p == root && p.is_dir()) {
        return Err("Project folder changed or is unavailable. Choose the folder again.".into());
    }
    Ok(root)
}

fn project_file(root: &Path, path: &str) -> Result<std::path::PathBuf, String> {
    if !Path::new(path).components().all(|part| {
        matches!(
            part,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    }) {
        return Err("Invalid project file path.".into());
    }
    let actual = root.join(path).canonicalize().map_err(|e| e.to_string())?;
    if !actual.starts_with(root) {
        return Err("This file is outside the project.".into());
    }
    if !actual.is_file() || actual.to_str().is_none() {
        return Err("Invalid project file.".into());
    }
    Ok(actual)
}

fn preview(actual: &Path) -> Result<Page, String> {
    use bruhs_models::logic::attachments::FileKind;
    let path = actual
        .to_str()
        .filter(|path| path.trim() == *path)
        .ok_or("Invalid file name.")?;
    let file = bruhs_core::open_for_viewer(path, None).map_err(|e| e.message().to_owned())?;
    if Path::new(&file.path) != actual {
        return Err("The file moved. Open it again.".into());
    }
    if file.kind == FileKind::Image {
        let bytes = file.bytes.ok_or("Image data is unavailable.")?;
        let (image, _) = bruhs_models::whiteboard::AssetPayload::from_bytes(&bytes)
            .map_err(|error| error.to_string())?;
        return Ok(Page::Image(Image {
            bytes: bytes.into(),
            width: image.width,
            height: image.height,
        }));
    }
    #[cfg(target_os = "macos")]
    if file.text.is_none() {
        return Ok(Page::FilePath(file.path));
    }
    let mut notes = Vec::new();
    if file.kind == FileKind::Html {
        notes.push("Scripts and neighboring files are not loaded.");
    }
    if file.truncated {
        notes.push("This preview shows the first 256 KiB.");
    }
    Ok(Page::Source {
        body: file.text.unwrap_or(file.path),
        note: notes.join(" "),
    })
}

async fn mention_files(root: &str, query: &str) -> Result<Vec<Entry>, String> {
    let root = project_root(root)?;
    match bruhs_core::files::search(root, query).await {
        Ok(files) => Ok(files
            .into_iter()
            .map(|file| Entry {
                name: file.name,
                path: file.path,
                directory: file.is_directory,
            })
            .collect()),
        Err(bruhs_core::files::FileSearchError::NotARepository(_)) => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

fn review(pull: bruhs_core::PullRef) -> bruhs_peel::chat::PullRequest {
    bruhs_peel::chat::PullRequest {
        number: pull.number,
        title: pull.title,
        url: pull.url,
        state: pull.state,
    }
}

impl Tools {
    fn task_updates(
        &self,
        after: Option<u64>,
    ) -> impl Future<Output = (u64, Vec<bruhs_core::BackgroundTask>)> + 'static {
        let app = self.1.clone();
        let mut changes = app.registry().watch_changes();
        async move {
            let current = *changes.borrow_and_update();
            if after == Some(current) {
                let _ = changes.changed().await;
            }
            let version = *changes.borrow_and_update();
            (version, app.registry().get_all())
        }
    }
}

fn panel_task(task: bruhs_core::BackgroundTask) -> Task {
    let running = task.status == bruhs_core::TaskStatus::Running;
    let status = if running {
        "Running"
    } else if task.status.succeeded(task.exit_code) {
        "Done"
    } else if task.status == bruhs_core::TaskStatus::Killed {
        "Stopped"
    } else {
        "Failed"
    };
    Task {
        id: task.id,
        label: task.label,
        running,
        log: task.log_tail,
        status: format!("{} · {status}", task.kind.badge_label()),
    }
}

#[cfg(target_os = "macos")]
fn listing(version: u64, tasks: Vec<bruhs_core::BackgroundTask>) -> bruhs_peel::panel::TaskListing {
    use bruhs_desktop::background_tasks::{subtitle, timestamp_ms};
    use bruhs_peel::panel::{TaskDetails, TaskListing};
    let details = tasks
        .iter()
        .map(|task| {
            (
                task.id.clone(),
                TaskDetails {
                    timestamp: timestamp_ms(task)
                        .and_then(|ms| bruhs_models::EpochMs::new(ms).ok()),
                    subtitle: subtitle(task),
                },
            )
        })
        .collect();
    let tasks = tasks.into_iter().map(panel_task).collect();
    TaskListing {
        snapshot: Snapshot { version, tasks },
        details,
    }
}

impl Backend for Tools {
    fn supports_api(&self) -> bool {
        true
    }
    fn api(
        &self,
        project: &str,
        request: bruhs_peel::panel::api::Command,
    ) -> Result<bruhs_peel::panel::api::Reply, String> {
        api::run(self, project, request)
    }
    fn supports_databases(&self) -> bool {
        true
    }
    fn database(
        &self,
        project: &str,
        request: bruhs_peel::panel::database::Command,
    ) -> Result<bruhs_peel::panel::database::Reply, String> {
        database::run(self, project, request)
    }
    fn project_icon(&self, root: &str) -> Option<Vec<u8>> {
        bruhs_core::files::project_icon_png(project_root(root).ok()?)
    }

    fn repository(&self, root: &str) -> Option<bruhs_peel::panel::Repository> {
        let path = project_root(root).ok()?;
        let identity = self.0.block_on(bruhs_core::git::project_identity(path))?;
        Some(bruhs_peel::panel::Repository {
            repository: identity.repository,
            relative_path: identity.relative_path,
            label: identity.label,
        })
    }

    fn branch_pull(
        &self,
        root: &str,
        branch: &str,
    ) -> Result<Option<bruhs_peel::chat::PullRequest>, String> {
        let dir = project_root(root)?;
        let lookup = self
            .0
            .block_on(bruhs_core::pulls::pull_for_branch(dir, branch));
        if let Some(error) = lookup.error {
            return Err(error);
        }
        if !lookup.signed_in {
            return Err("GitHub is signed out.".into());
        }
        Ok(lookup.pull.map(review))
    }

    fn mentions(&self, root: &str, query: &str) -> Result<Vec<Entry>, String> {
        self.0.block_on(mention_files(root, query))
    }

    fn preview_servers(&self) -> Vec<bruhs_peel::panel::Server> {
        self.0
            .block_on(bruhs_core::preview::scan_local_servers(&[]))
            .into_iter()
            .map(|server| bruhs_peel::panel::Server {
                port: server.port,
                command: server.command,
                pid: server.pid,
            })
            .collect()
    }

    fn open_mail(&self, url: &str) -> Result<(), String> {
        let link = reqwest::Url::parse(url).map_err(|_| "Invalid mail address.")?;
        if link.scheme() != "mailto"
            || link.path().is_empty()
            || !link.cannot_be_a_base()
            || url.chars().any(char::is_control)
        {
            return Err("Invalid mail address.".into());
        }
        self.0
            .block_on(super::open_browser(link.as_str()))
            .then_some(())
            .ok_or_else(|| "Could not open the mail application.".into())
    }

    fn view_pull(
        &self,
        target: &bruhs_peel::panel::PullTarget,
    ) -> Result<bruhs_peel::chat::PullRequest, String> {
        let pull = self.0.block_on(bruhs_core::pulls::view_pull(
            Path::new("."),
            target.address(),
        ))?;
        Ok(review(pull))
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        let link = super::about::web_link(url).ok_or("Invalid preview address.")?;
        self.0
            .block_on(super::open_browser(&link))
            .then_some(())
            .ok_or_else(|| "Could not open the browser.".into())
    }

    fn editors(&self) -> Vec<&'static bruhs_models::logic::editor::EditorDefinition> {
        crate::editors::installed()
    }

    fn open_folder(&self, root: &str, id: &str) -> Result<&'static str, String> {
        crate::editors::open(id, project_root(root)?, None)
            .map(|editor| editor.label)
            .map_err(|e| e.to_string())
    }

    fn supports_system_terminal(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn open_system_terminal(&self, root: Option<&str>) -> Result<(), String> {
        let home;
        let path = if let Some(root) = root {
            project_root(root)?
        } else {
            home = bruhs_os::home_dir().ok_or("Home directory unavailable.")?;
            &home
        };
        bruhs_core::editor::open_system_terminal(path).map_err(|e| e.to_string())
    }

    fn open_editor(
        &self,
        root: &str,
        path: &str,
        line: Option<u32>,
        id: &str,
    ) -> Result<&'static str, String> {
        let file = project_file(project_root(root)?, path)?;
        crate::editors::open(id, &file, line)
            .map(|editor| editor.label)
            .map_err(|e| e.to_string())
    }

    fn read(&self, root: &str, request: Read) -> Result<Page, String> {
        match request {
            Read::Folder(path) => {
                let root = project_root(root)?;
                let entries = self
                    .0
                    .block_on(bruhs_core::files::list_children(root, &path))
                    .map_err(|e| e.to_string())?;
                Ok(Page::Folder(
                    entries
                        .into_iter()
                        .map(|entry| Entry {
                            name: entry.name.trim_end_matches('/').to_owned(),
                            path: entry
                                .path
                                .trim_end_matches('/')
                                .replace(std::path::MAIN_SEPARATOR, "/"),
                            directory: entry.is_directory,
                        })
                        .collect(),
                ))
            }
            Read::File(path) => {
                let actual = project_file(project_root(root)?, &path)?;
                preview(&actual)
            }
            Read::Upload(path) => {
                let actual = Path::new(&path);
                if !actual.is_absolute()
                    || !bruhs_core::is_upload_path(&path)
                    || !actual.canonicalize().is_ok_and(|p| p == actual)
                {
                    return Err("This attachment is missing or outside Bruhs storage.".into());
                }
                preview(actual)
            }
            Read::Diff { hide_whitespace } => {
                let root = project_root(root)?;
                use bruhs_core::git;
                self.0.block_on(async {
                    let status = git::status(root).await.map_err(|e| e.to_string())?;
                    let diff = git::diff_with_whitespace(root, hide_whitespace)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(Page::Diff {
                        files: status.dirty.len(),
                        body: diff.diff,
                        truncated: diff.truncated,
                    })
                })
            }
        }
    }

    fn tasks(&self, after: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        let pending = self.task_updates(after);
        Box::pin(async move {
            let (version, tasks) = pending.await;
            Snapshot {
                version,
                tasks: tasks.into_iter().map(panel_task).collect(),
            }
        })
    }
    #[cfg(target_os = "macos")]
    fn task_listing(
        &self,
        after: Option<u64>,
    ) -> Pin<Box<dyn Future<Output = bruhs_peel::panel::TaskListing>>> {
        let pending = self.task_updates(after);
        Box::pin(async move {
            let (version, tasks) = pending.await;
            listing(version, tasks)
        })
    }
    fn stop(&self, id: &str) -> Result<(), String> {
        self.1
            .registry()
            .stop_task(id)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn dismiss(&self, id: &str) -> Result<(), String> {
        self.1.registry().remove(id).map_err(|e| e.to_string())
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "panel/task_tests.rs"]
mod task_tests;

#[cfg(test)]
mod tests {
    use super::mention_files;
    use std::{fs, process::Command};

    #[tokio::test]
    async fn peel_mention_search_respects_git_tracking_and_the_project_root() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap().join("project");
        let root = project.to_str().unwrap();
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/fruit.rs"), "").unwrap();
        fs::write(project.join("src/fruit-local.rs"), "").unwrap();
        fs::write(dir.path().join("fruit-private.rs"), "").unwrap();
        let git = |args: &[&str]| {
            let mut command = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_") {
                    command.env_remove(key);
                }
            }
            let result = command
                .current_dir(&project)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", dir.path().join("empty-config"))
                .args(args)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        };
        git(&["init", "--quiet", "--template="]);
        git(&["add", "--", "src/fruit.rs"]);
        let files = mention_files(root, "FRUIT").await.unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "src/fruit.rs");
        assert!(!files[0].directory);
        let folder = mention_files(root, "src").await.unwrap();
        assert!(folder
            .iter()
            .any(|item| item.directory && item.path == "src/"));
        let listed = mention_files(root, "src/fruit").await.unwrap();
        assert_eq!(listed.len(), 2);
        assert!(mention_files(root, "../fruit").await.unwrap().is_empty());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), project.join("outside")).unwrap();
            assert!(mention_files(root, "outside/fruit")
                .await
                .unwrap()
                .is_empty());
        }
        fs::rename(&project, project.with_file_name("moved")).unwrap();
        assert!(mention_files(root, "fruit").await.is_err());
    }
}
