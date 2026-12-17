use super::{AppState, Arc, Handle, Path};
use bruhs_peel::panel::{Backend, Entry, Page, Read, Snapshot, Task};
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

impl Backend for Tools {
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
        let root = project_root(root)?;
        match request {
            Read::Folder(path) => {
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
                let actual = project_file(root, &path)?;
                let file = bruhs_core::open_for_viewer(
                    actual.to_str().ok_or("Invalid file name")?,
                    Some(root),
                )
                .map_err(|e| e.message().to_owned())?;
                let mut notes = Vec::new();
                if matches!(file.kind, bruhs_models::logic::attachments::FileKind::Html) {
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
            Read::Diff { hide_whitespace } => {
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
        let app = self.1.clone();
        let mut changes = app.registry().watch_changes();
        Box::pin(async move {
            let current = *changes.borrow_and_update();
            if after == Some(current) {
                let _ = changes.changed().await;
            }
            let version = *changes.borrow_and_update();
            let tasks = app
                .registry()
                .get_all()
                .into_iter()
                .map(|task| {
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
                })
                .collect();
            Snapshot { version, tasks }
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
