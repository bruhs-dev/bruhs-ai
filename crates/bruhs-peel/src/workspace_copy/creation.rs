use super::{apply_edits, replace_field};
use crate::{projects::Project, Action, EpochMs, Sidebar};
use bruhs_models::agent::PermissionMode;
use peel::Context;
use serde::Deserialize;
use serde_json::value::{to_raw_value, RawValue};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub(super) struct Creation {
    id: String,
    title: String,
    project: Option<Project>,
    model_id: String,
    permissions: PermissionMode,
    scoped: bool,
    updated_at_ms: EpochMs,
    parent: Option<Parent>,
}

struct Parent {
    id: String,
    title: String,
    inherit_placement: bool,
}

impl Sidebar {
    pub(crate) fn save_new_thread(&mut self, id: &str, cx: &mut Context<Action>) {
        let Some(writer) = &mut self.workspace_copy else {
            return;
        };
        let current = &self.threads[id];
        let parent = current.parent.as_ref();
        for id in parent.map(String::as_str).into_iter().chain([id]) {
            let thread = &self.threads[id];
            if writer.contains(thread.key) {
                continue;
            }
            let inherit_placement = thread.parent.as_ref().is_some_and(|parent| {
                !writer
                    .pending
                    .as_ref()
                    .is_some_and(|changes| changes.reassigned.contains_key(parent))
            });
            let project = thread.project.map(|i| self.projects[i].clone());
            let scoped = project_path(project.as_ref())
                .and_then(|path| writer.metadata.scoped.get(path))
                .copied();
            writer.created.insert(thread.key);
            writer.pending.get_or_insert_default().created.push((
                writer.generation + 1,
                Arc::new(Creation {
                    id: id.to_owned(),
                    title: thread.title.clone(),
                    project,
                    permissions: scoped.unwrap_or(writer.metadata.permissions),
                    scoped: scoped.is_some(),
                    model_id: thread.model.id.clone(),
                    updated_at_ms: EpochMs::saturating_from_i64(thread.updated_at_ms),
                    parent: thread.parent.as_ref().map(|id| Parent {
                        id: id.clone(),
                        title: self.threads[id].title.clone(),
                        inherit_placement,
                    }),
                }),
            ));
        }
        writer.schedule(cx);
    }
}

#[derive(Deserialize)]
struct Placement<'a> {
    #[serde(borrow)]
    import_context: Option<&'a RawValue>,
    worktree_path: Option<&'a RawValue>,
    branch: Option<&'a RawValue>,
}

fn index_parents<'id, 'data>(
    parents: &mut HashMap<&'id str, &'data RawValue>,
    needed: &mut HashSet<&'id str>,
    threads: impl Iterator<Item = &'data RawValue>,
) -> serde_json::Result<()> {
    #[derive(Deserialize)]
    struct Identity<'a> {
        #[serde(borrow)]
        id: std::borrow::Cow<'a, str>,
    }

    for thread in threads {
        let entry: Identity<'_> = serde_json::from_str(thread.get())?;
        if let Some(id) = needed.take(entry.id.as_ref()) {
            parents.insert(id, thread);
            if needed.is_empty() {
                break;
            }
        }
    }
    Ok(())
}

