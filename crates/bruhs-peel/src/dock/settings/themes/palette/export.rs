use super::*;
use std::path::{Path, PathBuf};
use theme::Theme;

#[derive(Clone)]
pub(crate) enum Export {
    Start(u64),
    Picked(u64, Result<Vec<PathBuf>, ()>),
    Done(u64, Result<(), String>),
}

#[derive(Default, PartialEq, Eq)]
pub(super) enum Progress {
    #[default]
    Idle,
    Picking(u64),
    Saving(u64),
    Saved,
}

impl Progress {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Picking(_) | Self::Saving(_))
    }
}

fn save(path: &Path, json: &str) -> Result<(), String> {
    let fail = "Could not export this theme. Choose a writable folder and try again.";
    let replace = match path.symlink_metadata() {
        Ok(info) if info.is_file() => true,
        Ok(_) => return Err("Choose a regular file for the exported theme.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err(fail.into()),
    };
    crate::workspace_copy::install(path, json.as_bytes(), !replace).map_err(|_| fail.into())
}

fn export(event: Export) -> Action {
    send(Event::Export(event))
}

impl Editor {
    pub(super) fn export_event(
        &mut self,
        event: Export,
        choices: &Choices,
        cx: &mut Context<Action>,
    ) {
        let Page::Detail {
            file,
            builtin: false,
            confirm: false,
        } = &self.page
        else {
            return;
        };
        let result = match event {
            Export::Start(revision) if revision == self.nonce && !self.export.busy() => {
                let id = nonce();
                if cx.save_file(format!("{}.json", file.id), move |paths| {
                    export(Export::Picked(id, paths.map_err(|_| ())))
                }) {
                    self.error = None;
                    self.export = Progress::Picking(id);
                    return;
                }
                Err("The save dialog could not be opened.".to_owned())
            }
            Export::Picked(id, paths) if self.export == Progress::Picking(id) => {
                self.export = Progress::Idle;
                match paths {
                    Ok(paths) if paths.is_empty() => {
                        cx.focus("theme-export");
                        return;
                    }
                    Ok(paths) if paths.len() == 1 => prepare(file, choices).and_then(|json| {
                        if cx.submit("theme-export-write", move || {
                            export(Export::Done(id, save(&paths[0], &json)))
                        }) {
                            self.export = Progress::Saving(id);
                            Ok(())
                        } else {
                            Err("A theme is still being exported. Try again.".into())
                        }
                    }),
                    _ => Err("Choose a single file to export this theme.".into()),
                }
            }
            Export::Done(id, result) if self.export == Progress::Saving(id) => {
                self.export = Progress::Idle;
                result
            }
            _ => return,
        };
        if self.export.busy() && result.is_ok() {
            return;
        }
        match result {
            Ok(()) => {
                self.export = Progress::Saved;
                cx.announce("Theme exported.");
            }
            Err(message) => {
                self.export = Progress::Idle;
                cx.announce(&message);
                self.error = Some(message);
            }
        }
        cx.focus("theme-export");
    }
}

fn prepare(file: &Theme, choices: &Choices) -> Result<String, String> {
    if !choices.installed().contains(file) {
        return Err("This theme has changed. Open the library again.".into());
    }
    let mut json = file.json();
    if json.len() > import::MAX_BYTES {
        json = serde_json::to_string(file).map_err(|_| "Could not encode this theme.")?;
    }
    if json.is_empty() || json.len() > import::MAX_BYTES {
        return Err("The exported theme would exceed the 256 KiB limit.".into());
    }
    Ok(json)
}

#[cfg(test)]
mod tests;
