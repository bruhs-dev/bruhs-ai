use super::super::{Workspace, VERSION};
use super::{diff, view};
use crate::snapshot::StoredMessage;
use bruhs_models::logic::desktop_store::{
    self as shared, keys, MigratedCheckpoint, Object, ObjectEdit, StoreError, ThreadUpsert,
};
use bruhs_os::state_file::{self, commit_patch, CommitOptions, SaveError, StateLock};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::Path,
};

#[derive(Debug, Default)]
pub(super) struct Report {
    pub(super) merged: Vec<String>,
    pub(super) skipped: Vec<(String, String)>,
    pub(super) duplicates: usize,
}

impl Report {
    pub(super) fn log(&self) {
        for (file, reason) in &self.skipped {
            eprintln!(
                "Could not fold the Peel checkpoint {file} into the desktop workspace: {reason}"
            );
        }
    }
}

struct Checkpoint {
    file: String,
    sha256: String,
    workspace: Workspace,
    _lease: StateLock,
}

fn read(directory: &Path, report: &mut Report) -> Vec<Checkpoint> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_file()))
        .collect();
    paths.sort();
    let mut found = Vec::new();
    for path in paths {
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lease = match state_file::acquire_lock(&path.with_extension("window")) {
            Ok(lease) => lease,
            Err(SaveError::Busy) => {
                report
                    .skipped
                    .push((file, "an older Peel window still has it open".into()));
                continue;
            }
            Err(error) => {
                report.skipped.push((file, error.to_string()));
                continue;
            }
        };
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                report.skipped.push((file, error.to_string()));
                continue;
            }
        };
        match serde_json::from_slice::<Workspace>(&bytes) {
            Ok(workspace) if workspace.peel_chat_version == VERSION => found.push(Checkpoint {
                file,
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                workspace,
                _lease: lease,
            }),
            Ok(_) => report
                .skipped
                .push((file, "it was saved by a newer version".into())),
            Err(error) => report.skipped.push((file, error.to_string())),
        }
    }
    found
}

pub(super) fn run(path: &Path, directory: &Path) -> Report {
    let mut report = Report::default();
    let checkpoints = read(directory, &mut report);
    if checkpoints.is_empty() {
        return report;
    }
    let options = CommitOptions {
        missing: shared::EMPTY_STORE,
        ..CommitOptions::default()
    };
    let mut outcome = Report::default();
    let result = commit_patch(path, &options, |bytes| {
        outcome = Report::default();
        let mut doc = std::str::from_utf8(bytes)
            .map_err(|_| SaveError::from("The saved workspace is not UTF-8."))?
            .to_owned();
        let done = shared::migrated(&doc).map_err(store_error)?;
        for checkpoint in &checkpoints {
            let marker = MigratedCheckpoint {
                file: checkpoint.file.clone(),
                sha256: checkpoint.sha256.clone(),
            };
            if done.contains(&marker) {
                continue;
            }
            doc = fold(&doc, &checkpoint.workspace, &mut outcome).map_err(store_error)?;
            doc = shared::mark_migrated(&doc, &marker).map_err(store_error)?;
            outcome.merged.push(checkpoint.file.clone());
        }
        Ok(doc.into_bytes())
    });
    match result {
        Ok(_) => {
            report.merged = outcome.merged;
            report.duplicates = outcome.duplicates;
        }
        Err(error) => {
            for checkpoint in checkpoints {
                report.skipped.push((checkpoint.file, error.to_string()));
            }
        }
    }
    report
}

fn store_error(error: StoreError) -> SaveError {
    SaveError::Io(error.to_string())
}

#[derive(Deserialize)]
struct Desktop {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    updated_at_ms: Option<i64>,
    #[serde(default)]
    messages: Vec<StoredMessage>,
}

fn text(messages: impl IntoIterator<Item = StoredMessage>) -> Vec<String> {
    messages
        .into_iter()
        .map(|m| {
            view::message(&m.transcript_only())
                .ok()
                .map(content)
                .unwrap_or_default()
        })
        .collect()
}