pub(super) fn append(
    bytes: &[u8],
    additions: &[(u64, Arc<Creation>)],
) -> serde_json::Result<Vec<u8>> {
    let fields: HashMap<String, &RawValue> = serde_json::from_slice(bytes)?;
    let original: Vec<&RawValue> = serde_json::from_str(fields["threads"].get())?;
    let mut records: Vec<Box<RawValue>> = Vec::with_capacity(additions.len());
    let mut fresh = HashMap::<&str, usize>::new();
    let mut needed: HashSet<&str> = additions
        .iter()
        .filter_map(|(_, t)| t.parent.as_ref().map(|p| p.id.as_str()))
        .collect();
    let linked = !needed.is_empty();
    for (_, t) in additions {
        needed.remove(t.id.as_str());
    }
    let mut parents = HashMap::with_capacity(needed.len());
    if !needed.is_empty() {
        index_parents(&mut parents, &mut needed, original.iter().copied())?;
    }
    if !needed.is_empty() {
        if let Some(archive) = fields.get("archived_threads") {
            let rows: Vec<super::StoredArchive<'_>> = serde_json::from_str(archive.get())?;
            index_parents(
                &mut parents,
                &mut needed,
                rows.into_iter().map(|row| row.thread),
            )?;
        }
    }
    let mut origins: HashMap<String, Box<RawValue>> = if linked {
        fields
            .get("thread_origins")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or_default()
    } else {
        HashMap::new()
    };
    for (_, t) in additions {
        let path = project_path(t.project.as_ref());
        let mut record = HashMap::from([
            ("id", to_raw_value(&t.id)?),
            ("title", to_raw_value(&t.title)?),
            (
                "project_name",
                to_raw_value(t.project.as_ref().map_or("", |p| p.name.as_str()))?,
            ),
            ("project_path", to_raw_value(&path)?),
            ("model_id", to_raw_value(&t.model_id)?),
            ("permission_mode", to_raw_value(&t.permissions)?),
            ("messages", to_raw_value(&[(); 0])?),
            ("updated_at_ms", to_raw_value(&t.updated_at_ms)?),
        ]);
        if t.scoped {
            record.insert("project_permission_override", to_raw_value(&true)?);
        }
        if let Some(parent) = &t.parent {
            let parent_raw = fresh
                .get(parent.id.as_str())
                .map(|&index| records[index].as_ref())
                .or_else(|| parents.get(parent.id.as_str()).copied())
                .ok_or_else(|| {
                    <serde_json::Error as serde::de::Error>::custom("Missing parent of side chat")
                })?;
            let source: Placement<'_> = serde_json::from_str(parent_raw.get())?;
            origins.insert(
                t.id.clone(),
                to_raw_value(&HashMap::from([("side_chat", &parent.id)]))?,
            );
            record.insert("run_locked", to_raw_value(&true)?);
            for (name, raw) in [
                (
                    "worktree_path",
                    source.worktree_path.filter(|_| parent.inherit_placement),
                ),
                ("branch", source.branch.filter(|_| parent.inherit_placement)),
                ("import_context", source.import_context),
            ] {
                if let Some(raw) = raw {
                    record.insert(name, raw.to_owned());
                }
            }
            if let Some(context) = crate::snapshot::saved_context(parent_raw, &parent.title)? {
                record.insert("import_context", to_raw_value(&context)?);
            }
        }
        fresh.insert(&t.id, records.len());
        records.push(to_raw_value(&record)?);
    }
    let mut threads = original;
    threads.extend(records.iter().map(Box::as_ref));
    let mut edits = Vec::new();
    replace_field(
        &mut edits,
        bytes,
        &fields,
        "threads",
        serde_json::to_vec(&threads)?,
    );
    replace_field(
        &mut edits,
        bytes,
        &fields,
        "active_thread_id",
        serde_json::to_vec(&additions.last().expect("new thread").1.id)?,
    );
    if linked {
        replace_field(
            &mut edits,
            bytes,
            &fields,
            "thread_origins",
            serde_json::to_vec(&origins)?,
        );
    }
    Ok(apply_edits(bytes, edits))
}

pub(super) struct Reassignment {
    project: Option<Project>,
    title: String,
}

impl Sidebar {
    pub(crate) fn save_thread_project(&mut self, cx: &mut Context<Action>) {
        let Some(writer) = &mut self.workspace_copy else {
            return;
        };
        let thread = &self.threads[&self.current];
        let project = thread.project.map(|i| self.projects[i].clone());
        let changes = writer.pending.get_or_insert_default();
        changes.active_folder = Some(project.clone());
        if let Some(folder) = &project {
            changes.recent_folders.push(folder.clone());
        }
        if !writer.contains(thread.key) {
            let id = self.current.clone();
            self.save_new_thread(&id, cx);
            return;
        }
        writer.pending.get_or_insert_default().reassigned.insert(
            self.current.clone(),
            Arc::new(Reassignment {
                project,
                title: thread.title.clone(),
            }),
        );
        writer.schedule(cx);
    }
}

impl Reassignment {
    pub(super) fn patch(
        &self,
        thread: &RawValue,
        record: &HashMap<String, &RawValue>,
        edits: &mut Vec<(usize, usize, Vec<u8>)>,
    ) -> serde_json::Result<()> {
        let mut set = |name: &str, value: Vec<u8>| {
            replace_field(edits, thread.get().as_bytes(), record, name, value);
        };
        let name = self.project.as_ref().map_or("", |p| p.name.as_str());
        let path = project_path(self.project.as_ref());
        set("project_name", serde_json::to_vec(name)?);
        set("project_path", serde_json::to_vec(&path)?);
        for field in [
            "branch",
            "session_id",
            "session_provider",
            "worktree_path",
            "project_settings_root",
            "draft_placement",
            "instructions_stamp",
        ] {
            if record.contains_key(field) {
                set(field, b"null".to_vec());
            }
        }
        set("run_locked", b"false".to_vec());
        set("fresh_session", b"true".to_vec());
        if let Some(context) = crate::snapshot::saved_context(thread, &self.title)? {
            set("import_context", serde_json::to_vec(&context)?);
        }
        Ok(())
    }
}

fn project_path(project: Option<&Project>) -> Option<&str> {
    project.map(|p| p.path.as_str()).filter(|s| !s.is_empty())
}