fn content(fields: serde_json::Map<String, Value>) -> String {
    fields
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn fold(doc: &str, workspace: &Workspace, report: &mut Report) -> Result<String, StoreError> {
    let records = shared::threads(doc)?;
    let present: HashSet<String> = records.iter().map(|r| r.id.clone()).collect();
    let desktop: Vec<(Desktop, Vec<String>)> = records
        .iter()
        .filter_map(|record| serde_json::from_str::<Desktop>(record.thread.get()).ok())
        .map(|mut thread| {
            let words = text(std::mem::take(&mut thread.messages));
            (thread, words)
        })
        .collect();
    let archived: HashMap<&str, _> = workspace
        .peel_archive
        .iter()
        .map(|entry| (entry.id.as_str(), entry.archived_at))
        .collect();
    let mut upserts = Vec::new();
    let mut added = BTreeSet::new();
    for chat in &workspace.threads {
        if present.contains(&chat.id) || added.contains(&chat.id) {
            continue;
        }
        let mut derived = None;
        if chat.desktop_history {
            let words: Vec<String> = chat
                .messages
                .iter()
                .map(|m| view::message(m).map(content).unwrap_or_default())
                .collect();
            let local = chat.messages.iter().all(|m| {
                view::message(m).is_ok_and(|fields| {
                    fields
                        .get(keys::PEEL)
                        .is_some_and(|p| p["local_only"] == true)
                })
            });
            let source = desktop.iter().find(|(thread, original)| {
                thread.title == chat.title && words.starts_with(original)
            });
            if let Some((thread, original)) = source {
                if local
                    && words.len() == original.len()
                    && thread.updated_at_ms == Some(chat.updated_at_ms)
                {
                    report.duplicates += 1;
                    continue;
                }
                derived = Some(thread.id.clone());
            }
        }
        let mut thread = view::thread(workspace, chat, archived.get(chat.id.as_str()).copied())
            .map_err(StoreError::from)?;
        if let (Some(source), Some(Value::Object(peel))) =
            (derived, thread.fields.get_mut(keys::PEEL))
        {
            peel.insert(keys::thread::DERIVED_FROM.into(), Value::String(source));
        }
        upserts.push(ThreadUpsert {
            id: chat.id.clone(),
            edit: diff::created(&thread)?,
            insert: shared::Insert::Back,
        });
        added.insert(chat.id.clone());
    }
    let mut doc = if upserts.is_empty() {
        doc.to_owned()
    } else {
        shared::upsert_threads(doc, &upserts)?
    };
    for entry in &workspace.peel_archive {
        if !added.contains(&entry.id) {
            continue;
        }
        let draft = workspace
            .threads
            .iter()
            .find(|chat| chat.id == entry.id)
            .map(|chat| chat.peel_draft.as_str())
            .unwrap_or_default();
        let mut edit = ObjectEdit::new();
        edit.merge(keys::PEEL).remove(keys::thread::DRAFT);
        doc = shared::archive_thread(&doc, &entry.id, entry.archived_at, draft, &edit)?;
    }
    root(&doc, workspace, &added, &present)
}

fn root(
    doc: &str,
    workspace: &Workspace,
    added: &BTreeSet<String>,
    present: &HashSet<String>,
) -> Result<String, StoreError> {
    let object = Object::parse(doc)?;
    let mut edit = ObjectEdit::new();
    let origins: Vec<(&String, &String)> = workspace
        .thread_origins
        .iter()
        .map(|(id, super::super::Origin::SideChat(parent))| (id, parent))
        .filter(|(id, parent)| {
            added.contains(*id) && (added.contains(*parent) || present.contains(*parent))
        })
        .collect();
    if !origins.is_empty() {
        let merge = edit.merge("thread_origins");
        for (id, parent) in origins {
            merge.set_value(id, &serde_json::json!({ "side_chat": parent }))?;
        }
    }
    let blob = object
        .get(keys::PEEL)
        .filter(|value| value.get() != "null")
        .map(Object::of)
        .transpose()?;
    let missing = |name: &str| {
        blob.as_ref()
            .and_then(|blob| blob.get(name))
            .is_none_or(|value| value.get() == "null")
    };
    let mut peel = ObjectEdit::new();
    if missing(keys::root::SHORTCUTS) && workspace.peel_shortcuts.is_some() {
        peel.set_value(keys::root::SHORTCUTS, &workspace.peel_shortcuts)?;
    }
    if missing(keys::root::VOICE) && workspace.peel_voice.is_some() {
        peel.set_value(keys::root::VOICE, &workspace.peel_voice)?;
    }
    if missing(keys::root::CODE) && workspace.peel_code.is_some() {
        peel.set_value(keys::root::CODE, &workspace.peel_code)?;
    }
    if missing(keys::root::ACCESS) && !workspace.peel_access.is_default() {
        peel.set_value(keys::root::ACCESS, &workspace.peel_access)?;
    }
    let linked: Vec<&String> = workspace
        .task_linked
        .iter()
        .filter(|id| added.contains(*id))
        .collect();
    if !linked.is_empty() {
        let mut all: BTreeSet<String> = blob
            .as_ref()
            .and_then(|blob| blob.get(keys::root::TASK_LINKED))
            .and_then(|value| serde_json::from_str(value.get()).ok())
            .unwrap_or_default();
        all.extend(linked.into_iter().cloned());
        peel.set_value(keys::root::TASK_LINKED, &all)?;
    }
    if !peel.is_empty() {
        *edit.merge(keys::PEEL) = peel;
    }
    if edit.is_empty() {
        return Ok(doc.to_owned());
    }
    shared::edit_root(doc, &edit)
}

#[cfg(test)]
mod tests;
