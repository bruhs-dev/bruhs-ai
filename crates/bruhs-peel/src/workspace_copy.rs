use super::{prompts::Prompts, shelf::Shelf, snapshot, Action, App, EpochMs, Sidebar};
use bruhs_models::logic::saved_prompt::StashEntry;
use bruhs_os::{
    state_file::{guarded_write, reject_non_file, DiskVersion, SaveError},
    temp::NamedTempFile,
};
use peel::{button, label, Context, View};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

mod creation;
mod folders;

/// Create a private, independent working copy. Existing paths are refused,
/// including the input itself. Persists new threads, project moves, shortcut edits, archived thread changes, edited prompts, model choices, titles, pins, tasks, local events, meeting notes, chat width, sidebar filters, inline card visibility and shelf folds.
pub fn open_workspace_copy(source: &Path, destination: &Path) -> io::Result<impl App> {
    create_copy(source, destination)
}

/// Compare the desktop planners at the same instant, including outside working hours.
#[cfg(feature = "test-support")]
pub fn open_planning_fixture(
    source: &Path,
    destination: &Path,
    now: EpochMs,
) -> io::Result<impl App> {
    let mut model = create_copy(source, destination)?;
    model.dock.agenda.test_now = Some(now);
    Ok(model)
}

pub(crate) fn create_copy(source: &Path, destination: &Path) -> io::Result<Sidebar> {
    reject_non_file(source)?;
    let bytes = fs::read(source)?;
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Expected a workspace object",
        ));
    }
    let (mut model, metadata) = snapshot::decode_with_metadata(&bytes, EpochMs::now())?;
    let saved_threads = metadata.saved_threads;
    let path = std::path::absolute(destination)?;
    install(&path, &bytes, true)?;
    model.workspace_copy = Some(CopyWriter {
        metadata,
        created: HashSet::new(),
        file: Arc::new(Mutex::new(CopyFile {
            path,
            version: DiskVersion::of_bytes(&bytes),
            written: 0,
        })),
        generation: 0,
        pending: None,
        failure: None,
    });
    if model.ids.len() as u64 != saved_threads {
        model.refresh();
    }
    Ok(model)
}

pub(super) fn install(path: &Path, bytes: &[u8], fresh: bool) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent directory"))?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.as_file_mut().write_all(bytes)?;
    temp.as_file().sync_all()?;
    if fresh {
        temp.persist_noclobber(path)
    } else {
        temp.persist(path)
    }
    .map_err(|e| e.error)?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

type Entries = Vec<Arc<StashEntry>>;

struct CopyFile {
    path: PathBuf,
    version: DiskVersion,
    written: u64,
}

impl CopyFile {
    fn save(&mut self, generation: u64, changes: &Changes) -> Result<(), SaveError> {
        if generation <= self.written {
            return Ok(());
        }
        reject_non_file(&self.path)?;
        let bytes = fs::read(&self.path)?;
        if DiskVersion::of_bytes(&bytes) != self.version {
            return Err(SaveError::Conflict);
        }
        let next = patch(&bytes, changes, self.written).map_err(io::Error::other)?;
        guarded_write(&self.path, &mut self.version, &next, |bytes| {
            install(&self.path, bytes, false)
        })?;
        self.written = generation;
        Ok(())
    }
}

#[derive(Clone, Default)]
struct ModelEdits {
    replacement: Option<String>,
    options: std::collections::BTreeMap<&'static str, String>,
}

#[derive(Clone, Default)]
struct Changes {
    created: Vec<(u64, Arc<creation::Creation>)>,
    reassigned: HashMap<String, Arc<creation::Reassignment>>,
    task_view_mode: Option<bruhs_models::TaskViewMode>,
    task_project: Option<Option<String>>,
    active_folder: Option<Option<super::projects::Project>>,
    recent_folders: Vec<super::projects::Project>,
    added_checkouts: Vec<super::dock::Checkout>,
    added_projects: Vec<(usize, super::dock::TaskProject)>,
    deleted_projects: HashSet<String>,
    deleted_tasks: HashSet<String>,
    calendar_rail_hidden: Option<bool>,
    meeting_folders: Option<Arc<Vec<bruhs_models::MeetingFolder>>>,
    scheduling: Option<Arc<bruhs_models::SchedulingPreferences>>,
    day_plan: Option<Option<Arc<super::dock::DayPlanReceipt>>>,
    width: Option<super::details::ChatWidth>,
    alerts: Option<crate::alerts::Preferences>,
    code: Option<crate::chat::CodePreferences>,
    shortcuts: Option<Arc<Vec<bruhs_models::logic::keybindings::Keybinding>>>,
    removed_shortcuts: Vec<(u64, usize)>,
    agenda: HashMap<&'static str, Vec<RecordEdit>>,
    tasks: std::collections::BTreeMap<usize, Arc<super::dock::Task>>,
    shelves: HashMap<String, Shelf>,
    details: HashMap<String, bool>,
    titles: HashMap<String, String>,
    prompts: Option<Entries>,
    favorites: Option<std::collections::BTreeSet<String>>,
    models: HashMap<String, ModelEdits>,
    archive: Vec<(String, super::archive::Change)>,
    project_filter: Option<Vec<String>>,
    settled: Option<bool>,
    snoozed: Option<bool>,
    working: Option<bool>,
}

#[derive(Deserialize)]
struct StoredArchive<'a> {
    #[serde(borrow)]
    thread: &'a RawValue,
}

fn patch_archive(bytes: &[u8], changes: &Changes) -> serde_json::Result<Vec<u8>> {
    use super::archive::Change;
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    #[derive(serde::Serialize)]
    struct Record<'a> {
        thread: &'a RawValue,
        archived_at: EpochMs,
        draft: &'a str,
    }
    let fields: HashMap<String, &RawValue> = serde_json::from_slice(bytes)?;
    let threads: Vec<&RawValue> = serde_json::from_str(fields["threads"].get())?;
    let archive: Vec<&RawValue> = fields
        .get("archived_threads")
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()?
        .unwrap_or_default();
    let mut pending = HashMap::new();
    let mut active = Vec::new();
    let mut kept = Vec::new();
    let moves: HashSet<_> = changes.archive.iter().map(|(id, _)| id).collect();
    for thread in threads {
        let Identity { id } = serde_json::from_str(thread.get())?;
        if moves.contains(&id) {
            pending.insert(id, thread);
        } else {
            active.push(thread);
        }
    }
    for record in archive {
        let StoredArchive { thread } = serde_json::from_str(record.get())?;
        let Identity { id } = serde_json::from_str(thread.get())?;
        if moves.contains(&id) {
            pending.insert(id, thread);
        } else {
            kept.push(record);
        }
    }
    let mut restored = Vec::new();
    let mut stored = Vec::new();
    let mut deleted = HashSet::new();
    for (id, change) in changes.archive.iter().rev() {
        if matches!(change, Change::Delete) {
            deleted.insert(id);
            continue;
        }
        let thread = pending
            .remove(id)
            .ok_or_else(|| <serde_json::Error as serde::de::Error>::custom("Missing thread"))?;
        let mut fields: HashMap<String, &RawValue> = serde_json::from_str(thread.get())?;
        match change {
            Change::Store(at, draft) => {
                fields.remove("peel_draft");
                let raw = serde_json::value::to_raw_value(&fields)?;
                stored.push(serde_json::value::to_raw_value(&Record {
                    thread: &raw,
                    archived_at: *at,
                    draft,
                })?);
            }
            Change::Restore(draft) => {
                let value = serde_json::value::to_raw_value(draft)?;
                if !draft.is_empty() {
                    fields.insert("peel_draft".into(), &value);
                } else {
                    fields.remove("peel_draft");
                }
                restored.push(serde_json::value::to_raw_value(&fields)?);
            }
            Change::Delete => unreachable!(),
        }
    }
    let mut edits = Vec::new();
    let active: Vec<_> = restored.iter().map(Box::as_ref).chain(active).collect();
    let archive: Vec<_> = stored.iter().map(Box::as_ref).chain(kept).collect();
    replace_field(
        &mut edits,
        bytes,
        &fields,
        "threads",
        serde_json::to_vec(&active)?,
    );
    replace_field(
        &mut edits,
        bytes,
        &fields,
        "archived_threads",
        serde_json::to_vec(&archive)?,
    );
    if let Some(raw) = fields.get("active_thread_id") {
        if let Some(id) = serde_json::from_str::<Option<String>>(raw.get())? {
            if changes
                .archive
                .iter()
                .any(|(target, change)| *target == id && !matches!(change, Change::Restore(_)))
            {
                replace_field(
                    &mut edits,
                    bytes,
                    &fields,
                    "active_thread_id",
                    b"null".to_vec(),
                );
            }
        }
    }
    if !deleted.is_empty() {
        if let Some(raw) = fields.get("thread_origins") {
            let mut origins: HashMap<String, &RawValue> = serde_json::from_str(raw.get())?;
            origins.retain(|id, origin| {
                !deleted.contains(id)
                    && !serde_json::from_str::<HashMap<String, String>>(origin.get()).is_ok_and(
                        |map| {
                            ["side_chat", "handoff"].into_iter().any(|key| {
                                map.get(key).is_some_and(|parent| deleted.contains(parent))
                            })
                        },
                    )
            });
            replace_field(
                &mut edits,
                bytes,
                &fields,
                "thread_origins",
                serde_json::to_vec(&origins)?,
            );
        }
    }
    Ok(apply_edits(bytes, edits))
}

fn shortcut_bytes(
    raw: Option<&RawValue>,
    rules: &[bruhs_models::logic::keybindings::Keybinding],
    removals: &[(u64, usize)],
    written: u64,
) -> serde_json::Result<Vec<u8>> {
    use serde_json::value::to_raw_value;
    let mut records: Vec<HashMap<String, Box<RawValue>>> = raw
        .map(|value| serde_json::from_str(value.get()))
        .transpose()?
        .unwrap_or_default();
    for &(generation, index) in removals {
        if generation > written && index < records.len() {
            records.remove(index);
        }
    }
    if records.len() > rules.len() {
        return Err(serde::de::Error::custom("Shortcut count changed"));
    }
    records.resize_with(rules.len(), HashMap::new);
    for (fields, rule) in records.iter_mut().zip(rules) {
        if let Some(original) = fields.get("command") {
            if serde_json::from_str::<String>(original.get())? != rule.command {
                return Err(serde::de::Error::custom("Shortcut identity changed"));
            }
        }
        fields.insert("command".into(), to_raw_value(&rule.command)?);
        fields.insert("key".into(), to_raw_value(&rule.key)?);
        if let Some(condition) = &rule.when {
            fields.insert("when".into(), to_raw_value(condition)?);
        } else {
            fields.remove("when");
        }
    }
    serde_json::to_vec(&records)
}

fn patch(bytes: &[u8], changes: &Changes, written: u64) -> serde_json::Result<Vec<u8>> {
    let inserted;
    let first = changes
        .created
        .partition_point(|(generation, _)| *generation <= written);
    let bytes = if first == changes.created.len() {
        bytes
    } else {
        inserted = creation::append(bytes, &changes.created[first..])?;
        &inserted
    };
    let moved;
    let bytes = if changes.archive.is_empty() {
        bytes
    } else {
        moved = patch_archive(bytes, changes)?;
        &moved
    };
    let fields: HashMap<String, &RawValue> = serde_json::from_slice(bytes)?;
    let mut edits = Vec::new();
    let mut add = |name: &str, value: Vec<u8>| {
        replace_field(&mut edits, bytes, &fields, name, value);
    };
    if !changes.added_projects.is_empty() || !changes.deleted_projects.is_empty() {
        let mut projects: Vec<Box<RawValue>> = fields
            .get("projects")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or_default();
        remove_by_id(&mut projects, &changes.deleted_projects)?;
        for (index, project) in &changes.added_projects {
            if *index == projects.len() {
                projects.push(serde_json::value::to_raw_value(project)?);
            } else if projects.get(*index).map(|v| v.get())
                != Some(serde_json::to_string(project)?.as_str())
            {
                return Err(serde::de::Error::custom("Project identity changed"));
            }
        }
        add("projects", serde_json::to_vec(&projects)?);
    }
    if !changes.added_checkouts.is_empty() {
        let mut list: HashMap<String, Box<RawValue>> = fields
            .get("project_list")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or_default();
        let mut entries: Vec<Box<RawValue>> = list
            .get("entries")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or_default();
        let mut paths = HashMap::new();
        for (index, raw) in entries.iter().enumerate() {
            let entry: super::dock::Checkout = serde_json::from_str(raw.get())?;
            paths.insert(entry.path, (index, entry.project_id));
        }
        for entry in &changes.added_checkouts {
            if let Some((index, id)) = paths.get_mut(&entry.path) {
                if id.is_empty() {
                    let mut raw: HashMap<String, Box<RawValue>> =
                        serde_json::from_str(entries[*index].get())?;
                    raw.insert(
                        "project_id".into(),
                        serde_json::value::to_raw_value(&entry.project_id)?,
                    );
                    entries[*index] = serde_json::value::to_raw_value(&raw)?;
                    id.clone_from(&entry.project_id);
                } else if *id != entry.project_id {
                    return Err(serde::de::Error::custom("Checkout identity changed"));
                }
            } else {
                paths.insert(
                    entry.path.clone(),
                    (entries.len(), entry.project_id.clone()),
                );
                entries.push(serde_json::value::to_raw_value(entry)?);
            }
        }
        list.insert("entries".into(), serde_json::value::to_raw_value(&entries)?);
        add("project_list", serde_json::to_vec(&list)?);
    }
    if let Some(folder) = &changes.active_folder {
        add("active_project", serde_json::to_vec(folder)?);
    }
    if !changes.recent_folders.is_empty() {
        let mut recent: Vec<Box<RawValue>> = fields
            .get("recent_projects")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or_default();
        for folder in &changes.recent_folders {
            let found = recent.iter().position(|v| {
                serde_json::from_str::<super::projects::Project>(v.get())
                    .is_ok_and(|p| p.path == folder.path)
            });
            let entry = match found {
                Some(i) => recent.remove(i),
                None => serde_json::value::to_raw_value(folder)?,
            };
            recent.insert(0, entry);
            recent.truncate(5);
        }
        add("recent_projects", serde_json::to_vec(&recent)?);
    }
    if let Some(id) = &changes.task_project {
        add("selected_project_id", serde_json::to_vec(id)?);
    }
    if let Some(mode) = changes.task_view_mode {
        add("task_view_mode", serde_json::to_vec(mode.as_str())?);
    }
    if let Some(hidden) = changes.calendar_rail_hidden {
        add("calendar_rail_hidden", serde_json::to_vec(&hidden)?);
    }
    if let Some(prefs) = &changes.scheduling {
        add(
            "scheduling_preferences",
            scheduling_bytes(fields.get("scheduling_preferences").copied(), prefs)?,
        );
    }
    if let Some(rules) = &changes.shortcuts {
        add(
            "keybindings",
            shortcut_bytes(
                fields.get("keybindings").copied(),
                rules,
                &changes.removed_shortcuts,
                written,
            )?,
        );
        add("keybinding_schema", b"1".to_vec());
    }
    if let Some(width) = changes.width {
        add("chat_width", serde_json::to_vec(&width)?);
    }
    if let Some(prefs) = changes.alerts {
        add("thread_notifications", serde_json::to_vec(&prefs)?);
    }
    if let Some(prefs) = &changes.code {
        add(
            "project_start_folder",
            serde_json::to_vec(&prefs.start_folder())?,
        );
        let mut maintenance = fields
            .get("maintenance")
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
            .and_then(|value| match value {
                serde_json::Value::Object(map) => Some(map),
                _ => None,
            })
            .unwrap_or_default();
        maintenance.insert("auto_pull".into(), prefs.auto_pull.into());
        add("maintenance", serde_json::to_vec(&maintenance)?);
    }
    if let Some(receipt) = &changes.day_plan {
        add("day_plan_undo", serde_json::to_vec(receipt)?);
    }
    for (&field, records) in &changes.agenda {
        add(field, agenda_bytes(fields.get(field).copied(), records)?);
    }
    if !changes.deleted_tasks.is_empty() {
        let selected: Option<String> = fields
            .get("selected_work_item_id")
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?
            .flatten();
        if selected
            .as_ref()
            .is_some_and(|id| changes.deleted_tasks.contains(id))
        {
            add("selected_work_item_id", b"null".to_vec());
        }
    }
    if !changes.tasks.is_empty() || !changes.deleted_tasks.is_empty() {
        add(
            "work_items",
            task_bytes(fields.get("work_items").copied(), changes)?,
        );
    }
    if !changes.details.is_empty() {
        let mut hidden: std::collections::BTreeSet<String> = fields
            .get("hidden_inline_thread_details")
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?
            .unwrap_or_default();
        for (id, hide) in &changes.details {
            if *hide {
                hidden.insert(id.clone());
            } else {
                hidden.remove(id);
            }
        }
        add("hidden_inline_thread_details", serde_json::to_vec(&hidden)?);
    }
    if let Some(favorites) = &changes.favorites {
        add("favorite_models", serde_json::to_vec(favorites)?);
    }
    if let Some(scope) = &changes.project_filter {
        add("sidebar_project_filter", serde_json::to_vec(scope)?);
    }
    if let Some(open) = changes.settled {
        add("sidebar_settled_open", serde_json::to_vec(&open)?);
    }
    if let Some(open) = changes.snoozed {
        add("sidebar_snoozed_open", serde_json::to_vec(&open)?);
    }
    if let Some(open) = changes.working {
        add("sidebar_working_open", serde_json::to_vec(&open)?);
    }
    if let Some(entries) = &changes.prompts {
        add(
            "saved_prompts",
            prompt_bytes(fields.get("saved_prompts").copied(), entries)?,
        );
    }
    if let Some(folders) = &changes.meeting_folders {
        add(
            "meeting_folders",
            folders::encode(fields.get("meeting_folders").copied(), folders)?,
        );
    } else if let (Some(folders), Some(notes)) = (
        fields.get("meeting_folders"),
        changes.agenda.get("meeting_notes"),
    ) {
        let deleted: std::collections::HashSet<_> = notes
            .iter()
            .filter_map(|edit| edit.value.is_none().then_some(edit.id.as_str()))
            .collect();
        if !deleted.is_empty() {
            remove_note_links(bytes, folders, &deleted, &mut edits)?;
        }
    }
    if !changes.models.is_empty()
        || !changes.shelves.is_empty()
        || !changes.titles.is_empty()
        || !changes.reassigned.is_empty()
    {
        let mut threads: Vec<&RawValue> = serde_json::from_str(fields["threads"].get())?;
        if !changes.archive.is_empty() {
            let archived: Vec<StoredArchive<'_>> =
                serde_json::from_str(fields["archived_threads"].get())?;
            threads.extend(archived.into_iter().map(|a| a.thread));
        }
        #[derive(Deserialize)]
        struct Identity {
            id: String,
        }
        for thread in threads {
            let id: Identity = serde_json::from_str(thread.get())?;
            let model = changes.models.get(&id.id);
            let shelf = changes.shelves.get(&id.id);
            let title = changes.titles.get(&id.id);
            let project = changes.reassigned.get(&id.id);
            if model.is_none() && shelf.is_none() && title.is_none() && project.is_none() {
                continue;
            }
            let record: HashMap<String, &RawValue> = serde_json::from_str(thread.get())?;
            let mut local = Vec::new();
            let raw = thread.get().as_bytes();
            if let Some(project) = project {
                project.patch(thread, &record, &mut local)?;
            }
            if let Some(title) = title {
                replace_field(
                    &mut local,
                    raw,
                    &record,
                    "title",
                    serde_json::to_vec(title)?,
                );
            }
            if let Some(shelf) = shelf {
                let mut set = |name: &str, value: Vec<u8>| {
                    if record.contains_key(name) || (value != b"false" && value != b"null") {
                        replace_field(&mut local, raw, &record, name, value);
                    }
                };
                set("pinned", serde_json::to_vec(&shelf.pinned)?);
                set("pin_rank", serde_json::to_vec(&shelf.pin_rank)?);
                set("settled", serde_json::to_vec(&shelf.settled)?);
                set("settled_at_ms", serde_json::to_vec(&shelf.settled_at_ms)?);
                set(
                    "snoozed_until_ms",
                    serde_json::to_vec(&shelf.snoozed_until_ms)?,
                );
                set("active_rank", serde_json::to_vec(&shelf.active_rank)?);
                set(
                    "idle_settle_resumed_at",
                    serde_json::to_vec(&shelf.idle_settle_resumed_at)?,
                );
            }
            if let Some(change) = model {
                let mut options: std::collections::BTreeMap<String, Box<RawValue>> =
                    if let Some(model) = &change.replacement {
                        replace_field(
                            &mut local,
                            raw,
                            &record,
                            "model_id",
                            serde_json::to_vec(model)?,
                        );
                        Default::default()
                    } else if let Some(saved) = record.get("model_options") {
                        serde_json::from_str(saved.get())?
                    } else {
                        Default::default()
                    };
                for (name, value) in &change.options {
                    options.insert((*name).to_owned(), serde_json::value::to_raw_value(value)?);
                }
                replace_field(
                    &mut local,
                    raw,
                    &record,
                    "model_options",
                    serde_json::to_vec(&options)?,
                );
            }
            let offset = raw.as_ptr().addr() - bytes.as_ptr().addr();
            edits.extend(
                local
                    .into_iter()
                    .map(|(start, end, value)| (start + offset, end + offset, value)),
            );
        }
    }
    Ok(apply_edits(bytes, edits))
}

fn apply_edits(bytes: &[u8], mut edits: Vec<(usize, usize, Vec<u8>)>) -> Vec<u8> {
    edits.sort_by_key(|(start, _, _)| *start);
    let mut result = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    for (start, after, value) in edits {
        result.extend_from_slice(&bytes[cursor..start]);
        result.extend(value);
        cursor = after;
    }
    result.extend_from_slice(&bytes[cursor..]);
    result
}

fn replace_field(
    edits: &mut Vec<(usize, usize, Vec<u8>)>,
    bytes: &[u8],
    fields: &HashMap<String, &RawValue>,
    name: &str,
    value: Vec<u8>,
) {
    if let Some(raw) = fields.get(name) {
        let start = raw.get().as_ptr().addr() - bytes.as_ptr().addr();
        edits.push((start, start + raw.get().len(), value));
    } else {
        let end = bytes
            .iter()
            .rposition(|b| *b == b'}')
            .expect("validated object");
        let mut insertion = format!(",\"{name}\":").into_bytes();
        insertion.extend(value);
        edits.push((end, end, insertion));
    }
}

fn remove_note_links(
    bytes: &[u8],
    folders: &RawValue,
    deleted: &std::collections::HashSet<&str>,
    edits: &mut Vec<(usize, usize, Vec<u8>)>,
) -> serde_json::Result<()> {
    for folder in serde_json::from_str::<Vec<HashMap<String, &RawValue>>>(folders.get())? {
        let Some(items) = folder.get("items") else {
            continue;
        };
        let mut links: Vec<&RawValue> = serde_json::from_str(items.get())?;
        let before = links.len();
        links.retain(|link| {
            !matches!(serde_json::from_str(link.get()),
                Ok(bruhs_models::MeetingFolderItem::Note(id)) if deleted.contains(id.as_str())
            )
        });
        if before != links.len() {
            replace_field(edits, bytes, &folder, "items", serde_json::to_vec(&links)?);
        }
    }
    Ok(())
}

fn prompt_bytes(
    raw: Option<&RawValue>,
    entries: &[Arc<StashEntry>],
) -> serde_json::Result<Vec<u8>> {
    #[derive(Deserialize)]
    struct Id {
        id: String,
    }
    let mut original = HashMap::new();
    if let Some(raw) = raw {
        let values: Vec<&RawValue> = serde_json::from_str(raw.get())?;
        for value in values {
            let Id { id } = serde_json::from_str(value.get())?;
            original.insert(id, value);
        }
    }
    let mut result = Vec::new();
    result.push(b'[');
    for (index, entry) in entries.iter().enumerate() {
        if index > 0 {
            result.push(b',');
        }
        if let Some(value) = original.get(&entry.id) {
            result.extend_from_slice(value.get().as_bytes());
        } else {
            serde_json::to_writer(&mut result, entry.as_ref())?;
        }
    }
    result.push(b']');
    Ok(result)
}

#[derive(Clone)]
struct RecordEdit {
    id: String,
    value: Option<Box<RawValue>>,
    append: bool,
}

fn scheduling_bytes(
    raw: Option<&RawValue>,
    prefs: &bruhs_models::SchedulingPreferences,
) -> serde_json::Result<Vec<u8>> {
    use serde_json::value::to_raw_value;
    type Object = std::collections::BTreeMap<String, Box<RawValue>>;
    let Some(raw) = raw else {
        return serde_json::to_vec(prefs);
    };
    let mut fields: Object = serde_json::from_str(raw.get())?;
    let field = |key: &str| {
        fields.get(key).map(|v| v.get()).ok_or_else(|| {
            <serde_json::Error as serde::de::Error>::custom("Missing scheduling field")
        })
    };
    let mut focus: Object = serde_json::from_str(field("focus")?)?;
    let mut rules: Vec<Box<RawValue>> = serde_json::from_str(field("availability")?)?;
    let mut links: Vec<Box<RawValue>> = serde_json::from_str(field("links")?)?;
    if let Some(new) = prefs
        .links
        .len()
        .checked_sub(links.len())
        .filter(|&n| n > 0)
    {
        let mut inserted = prefs.links[..new]
            .iter()
            .map(to_raw_value)
            .collect::<serde_json::Result<Vec<_>>>()?;
        inserted.append(&mut links);
        fields.insert("links".into(), to_raw_value(&inserted)?);
    }
    if let Some(rule) = prefs.availability.first() {
        let current = rules.first_mut().ok_or_else(|| {
            <serde_json::Error as serde::de::Error>::custom("Missing working hours")
        })?;
        let mut first: Object = serde_json::from_str(current.get())?;
        first.insert("start_minute".into(), to_raw_value(&rule.start_minute)?);
        first.insert("end_minute".into(), to_raw_value(&rule.end_minute)?);
        *current = to_raw_value(&first)?;
        fields.insert("availability".into(), to_raw_value(&rules)?);
    }
    focus.insert("enabled".into(), to_raw_value(&prefs.focus.enabled)?);
    fields.insert("focus".into(), to_raw_value(&focus)?);
    fields.insert("updated_at_ms".into(), to_raw_value(&prefs.updated_at_ms)?);
    serde_json::to_vec(&fields)
}

fn agenda_bytes(raw: Option<&RawValue>, changes: &[RecordEdit]) -> serde_json::Result<Vec<u8>> {
    use serde_json::value::to_raw_value;
    use std::collections::BTreeMap;
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    let mut records: Vec<Box<RawValue>> = raw
        .map(|v| serde_json::from_str(v.get()))
        .transpose()?
        .unwrap_or_default();
    let mut ids = records
        .iter()
        .map(|v| serde_json::from_str::<Identity>(v.get()).map(|r| r.id))
        .collect::<Result<Vec<_>, _>>()?;
    for RecordEdit {
        id,
        value: next,
        append,
    } in changes
    {
        let mut matches = ids.iter().enumerate().filter(|(_, k)| *k == id);
        let index = matches.next().map(|(i, _)| i);
        if matches.next().is_some() {
            return Err(serde::de::Error::custom("Duplicate agenda identity"));
        }
        match (index, next) {
            (Some(i), Some(next)) => {
                type Object = BTreeMap<String, Box<RawValue>>;
                let mut fields: Object = serde_json::from_str(records[i].get())?;
                fields.extend(serde_json::from_str::<Object>(next.get())?);
                records[i] = to_raw_value(&fields)?;
            }
            (Some(i), None) => {
                ids.remove(i);
                records.remove(i);
            }
            (None, Some(next)) => {
                let index = if *append { ids.len() } else { 0 };
                ids.insert(index, id.clone());
                records.insert(index, next.clone());
            }
            (None, None) => {}
        }
    }
    serde_json::to_vec(&records)
}

fn remove_by_id(
    records: &mut Vec<Box<RawValue>>,
    deleted: &HashSet<String>,
) -> serde_json::Result<()> {
    if deleted.is_empty() {
        return Ok(());
    }
    #[derive(Deserialize)]
    struct Id {
        id: String,
    }
    let mut kept = Vec::with_capacity(records.len());
    for record in records.drain(..) {
        let Id { id } = serde_json::from_str(record.get())?;
        if !deleted.contains(&id) {
            kept.push(record);
        }
    }
    *records = kept;
    Ok(())
}

fn task_bytes(raw: Option<&RawValue>, changes: &Changes) -> serde_json::Result<Vec<u8>> {
    use serde_json::value::to_raw_value;
    use std::collections::BTreeMap;
    let mut records: Vec<Box<RawValue>> = raw
        .map(|r| serde_json::from_str(r.get()))
        .transpose()?
        .unwrap_or_default();
    remove_by_id(&mut records, &changes.deleted_tasks)?;
    for (&index, task) in &changes.tasks {
        if index == records.len() {
            records.push(to_raw_value(task)?);
            continue;
        }
        let Some(record) = records.get_mut(index) else {
            return Err(serde::de::Error::custom("Missing earlier work item"));
        };
        let mut fields: BTreeMap<String, Box<RawValue>> = serde_json::from_str(record.get())?;
        let id: Option<String> = fields
            .get("id")
            .map(|id| serde_json::from_str(id.get()))
            .transpose()?;
        if id.as_deref() != Some(task.id.as_str()) {
            return Err(serde::de::Error::custom("Work item identity changed"));
        }
        let old_project: Option<String> = fields
            .get("project_id")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .flatten();
        if old_project != task.project_id {
            fields.insert("project_id".into(), to_raw_value(&task.project_id)?);
        }
        fields.insert("title".into(), to_raw_value(&task.title)?);
        fields.insert("priority".into(), to_raw_value(&task.priority)?);
        for (name, value) in [
            ("description", &task.description),
            ("due_date", &task.due_date),
        ] {
            if value.is_some() || fields.contains_key(name) {
                fields.insert(name.into(), to_raw_value(value)?);
            }
        }
        let old: bruhs_models::WorkItemPlanning = fields
            .get("planning")
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?
            .unwrap_or_default();
        let next = &task.planning;
        if old != *next {
            let mut planning: BTreeMap<String, Box<RawValue>> = fields
                .get("planning")
                .map(|raw| serde_json::from_str(raw.get()))
                .transpose()?
                .unwrap_or_default();
            macro_rules! patch_planning {
                ($($field:ident),+) => { $(
                    if old.$field != next.$field {
                        planning.insert(stringify!($field).to_owned(),to_raw_value(&next.$field)?);
                    }
                )+ };
            }
            patch_planning!(
                estimate_minutes,
                time_block_event_ids,
                recurrence,
                cycle,
                waiting_on,
                dependency_ids
            );
            fields.insert("planning".into(), to_raw_value(&planning)?);
        }
        fields.insert("status".into(), to_raw_value(&task.status)?);
        fields.insert("updated_at".into(), to_raw_value(&task.updated_at)?);
        *record = to_raw_value(&fields)?;
    }
    serde_json::to_vec(&records)
}

pub(super) struct CopyWriter {
    metadata: snapshot::CopyMetadata,
    created: HashSet<u64>,
    file: Arc<Mutex<CopyFile>>,
    generation: u64,
    pending: Option<Changes>,
    failure: Option<String>,
}

impl CopyWriter {
    pub fn saving(&self) -> bool {
        self.pending.is_some()
    }
    pub fn failed(&self) -> bool {
        self.failure.is_some()
    }

    pub fn notice(&self) -> View<Action> {
        if self.failure.is_some() {
            button("retry-copy", "Save failed, retry", Action::RetryCopy)
        } else if self.pending.is_some() {
            label("notice", "Saving changes…")
        } else {
            label(
                "notice",
                "Offline. Prompts, models and sidebar changes saved to copy",
            )
        }
    }

    pub fn add_task_project(&mut self, index: usize, project: super::dock::TaskProject) {
        self.pending
            .get_or_insert_default()
            .added_projects
            .push((index, project));
    }

    pub fn add_checkout(&mut self, entry: super::dock::Checkout) {
        self.pending
            .get_or_insert_default()
            .added_checkouts
            .push(entry);
    }
    pub fn remember_folder(&mut self, folder: super::projects::Project) {
        self.pending
            .get_or_insert_default()
            .recent_folders
            .push(folder);
    }
    pub fn save_task_project(
        &mut self,
        id: Option<String>,
        folder: Option<super::projects::Project>,
        cx: &mut Context<Action>,
    ) {
        self.pending.get_or_insert_default().active_folder = Some(folder);
        self.pending.get_or_insert_default().task_project = Some(id);
        self.schedule(cx);
    }

    pub fn save_task_mode(&mut self, mode: bruhs_models::TaskViewMode, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().task_view_mode = Some(mode);
        self.schedule(cx);
    }

    pub fn save_meeting_folders(
        &mut self,
        folders: Arc<Vec<bruhs_models::MeetingFolder>>,
        cx: &mut Context<Action>,
    ) {
        self.pending.get_or_insert_default().meeting_folders = Some(folders);
        self.schedule(cx);
    }

    pub fn save_calendar_rail(&mut self, hidden: bool, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().calendar_rail_hidden = Some(hidden);
        self.schedule(cx);
    }

    pub fn save_shortcuts(
        &mut self,
        rules: Arc<Vec<bruhs_models::logic::keybindings::Keybinding>>,
        removed: impl IntoIterator<Item = usize>,
        cx: &mut Context<Action>,
    ) {
        let changes = self.pending.get_or_insert_default();
        changes.shortcuts = Some(rules);
        for index in removed {
            changes.removed_shortcuts.push((self.generation + 1, index));
        }
        self.schedule(cx);
    }

    pub fn save_width(&mut self, width: super::details::ChatWidth, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().width = Some(width);
        self.schedule(cx);
    }

    pub fn save_alerts(&mut self, prefs: crate::alerts::Preferences, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().alerts = Some(prefs);
        self.schedule(cx);
    }

    pub fn save_code(&mut self, prefs: crate::chat::CodePreferences, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().code = Some(prefs);
        self.schedule(cx);
    }

    pub fn save_schedule(
        &mut self,
        prefs: Arc<bruhs_models::SchedulingPreferences>,
        cx: &mut Context<Action>,
    ) {
        self.pending.get_or_insert_default().scheduling = Some(prefs);
        self.schedule(cx);
    }

    pub fn save_task_block(
        &mut self,
        index: usize,
        task: &Arc<super::dock::Task>,
        event: &bruhs_ui::calendar::PersistedCalendarEvent,
        cx: &mut Context<Action>,
    ) {
        self.pending
            .get_or_insert_default()
            .tasks
            .insert(index, task.clone());
        self.save_agenda("calendar_events", &event.id, Some(event), cx);
    }

    pub fn save_day_plan(
        &mut self,
        receipt: Option<Arc<super::dock::DayPlanReceipt>>,
        tasks: impl Iterator<Item = (usize, Arc<super::dock::Task>)>,
        added: &[bruhs_ui::calendar::PersistedCalendarEvent],
        removed: &[String],
        cx: &mut Context<Action>,
    ) {
        let pending = self.pending.get_or_insert_default();
        pending.day_plan = Some(receipt);
        pending.tasks.extend(tasks);
        for event in added {
            self.queue_record("calendar_events", &event.id, Some(event), true);
        }
        for id in removed {
            self.queue_record::<bruhs_ui::calendar::PersistedCalendarEvent>(
                "calendar_events",
                id,
                None,
                false,
            );
        }
        self.schedule(cx);
    }

    pub fn save_agenda<T: serde::Serialize>(
        &mut self,
        field: &'static str,
        id: &str,
        value: Option<&T>,
        cx: &mut Context<Action>,
    ) {
        self.queue_record(field, id, value, false);
        self.schedule(cx);
    }

    fn queue_record<T: serde::Serialize>(
        &mut self,
        field: &'static str,
        id: &str,
        value: Option<&T>,
        append: bool,
    ) {
        let pending = self
            .pending
            .get_or_insert_default()
            .agenda
            .entry(field)
            .or_default();
        let record =
            value.map(|v| serde_json::value::to_raw_value(v).expect("string and integer fields"));
        if let Some(edit) = pending.iter_mut().find(|e| e.id == id) {
            edit.value = record;
        } else {
            pending.push(RecordEdit {
                id: id.to_owned(),
                value: record,
                append,
            });
        }
    }

    pub fn remove_work(
        &mut self,
        project: Option<(usize, String)>,
        indices: &[usize],
        items: &[Arc<super::dock::Task>],
        selection: Option<String>,
        cx: &mut Context<Action>,
    ) {
        let changes = self.pending.get_or_insert_default();
        if let Some((index, id)) = project {
            changes.deleted_projects.insert(id);
            changes.added_projects.retain_mut(|(i, _)| {
                if *i == index {
                    return false;
                }
                if *i > index {
                    *i -= 1;
                }
                true
            });
            changes.task_project = Some(selection);
        }
        changes
            .deleted_tasks
            .extend(indices.iter().map(|&i| items[i].id.clone()));
        changes.tasks = std::mem::take(&mut changes.tasks)
            .into_iter()
            .filter_map(|(i, t)| {
                let before = indices.binary_search(&i).err()?;
                Some((i - before, t))
            })
            .collect();
        self.schedule(cx);
    }

    pub fn save_tasks(
        &mut self,
        from: usize,
        start: usize,
        items: &[Arc<super::dock::Task>],
        cx: &mut Context<Action>,
    ) {
        let edits = &mut self.pending.get_or_insert_default().tasks;
        if from < start {
            edits.insert(from, items[from].clone());
        }
        edits.extend((start..).zip(items[start..].iter().cloned()));
        self.schedule(cx);
    }

    pub fn save(&mut self, prompts: &Prompts, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().prompts = Some(prompts.snapshot());
        self.schedule(cx);
    }

    pub(super) fn contains(&self, key: u64) -> bool {
        key < self.metadata.saved_threads || self.created.contains(&key)
    }

    pub(super) fn save_archive(
        &mut self,
        id: String,
        change: super::archive::Change,
        cx: &mut Context<Action>,
    ) {
        let pending = self.pending.get_or_insert_default();
        if matches!(change, super::archive::Change::Delete) {
            pending.details.insert(id.clone(), false);
        }
        pending.archive.retain(|(target, _)| *target != id);
        pending.archive.push((id, change));
        self.schedule(cx);
    }

    pub fn save_details(&mut self, key: u64, id: &str, hidden: bool, cx: &mut Context<Action>) {
        if self.contains(key) {
            self.pending
                .get_or_insert_default()
                .details
                .insert(id.to_owned(), hidden);
            self.schedule(cx);
        }
    }

    pub fn save_title(&mut self, key: u64, id: &str, title: &str, cx: &mut Context<Action>) {
        if self.contains(key) {
            self.pending
                .get_or_insert_default()
                .titles
                .insert(id.to_owned(), title.to_owned());
            self.schedule(cx);
        }
    }

    pub fn save_shelf(&mut self, key: u64, id: &str, shelf: Shelf, cx: &mut Context<Action>) {
        if self.contains(key) {
            self.pending
                .get_or_insert_default()
                .shelves
                .insert(id.to_owned(), shelf);
            self.schedule(cx);
        }
    }

    pub fn switch_model(&mut self, key: u64, id: &str, model: &str, cx: &mut Context<Action>) {
        if !self.contains(key) {
            return;
        }
        self.pending.get_or_insert_default().models.insert(
            id.to_owned(),
            ModelEdits {
                replacement: Some(model.to_owned()),
                options: Default::default(),
            },
        );
        self.schedule(cx);
    }

    pub fn save_option(
        &mut self,
        key: u64,
        id: &str,
        name: &'static str,
        value: &str,
        cx: &mut Context<Action>,
    ) {
        if !self.contains(key) {
            return;
        }
        self.pending
            .get_or_insert_default()
            .models
            .entry(id.to_owned())
            .or_default()
            .options
            .insert(name, value.to_owned());
        self.schedule(cx);
    }

    pub fn save_favorites(
        &mut self,
        favorites: &std::collections::BTreeSet<String>,
        cx: &mut Context<Action>,
    ) {
        self.pending.get_or_insert_default().favorites = Some(favorites.clone());
        self.schedule(cx);
    }

    pub fn save_scope(&mut self, paths: Vec<String>, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().project_filter = Some(paths);
        self.schedule(cx);
    }

    pub fn save_settled(&mut self, open: bool, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().settled = Some(open);
        self.schedule(cx);
    }

    pub fn save_snoozed(&mut self, open: bool, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().snoozed = Some(open);
        self.schedule(cx);
    }

    pub fn save_working(&mut self, open: bool, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().working = Some(open);
        self.schedule(cx);
    }

    pub fn retry(&mut self, cx: &mut Context<Action>) {
        if self.failure.is_some() && self.pending.is_some() {
            self.schedule(cx);
        }
    }

    fn schedule(&mut self, cx: &mut Context<Action>) {
        self.generation += 1;
        self.failure = None;
        self.submit(cx);
    }

    fn submit(&self, cx: &mut Context<Action>) {
        let _queued = cx.submit_with("workspace-copy", || {
            let file = self.file.clone();
            let generation = self.generation;
            let changes = self.pending.clone().expect("pending save");
            move || {
                let result = file
                    .lock()
                    .map_err(|_| "Workspace writer stopped".to_string())
                    .and_then(|mut file| {
                        file.save(generation, &changes).map_err(|e| e.to_string())
                    });
                Action::CopySaved(generation, result)
            }
        });
    }

    pub fn complete(
        &mut self,
        generation: u64,
        result: Result<(), String>,
        cx: &mut Context<Action>,
    ) {
        if let Err(error) = result {
            eprintln!("Could not save workspace copy: {error}");
            self.failure = Some(error);
        } else if generation == self.generation {
            self.pending = None;
        } else {
            self.submit(cx);
        }
    }
}

impl Drop for CopyWriter {
    fn drop(&mut self) {
        if self.failure.is_none() {
            if let Some(changes) = &self.pending {
                if let Ok(mut file) = self.file.lock() {
                    if let Err(error) = file.save(self.generation, changes) {
                        eprintln!("Could not finish saving workspace copy: {error}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod day_plan_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session, Shortcut};
    use serde_json::{json, Value};

    const ARCHIVE: &str =
        include_str!("../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");

    pub(super) fn finish(ui: &mut Session<Sidebar>) {
        let mut requests = ui.take_requests();
        assert_eq!(requests.len(), 1);
        assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
    }

    #[test]
    fn new_thread_copy_survives_shutdown_with_project_title_and_linked_child() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"threads":[{"id":"a","title":"Original","project_name":"Alpha","project_path":"/alpha","messages":[],"unknown":12345678901234567890.123}],"current_model":"gpt-5.4","permission_mode":"plan","idle_settle_days":0}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
        assert!(ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
        let parent = ui.model().current.clone();
        let key = ui.model().threads[&parent].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "rename")));
        assert!(ui.input("rename", Input::Edit("Review 🍊".into())));
        assert!(ui.input("rename", Input::Activate));
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        let child = ui.model().current.clone();
        assert_ne!(parent, child);
        drop(ui);
        let bytes = fs::read(&copy).unwrap();
        let reopened = snapshot::decode(&bytes, EpochMs::now()).unwrap();
        assert_eq!(
            reopened.threads.len(),
            3,
            "New chats disappeared after restart"
        );
        assert_eq!(reopened.threads[&parent].title, "Review 🍊");
        assert_eq!(
            reopened.threads[&child].parent.as_deref(),
            Some(parent.as_str())
        );
        let data: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["active_thread_id"], child);
        assert_eq!(data["thread_origins"][&child]["side_chat"], parent);
        for (index, id) in [(1, parent), (2, child)] {
            let saved = &data["threads"][index];
            assert_eq!(saved["id"], id);
            assert_eq!(saved["project_path"], "/alpha");
            assert_eq!(saved["project_name"], "Alpha");
            assert_eq!(saved["model_id"], "gpt-5.4");
            assert_eq!(saved["permission_mode"], "plan");
            assert_eq!(saved["messages"], json!([]));
        }
        assert!(String::from_utf8(bytes)
            .unwrap()
            .contains("12345678901234567890.123"));
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn new_thread_copy_project_change_detaches_the_previous_session_before_branching() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"idle_settle_days":0,
            "recent_projects":[{"name":"Chosen","path":"/chosen","custom":true}],
            "project_defaults":{"/chosen":{"permissions":"plan"}},
            "threads":[{"id":"t","title":"Original","project_name":"Old","project_path":"/old",
                "session_id":"stale","session_provider":"codex","instructions_stamp":"old stamp",
                "project_settings_root":"/repo","worktree_path":"/old","branch":"topic",
                "run_locked":true,"draft_placement":{"future":"unknown"},
                "prompt_queue":[{"opaque":12345678901234567890.123}],
                "messages":[{"role":"user","content":"Keep this decision"}]}]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
        assert!(ui.input("draft", Input::Edit("private draft".into())));
        assert!(ui.input("project-crumb", Input::Activate));
        assert!(ui.input("project-filter", Input::Edit("Chosen".into())));
        assert!(ui.input("project-filter", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().threads["t"].draft, "private draft");
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        drop(ui);
        let saved = fs::read_to_string(&copy).unwrap();
        let data: Value = serde_json::from_str(&saved).unwrap();
        let parent = &data["threads"][0];
        assert_eq!(
            parent["project_path"], "/chosen",
            "Project reverted on restart"
        );
        assert_eq!(parent["fresh_session"], true);
        assert_eq!(parent["run_locked"], false);
        for field in [
            "session_id",
            "session_provider",
            "instructions_stamp",
            "draft_placement",
            "project_settings_root",
        ] {
            assert!(parent[field].is_null(), "{field}");
        }
        for index in [0, 1] {
            let thread = &data["threads"][index];
            assert!(thread["worktree_path"].is_null());
            assert!(thread["branch"].is_null());
            assert_eq!(thread["project_name"], "Chosen");
            assert!(thread["import_context"]
                .as_str()
                .unwrap()
                .contains("Keep this decision"));
        }
        assert_eq!(data["threads"][1]["permission_mode"], "plan");
        assert_eq!(data["threads"][1]["project_permission_override"], true);
        assert!(saved.contains("12345678901234567890.123"));
        assert!(!saved.contains("private draft"));
        assert_eq!(data["recent_projects"][0]["custom"], true);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn new_thread_copy_legacy_permission_uses_the_saved_active_thread() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        fs::write(
            &source,
            r#"{"idle_settle_days":0,"active_thread_id":"b","threads":[
             {"id":"a","title":"First","project_name":"","messages":[],"permission_mode":"default"},
             {"id":"b","title":"Second","project_name":"","messages":[],"permission_mode":"plan"}
        ]}"#,
        )
        .unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
        assert!(ui.input("new", Input::Activate));
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        assert_eq!(
            saved["threads"][2]["permission_mode"], "plan",
            "Lost saved plan mode"
        );
    }

    #[test]
    fn new_thread_copy_retry_and_shutdown_respect_an_external_writer() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"threads":[],"archived_threads":[]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
        assert!(ui.input("new", Input::Activate));
        let foreign = r#"{"threads":[],"other_writer":true}"#;
        fs::write(&copy, foreign).unwrap();
        finish(&mut ui);
        assert!(ui.input("retry-copy", Input::Activate));
        finish(&mut ui);
        assert!(ui.model().workspace_copy.as_ref().unwrap().failed());
        drop(ui);
        assert_eq!(fs::read_to_string(copy).unwrap(), foreign);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn new_thread_copy_delayed_completion_cannot_duplicate_or_resurrect_an_archive() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        fs::write(
            &source,
            r#"{"threads":[{"id":"a","title":"A","project_name":"","messages":[]}]}"#,
        )
        .unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 720.);
        assert!(ui.input("new", Input::Activate));
        let id = ui.model().current.clone();
        let key = ui.model().threads[&id].key;
        let late = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.input("draft", Input::Edit("Unsent 🍊".into())));
        assert!(ui.input("threads", Input::ContextMenu(key, "archive")));
        assert!(ui.input("new", Input::Activate));
        let current = ui.model().current.clone();
        assert!(ui.complete(late));
        finish(&mut ui);
        drop(ui);
        let bytes = fs::read(copy).unwrap();
        let reopened = snapshot::decode(&bytes, EpochMs::now()).unwrap();
        assert_eq!(reopened.threads.len(), 2);
        assert!(reopened.threads.contains_key(&current));
        assert_eq!(reopened.archive.threads[&id].draft, "Unsent 🍊");
        let state: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(state["active_thread_id"], current);
    }

    #[test]
    fn new_thread_copy_child_finds_its_just_restored_parent_before_acknowledgement() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        fs::write(&source,r#"{"idle_settle_days":0,"threads":[{"id":"a","title":"Root","project_name":"Repo","project_path":"/repo","messages":[],"import_context":"Previous conversation","worktree_path":"/branch","branch":"revision"}]}"#).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
        assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
        let late = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-archived", Input::Activate));
        assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
        assert!(ui.input("settings-close", Input::Activate));
        assert!(ui.input("threads", Input::Open(0)));
        if ui.node("detail-new-side-chat").is_none() {
            assert!(ui.input("details-toggle", Input::Activate));
        }
        assert!(ui.input("detail-new-side-chat", Input::Activate));
        let child = ui.model().current.clone();
        assert!(ui.complete(late));
        finish(&mut ui);
        assert!(
            !ui.model().workspace_copy.as_ref().unwrap().failed(),
            "Restore and side chat must save together"
        );
        let data: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        assert_eq!(data["archived_threads"], json!([]));
        assert_eq!(data["threads"].as_array().unwrap().len(), 2);
        let saved = &data["threads"][1];
        assert_eq!(saved["id"], child);
        assert_eq!(saved["branch"], "revision");
        assert_eq!(saved["worktree_path"], "/branch");
        assert_eq!(saved["import_context"], "Previous conversation");
        assert_eq!(data["thread_origins"][&child]["side_chat"], "a");
    }

    #[test]
    fn archived_thread_restores_draft_and_history_after_restart() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let restored = dir.path().join("restored");
        let original = r#"{"idle_settle_days":0,"threads":[{"id":"a","title":"A","project_name":"Test","messages":[{"role":"assistant","content":"Original reply"}],"opaque":9999999999999999999999999}]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        assert_eq!(ui.model().order(), ["a"]);
        assert!(ui.input("draft", Input::Edit("Unsent thought 🍊".into())));
        assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
        assert_ne!(ui.model().current, "a");
        assert!(!ui.input("threads", Input::Open(0)));
        finish(&mut ui);
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(saved["threads"], json!([]));
        assert_eq!(saved["archived_threads"][0]["draft"], "Unsent thought 🍊");
        assert_eq!(saved["archived_threads"][0]["thread"]["id"], "a");
        let mut ui = Session::new(create_copy(&copy, &restored).unwrap(), 1280., 900.);
        let current = ui.model().current.clone();
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-archived", Input::Activate));
        assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
        assert_eq!(ui.model().current, current);
        assert!(ui.input("settings-close", Input::Activate));
        assert!(ui.input("threads", Input::Open(0)));
        assert_eq!(ui.model().threads["a"].draft, "Unsent thought 🍊");
        finish(&mut ui);
        let bytes = fs::read(&restored).unwrap();
        assert!(std::str::from_utf8(&bytes)
            .unwrap()
            .contains("9999999999999999999999999"));
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["archived_threads"], json!([]));
        assert_eq!(
            saved["threads"][0]["messages"][0]["content"],
            "Original reply"
        );
        assert_eq!(
            snapshot::decode(&bytes, EpochMs::now()).unwrap().threads["a"].draft,
            "Unsent thought 🍊"
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }

    #[test]
    fn sidebar_delete_is_confirmed_and_removes_the_thread_and_its_links() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = json!({"idle_settle_days":0,"active_thread_id":"a","threads":[
            {"id":"a","title":"Keep","project_name":"","messages":[]},
            {"id":"b","title":"Gone","project_name":"","messages":[{"role":"user","content":"Hi"}]}
        ],"thread_origins":{"a":{"side_chat":"b"}}})
        .to_string();
        fs::write(&source, &original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        let key = ui.model().threads["b"].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
        assert_eq!(ui.take_focus(), Some("thread-delete-cancel"));
        assert!(ui
            .find(peel::Role::Label, "Delete \u{201c}Gone\u{201d}?")
            .is_some());
        assert!(ui.input("thread-delete-cancel", Input::Activate));
        assert!(ui.dialog_bounds().is_none());
        assert_eq!(ui.model().order().len(), 2, "Cancel keeps the thread");
        assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
        assert!(ui.input("thread-delete-confirm", Input::Activate));
        assert!(ui.dialog_bounds().is_none());
        assert_eq!(ui.model().order(), ["a"]);
        assert!(!ui.input("threads", Input::Open(key)));
        finish(&mut ui);
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(saved["threads"].as_array().unwrap().len(), 1);
        assert_eq!(saved["threads"][0]["id"], "a");
        assert_eq!(saved["archived_threads"], json!([]));
        assert_eq!(saved["thread_origins"], json!({}));
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }

    #[test]
    fn threads_linked_to_scheduled_tasks_offer_no_delete() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = json!({"idle_settle_days":0,"active_thread_id":"a","threads":[
            {"id":"a","title":"Free","project_name":"","messages":[]},
            {"id":"b","title":"Linked","project_name":"","messages":[{"role":"user","content":"Hi"}]}
        ],"desktop_task_links":{"b":{"task-1":"Daily standup"},"gone":{"task-2":"Old"}}})
        .to_string();
        fs::write(&source, &original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        let linked = ui.model().threads["b"].key;
        let free = ui.model().threads["a"].key;
        let commands = |ui: &Session<Sidebar>, key| -> Vec<&'static str> {
            let peel::Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
                panic!("thread list");
            };
            rows.items()[rows.position(key).unwrap()]
                .commands
                .as_ref()
                .unwrap()
                .iter()
                .map(|c| c.key)
                .collect()
        };
        assert!(commands(&ui, free).contains(&"delete-thread"));
        assert!(!commands(&ui, linked).contains(&"delete-thread"));
        assert!(commands(&ui, linked).contains(&"archive"));
        assert!(!ui.input("threads", Input::ContextMenu(linked, "delete-thread")));
        assert!(ui.dialog_bounds().is_none());
        assert_eq!(ui.model().order().len(), 2);
        assert!(ui.take_requests().is_empty());
        drop(ui);
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }

    #[test]
    fn archived_filter_delete_is_confirmed_and_never_overwrites_a_foreign_edit() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let rows:Vec<_>=(0..6).map(|i|json!({"thread":{"id":i.to_string(),"title":format!("Café {i}"),"project_name":"Peel","messages":[]},"future":[i],"draft":"private"})).collect();
        let saved=json!({"threads":[],"archived_threads":rows,"thread_origins":{"1":{"side_chat":"0"},"2":{"side_chat":"1"},"3":{"side_chat":"4"},"4":{"future_key":"1"},"5":{"handoff":"1"}},"hidden_inline_thread_details":["1","2"]}).to_string();
        fs::write(&source, &saved).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 650., 700.);
        assert!(!ui.input("threads", Input::ContextMenu(6, "archive")));
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-show-search", Input::Activate));
        assert!(ui.input("settings-search", Input::Edit("restore".into())));
        assert!(ui.input("settings-search", Input::Activate));
        let snapshot = |ui: &Session<crate::Sidebar>| {
            let peel::Control::List { rows, .. } = &ui.node("archive-list").unwrap().control else {
                panic!("archive list");
            };
            rows.clone()
        };
        let all = snapshot(&ui);
        assert!(ui.input("archive-filter", Input::Edit("nothing".into())));
        assert!(ui.node("archive-no-match").is_some());
        assert!(ui.input("archive-filter", Input::Cancel));
        assert!(all.same_snapshot(&snapshot(&ui)));
        assert!(ui.input("archive-filter", Input::Edit("PEEL cafe 1".into())));
        assert_eq!(
            ui.node("archive-count").unwrap().control.name(),
            "1 of 6 archived threads"
        );
        assert!(!ui.input("archive-list", Input::ContextMenu(2, "delete")));
        assert!(ui.input("archive-list", Input::ContextMenu(1, "delete")));
        assert_eq!(ui.take_focus(), Some("archive-cancel"));
        assert!(ui.dismiss_dialog());
        assert!(ui.node("archive-list").is_some());
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("archive-list", Input::Open(1)));
        assert!(ui.input("archive-delete", Input::Activate));
        assert!(ui.input("archive-confirm", Input::Activate));
        assert!(ui.node("archive-filter").is_some());
        assert_eq!(ui.take_focus(), Some("archive-filter"));
        assert!(ui.input("archive-filter", Input::Cancel));
        let remaining = snapshot(&ui);
        assert_eq!(remaining.items().len(), 5);
        assert_eq!(remaining.position(1), None);
        assert_eq!(all.position(1), Some(1));
        fs::write(&copy, "changed externally").unwrap();
        finish(&mut ui);
        assert_eq!(fs::read_to_string(&copy).unwrap(), "changed externally");
        assert!(ui.input("settings-close", Input::Activate));
        fs::write(&copy, &saved).unwrap();
        assert!(ui.input("retry-copy", Input::Activate));
        finish(&mut ui);
        let saved_copy: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(
            saved_copy["thread_origins"],
            json!({"3":{"side_chat":"4"},"4":{"future_key":"1"}})
        );
        assert_eq!(saved_copy["hidden_inline_thread_details"], json!(["2"]));
        assert_eq!(saved_copy["archived_threads"].as_array().unwrap().len(), 5);
        assert_eq!(saved_copy["archived_threads"][1], rows[2]);
        assert_eq!(fs::read_to_string(source).unwrap(), saved);
    }

    #[test]
    fn archived_batch_moves_survive_overlapping_saves_and_clear_the_active_reference() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("source");
        let copy = dir.path().join("copy");
        let rows: Vec<_> = ["first", "second", "third"]
            .into_iter()
            .map(|id| json!({"id":id,"title":id,"project_name":"","messages":[]}))
            .collect();
        fs::write(
            &source,
            json!({"idle_settle_days":0,"threads":rows,"active_thread_id":"first"}).to_string(),
        )
        .unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        assert!(ui.input("threads", Input::ContextMenu(1, "pin")));
        let mut pending = ui.take_requests();
        assert_eq!(pending.len(), 1);
        assert!(ui.input("threads", Input::ContextMenu(1, "archive")));
        assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
        assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
        finish(&mut ui);
        assert!(ui
            .model()
            .workspace_copy
            .as_ref()
            .unwrap()
            .pending
            .is_none());
        let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(saved["threads"], json!([rows[2]]));
        assert_eq!(saved["archived_threads"][0]["thread"]["id"], "first");
        assert_eq!(saved["archived_threads"][1]["thread"]["id"], "second");
        assert_eq!(saved["archived_threads"][1]["thread"]["pinned"], true);
        assert!(
            saved["active_thread_id"].is_null(),
            "active selection still points into the archive"
        );
    }

    #[test]
    fn archived_rejects_repeated_identity_and_handles_final_deletion() {
        let row = json!({"id":"a","title":"A","project_name":"","messages":[]});
        let record = json!({"thread":row});
        let decode =
            |json: Value| snapshot::decode(&serde_json::to_vec(&json).unwrap(), EpochMs::now());
        assert!(decode(json!({"threads":[row],"archived_threads":[record]})).is_err());
        assert!(decode(json!({"threads":[],"archived_threads":[record,record]})).is_err());
        let model = decode(json!({"threads":[],"archived_threads":[]})).unwrap();
        assert_eq!(model.order().len(), 1);
    }

    fn stash(ui: &mut Session<Sidebar>, name: &str) {
        assert!(ui.input("draft", Input::Edit(name.into())));
        assert!(ui.shortcut(Shortcut::character('s', false, false), Some("draft")));
    }

    #[test]
    fn agenda_booking_a_failed_save_keeps_the_slot_and_retries_without_rebooking() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let mut prefs = bruhs_models::SchedulingPreferences::default();
        prefs.add_link(bruhs_models::SchedulingLink::new("Planning", 30), 123);
        let original=json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"scheduling_preferences":prefs}).to_string();
        fs::write(&source, &original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("booking-links", Input::Open(0)));
        assert!(ui.input("booking-slot-1", Input::Activate));
        fs::write(&copy, "external edit").unwrap();
        let job = ui.take_requests().pop().unwrap();
        assert!(ui.complete(job.run().unwrap()));
        assert_eq!(
            ui.node("booking-status").unwrap().control.name(),
            bruhs_models::logic::booking::BOOKING_NOT_SAVED
        );
        assert!(!ui.input("booking-slot-1", Input::Activate));
        assert_eq!(fs::read_to_string(&copy).unwrap(), "external edit");
        fs::write(&copy, original).unwrap();
        assert!(ui.input("retry-copy", Input::Activate));
        let job = ui.take_requests().pop().unwrap();
        assert!(ui.complete(job.run().unwrap()));
        assert!(ui
            .node("booking-status")
            .unwrap()
            .control
            .name()
            .starts_with("Booked for "));
        let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        assert_eq!(saved["calendar_events"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn agenda_booking_creates_a_unique_link_and_saves_only_one_buffered_event() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let mut prefs = bruhs_models::SchedulingPreferences::default();
        let mut old = bruhs_models::SchedulingLink::new("Review", 30);
        old.enabled = false;
        prefs.add_link(old, 123);
        let mut original = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"scheduling_preferences":prefs});
        original["scheduling_preferences"]["links"][0]["future"] = json!(true);
        fs::write(&source, original.to_string()).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("booking-title", Input::Edit(" Review ".into())));
        for duration in ["14", "481", "30m"] {
            assert!(ui.input("booking-duration", Input::Edit(duration.into())));
            assert!(ui.input("booking-create", Input::Activate));
            assert!(ui.node("booking-error").is_some());
            assert!(ui.take_requests().is_empty());
        }
        assert!(ui.input("booking-duration", Input::Edit("45".into())));
        assert!(ui.input("booking-create", Input::Activate));
        assert!(ui.input("booking-links", Input::Open(1)));
        assert!(ui.node("booking-unavailable").is_some());
        assert!(ui.input("booking-back", Input::Activate));
        assert!(ui.input("booking-links", Input::Open(0)));
        assert!(ui.input("booking-name", Input::Edit(" Ana ".into())));
        ui.resize(600., 900.);
        assert!(
            ui.node("booking-slot-1").unwrap().bounds.y
                > ui.node("booking-slot-0").unwrap().bounds.y
        );
        ui.resize(640., 900.);
        assert_eq!(
            ui.node("booking-slot-1").unwrap().bounds.y,
            ui.node("booking-slot-0").unwrap().bounds.y
        );
        assert!(ui.input("booking-slot-0", Input::Activate));
        assert!(!ui.input("booking-slot-0", Input::Activate));
        assert_eq!(
            ui.node("booking-status").unwrap().control.name(),
            bruhs_models::logic::booking::BOOKING_SAVING
        );
        for _ in 0..3 {
            let jobs = ui.take_requests();
            if jobs.is_empty() {
                break;
            }
            for job in jobs {
                assert!(ui.complete(job.run().unwrap()));
            }
        }
        assert!(ui
            .node("booking-status")
            .unwrap()
            .control
            .name()
            .starts_with("Booked for "));
        assert!(ui.input("booking-back", Input::Activate));
        assert!(ui.input("calendar-rail", Input::Activate));
        assert!(ui.input("booking-links", Input::Open(0)));
        assert!(ui.node("booking-status").is_none());
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        let links = &saved["scheduling_preferences"]["links"];
        assert_eq!(links.as_array().unwrap().len(), 2);
        assert_eq!(links[0]["slug"], "review-2");
        assert_eq!(links[1], original["scheduling_preferences"]["links"][0]);
        let events = saved["calendar_events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event["title"], "Review, Ana");
        assert_eq!(
            event["end_at_ms"].as_i64().unwrap() - event["start_at_ms"].as_i64().unwrap(),
            55 * 60_000
        );
        assert!(event["notes"].as_str().unwrap().contains("#/book/review-2"));
        assert_eq!(fs::read_to_string(source).unwrap(), original.to_string());
    }

    #[test]
    fn agenda_planning_preserves_raw_preferences_and_clamps_the_working_day() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let mut prefs = json!(bruhs_models::SchedulingPreferences::default());
        prefs["future"] = json!(42);
        prefs["focus"]["future"] = json!(true);
        prefs["availability"][0]["future"] = json!("keep");
        prefs["availability"][0]["start_minute"] = json!(0);
        prefs["availability"][0]["end_minute"] = json!(30);
        let original = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
            "scheduling_preferences":prefs})
        .to_string();
        fs::write(&source, &original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        for key in [
            "toggle-focus-protection",
            "availability-start-minus",
            "availability-start-plus",
            "availability-end-minus",
        ] {
            assert!(ui.input(key, Input::Activate), "{key}");
        }
        assert_eq!(
            ui.node("toggle-focus-protection").unwrap().control.name(),
            "Off"
        );
        assert!(ui
            .node("calendar-hours")
            .unwrap()
            .control
            .name()
            .contains("00:15 to 00:30"));
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        let next = &saved["scheduling_preferences"];
        assert!(next["updated_at_ms"].as_i64().unwrap() > 0);
        prefs["updated_at_ms"] = next["updated_at_ms"].clone();
        prefs["availability"][0]["start_minute"] = json!(15);
        prefs["focus"]["enabled"] = json!(false);
        assert_eq!(next, &prefs);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn agenda_find_time_respects_saved_hours_busy_intervals_and_copy_links() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let now = bruhs_models::EpochMs::now().as_millis();
        let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
        let mut prefs = bruhs_models::SchedulingPreferences::default();
        let rule = &mut prefs.availability[0];
        rule.weekdays = vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
        rule.start_minute = 7 * 60;
        rule.end_minute = 8 * 60;
        let first = bruhs_ui::calendar::instant_from_wall_clock(
            day.and_hms(7, 0, 0).unwrap(),
            bruhs_ui::calendar::local_offset_minutes_east,
        );
        let snapshot = json!({
            "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
            "scheduling_preferences":prefs,
            "work_items":[
                {"id":"done","title":"Skip","priority":"high","status":"done","updated_at":now},
                {"id":"review","title":"Review","priority":"high","status":"todo","updated_at":0,
                    "planning":{"estimate_minutes":30,"future":{"preserve":true}}}
            ],
            "calendar_events":[{"id":"local","title":"Local","start_at":format!("{day}T07:00:00"),
                "end_at":format!("{day}T07:15:00"),"all_day":false}],
            "google_events":[{"id":"provider","title":"Busy","start_at_ms":first+900000,
                "end_at_ms":first+1800000,"all_day":false,"created_at":0,"updated_at":0,"source":"google"}]
        });
        fs::write(&source, snapshot.to_string()).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-find-0", Input::Activate));
        assert!(ui.node("calendar-rail-empty").is_some());
        assert!(!ui.input("calendar-find-0", Input::Activate));
        drop(ui);
        let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        assert_eq!(saved["calendar_events"].as_array().unwrap().len(), 2);
        let event = &saved["calendar_events"][0];
        assert_eq!(event["title"], "Focus: Review");
        assert_eq!(event["start_at_ms"], first + 1800000);
        assert_eq!(event["end_at_ms"], first + 3600000);
        assert_eq!(event["notes"], "Time block for task review");
        assert_eq!(event["color"], "blueberry");
        let task = &saved["work_items"][1];
        assert_eq!(
            task["planning"]["time_block_event_ids"],
            json!([event["id"]])
        );
        assert_eq!(task["planning"]["future"]["preserve"], true);
        assert_ne!(task["updated_at"], 0);
        assert_eq!(saved["work_items"][0], snapshot["work_items"][0]);
        assert_eq!(saved["google_events"], snapshot["google_events"]);
        assert_eq!(fs::read_to_string(source).unwrap(), snapshot.to_string());
    }

    #[test]
    fn agenda_find_time_shows_no_slot_without_editing_the_file() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let mut prefs = bruhs_models::SchedulingPreferences::default();
        prefs.availability.clear();
        let snapshot = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
            "scheduling_preferences":prefs,
            "work_items":[{"id":"x","title":"Review","priority":"high","status":"todo","updated_at":0}]});
        fs::write(&source, snapshot.to_string()).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-find-0", Input::Activate));
        assert_eq!(
            ui.node("calendar-slot-error").unwrap().control.name(),
            "No open slot matches your availability in the next 30 days."
        );
        assert!(ui.node("calendar-find-0").is_some());
        drop(ui);
        assert_eq!(fs::read(copy).unwrap(), fs::read(source).unwrap());
    }

    #[test]
    fn agenda_rail_and_task_filters_keep_identity_and_exclude_completed_or_scheduled_work() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let task = |id: &str, status: &str, due: &str, waiting: &str, blocks: &[&str]| {
            json!({
                "id":id,"title":id,"priority":"urgent","updated_at":"now","status":status,
                "due_date":due,"planning":{"waiting_on":waiting,"time_block_event_ids":blocks}
            })
        };
        let snapshot = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "work_items":[task("done","done","2000-01-01","yes",&[]),task("late","todo","2000-01-01","",&["existing"]),task("review","todo","2099-01-01","team",&[])]});
        fs::write(&source, snapshot.to_string()).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
        let rows = |ui: &Session<Sidebar>, key: &str| {
            let peel::Control::List { rows, .. } = &ui.node(key).unwrap().control else {
                panic!()
            };
            rows.items().iter().map(|r| r.id).collect::<Vec<_>>()
        };
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert_eq!(ui.node("calendar-task-0").unwrap().control.name(), "review");
        assert!(ui.node("calendar-task-1").is_none());
        assert!(ui.input("calendar-task-0", Input::Activate));
        assert!(ui.node("task-body").is_some());
        assert!(ui.input("task-overdue", Input::Activate));
        assert_eq!(rows(&ui, "task-list"), [1]);
        assert!(ui.node("task-body").is_none());
        assert!(ui.input("task-waiting", Input::Activate));
        assert_eq!(rows(&ui, "task-list"), [2]);
        assert!(ui.input("task-list", Input::Check(2, true)));
        assert!(ui.node("task-empty").is_some());
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.node("calendar-rail-empty").is_some());
        drop(ui);
        let data: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
        assert_eq!(data["work_items"][2]["status"], "done");
        assert_eq!(data["work_items"][1], snapshot["work_items"][1]);
    }

    #[test]
    fn agenda_copy_keeps_links_precise_raw_values_and_read_only_invitations() {
        use bruhs_ui::calendar as cal;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let today = cal::now().date();
        let start =
            cal::instant_from_wall_clock(cal::at_hour(today, 10), cal::local_offset_minutes_east)
                + 12345;
        let end = start + 3_600_000;
        let invite = json!({"id":"external","title":"Invitation","start_at_ms":start,"end_at_ms":end,
            "all_day":false,"created_at":1,"updated_at":1,"google_event_id":"g"});
        let data = json!({
            "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
            "calendar_events":[{"id":"local","title":"Before","start_at":"ignored","end_at":"ignored","start_at_ms":start,"end_at_ms":end,"all_day":false,"future":"raw"}],
            "google_events":[invite,invite],
            "work_items":[{"id":"t","title":"Due","priority":"urgent","updated_at":"now","status":"todo","due_date":today.to_string()}],
            "meeting_notes":[{"id":"n","title":"Linked","body":"one","created_at":1,"updated_at":2,"recording_id":"keep"}]
        });
        let original = data
            .to_string()
            .replace("\"raw\"", "12345678901234567890.123");
        fs::write(&source, &original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("calendar-day", Input::Activate));
        let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
            panic!()
        };
        let rows = rows.clone();
        let id = |title: &str| rows.items().iter().find(|r| &*r.label == title).unwrap().id;
        assert_eq!(rows.items().len(), 3);
        assert!(ui.input("agenda-list", Input::Open(id("Invitation"))));
        assert!(ui.node("agenda-details").is_some());
        assert!(ui.node("agenda-save").is_none());
        assert!(ui.node("agenda-delete").is_none());
        assert!(ui.input("agenda-cancel", Input::Activate));
        assert!(ui.input("agenda-list", Input::Open(id("Before"))));
        assert!(ui.input("agenda-title", Input::Edit("After".into())));
        assert!(ui.input("agenda-save", Input::Activate));
        assert!(!ui.input("agenda-list", Input::Open(id("Before"))));
        assert!(ui.input("agenda-list", Input::Activate));
        assert!(ui.node("task-body").is_some());
        assert!(ui.input("task-done", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("agenda-meetings", Input::Activate));
        assert!(ui.input("agenda-search", Input::Edit("one".into())));
        assert!(ui.input("agenda-list", Input::Activate));
        assert!(ui.input("agenda-body", Input::Edit("two 🍊".into())));
        assert!(ui.input("agenda-save", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        drop(ui);
        let raw = fs::read_to_string(copy).unwrap();
        assert!(raw.contains("12345678901234567890.123"));
        let actual: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(actual["work_items"][0]["status"], "done");
        assert_eq!(actual["calendar_events"][0]["title"], "After");
        assert_eq!(actual["calendar_events"][0]["start_at_ms"], start);
        assert_eq!(actual["calendar_events"][0]["end_at_ms"], end);
        assert_eq!(actual["meeting_notes"][0]["body"], "two 🍊");
        assert_eq!(actual["meeting_notes"][0]["recording_id"], "keep");
        assert_eq!(actual["google_events"], data["google_events"]);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn dock_copy_preserves_unknown_task_fields_and_coalesces_recurrence() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "work_items":[{"id":"task","title":"Review","priority":"urgent","updated_at":"now","status":"todo",
        "due_date":"2026-12-18","planning":{"recurrence":"weekdays","time_block_event_ids":["keep"]},
        "future":12345678901234567890.123}]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 740.);
        assert!(ui.input("usage", Input::Activate));
        assert!(ui.node("usage-offline").is_some());
        assert!(ui.take_requests().is_empty());
        assert!(ui.input("usage-close", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-list", Input::Check(0, true)));
        assert!(ui.input("task-hide", Input::Activate));
        assert!(ui.input("task-list", Input::Open(1)));
        assert!(ui.input("task-progress", Input::Activate));
        assert!(ui.input("task-search", Input::Edit("not there".into())));
        assert!(ui.node("task-empty").is_some());
        assert!(ui.node("task-body").is_none());
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.take_requests().is_empty());
        let bytes = fs::read_to_string(&copy).unwrap();
        assert!(bytes.contains("12345678901234567890.123"));
        let json: serde_json::Value = serde_json::from_str(&bytes).unwrap();
        let items = json["work_items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["status"], "done");
        assert_eq!(items[0]["planning"]["time_block_event_ids"][0], "keep");
        assert_ne!(items[0]["id"], items[1]["id"]);
        assert_eq!(items[1]["due_date"], "2026-12-21");
        assert_eq!(items[1]["status"], "in_progress");
        assert_eq!(
            items[1]["planning"]["time_block_event_ids"],
            serde_json::json!([])
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }

    #[test]
    fn inline_details_edit_new_and_old_threads_and_keep_unrecognized_copy_data() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"idle_settle_days":0,"hidden_inline_thread_details":["a","unknown"],"threads":[
            {"id":"a","title":"A","project_name":"","messages":[]},
            {"id":"b","title":"B","project_name":"","messages":[]}
        ],"extra":12345678901234567890.123}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1720., 920.);
        assert!(ui.node("detail-environment").is_none());
        assert!(ui.input("details-toggle", Input::Activate));
        assert!(ui.node("detail-environment").is_some());
        assert!(ui.input("threads", Input::Open(1)));
        assert!(ui.input("details-toggle", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.input("new", Input::Activate));
        let id = ui.model().current.clone();
        assert!(ui.input("details-toggle", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        drop(ui);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
        let saved = fs::read_to_string(copy).unwrap();
        assert!(saved.contains("12345678901234567890.123"));
        let saved: Value = serde_json::from_str(&saved).unwrap();
        let hidden = saved["hidden_inline_thread_details"].as_array().unwrap();
        assert_eq!(hidden.len(), 3);
        for expected in ["b", "unknown", id.as_str()] {
            assert!(hidden.iter().any(|v| v == expected));
        }
        assert_eq!(saved["threads"].as_array().unwrap().len(), 3);
        assert_eq!(saved["threads"][2]["id"], id);
    }

    #[test]
    fn sidebar_shelf_wake_and_settle_restore_saved_ranks_and_timestamps() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"sidebar_snoozed_open":true,"threads":[{
            "id":"old","title":"Old","project_name":"","messages":[],"pinned":true,
            "snoozed_until_ms":4100000000000,"pin_rank":3,"active_rank":7,
            "settled":false,"idle_settle_resumed_at":1,"updated_at_ms":2,
            "extra":{"precision":12345678901234567890.123}
        }]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        assert!(ui.input("threads", Input::ContextMenu(0, "settle")));
        assert!(ui.model().groups.snoozed.is_empty());
        let save = ui
            .take_requests()
            .into_iter()
            .find(|r| r.delay().is_none())
            .unwrap();
        assert!(ui.complete(save.run().unwrap()));
        assert!(ui.input("undo-shelf", Input::Activate));
        let requests = ui.take_requests();
        assert_eq!(requests.len(), 2, "copy write and restored snooze timer");
        let save = requests.into_iter().find(|r| r.delay().is_none()).unwrap();
        assert!(ui.complete(save.run().unwrap()));
        let data: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
        let restored = &data["threads"][0];
        assert_eq!(restored["pin_rank"], 3);
        assert_eq!(restored["active_rank"], 7);
        assert_eq!(restored["idle_settle_resumed_at"], 1);
        assert_eq!(restored["snoozed_until_ms"], 4100000000000_i64);
        assert!(restored["settled_at_ms"].is_null());
        assert!(ui.input("threads", Input::ContextMenu(0, "wake")));
        assert!(!ui.input("threads", Input::ContextMenu(0, "wake")));
        drop(ui);
        let saved = fs::read_to_string(&copy).unwrap();
        assert!(saved.contains("12345678901234567890.123"));
        let reopened = snapshot::decode(saved.as_bytes(), EpochMs::now()).unwrap();
        assert_eq!(reopened.groups.pinned, ["old"]);
        let row = &reopened.threads["old"].shelf;
        assert_eq!(row.pin_rank, Some(3));
        assert_eq!(row.active_rank, None);
        assert_eq!(
            row.idle_settle_resumed_at,
            Some(EpochMs::saturating_from_i64(2))
        );
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn sidebar_pin_undo_preserves_rank_and_does_not_wake_an_idle_pin() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"threads":[{
            "id":"a","title":"Old","project_name":"","messages":[],"pinned":true,
            "pin_rank":3,"settled":true,"settled_at_ms":2,"updated_at_ms":1
        }]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        assert!(ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
        let save = ui
            .take_requests()
            .into_iter()
            .find(|request| request.delay().is_none())
            .unwrap();
        assert!(ui.complete(save.run().unwrap()));
        assert!(ui.input("undo-shelf", Input::Activate));
        assert_eq!(ui.model().groups.settled, ["a"]);
        drop(ui);
        assert_eq!(fs::read_to_string(copy).unwrap(), original);
    }

    #[test]
    fn keyboard_removals_keep_metadata_with_the_surviving_rule() {
        for first_written in [false, true] {
            let dir = bruhs_os::temp::tempdir().unwrap();
            let source = dir.path().join("original");
            let copy = dir.path().join("copy");
            let original = r#"{
                "keybinding_schema":1, "keybindings":[
                    {"command":"thread.pin","key":"mod+r","token":"A"},
                    {"command":"thread.pin","key":"mod+g","token":"B"},
                    {"command":"thread.pin","key":"mod+l","token":"C"},
                    {"command":"future.raw","key":"mod+alt+3","data":"future"}],
                "threads":[{"id":"active","title":"Active","project_name":"","messages":[]}]
            }"#;
            fs::write(&source, original).unwrap();
            let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
            assert!(ui.input("settings", Input::Activate));
            assert!(ui.input("settings-keyboard", Input::Activate));
            assert!(ui.input("keyboard-list", Input::Open(0)));
            assert!(ui.input("keyboard-remove", Input::Activate));
            let first = ui.take_requests().pop().unwrap();
            let late = first_written.then(|| first.run().unwrap());
            assert!(ui.input("keyboard-list", Input::Open(0)));
            assert!(ui.input("keyboard-remove", Input::Activate));
            assert!(ui.take_requests().is_empty());
            if let Some(done) = late {
                assert!(ui.complete(done));
                finish(&mut ui);
            }
            drop(ui);
            let state: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
            assert_eq!(state["keybindings"][0]["token"], "C");
            assert_eq!(state["keybindings"][0]["key"], "mod+l");
            assert_eq!(state["keybindings"][1]["data"], "future");
            assert_eq!(fs::read_to_string(&source).unwrap(), original);
        }
    }

    #[test]
    fn keyboard_edits_survive_restart_without_rewriting_the_source() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{
            "keybindings":[{"command":"thread.pin","key":"mod+r","context_id":"preserve"},
                {"command":"future.action","key":"mod+shift+9","when":"previewOpen","future_data":23456789012345678901.23}],
            "threads":[{"id":"active","title":"Active","project_name":"","messages":[]}],
            "opaque":12345678901234567890.123
        }"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        let pin = Shortcut::character('r', false, false);
        let replacement = Shortcut::character('g', false, true);
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-keyboard", Input::Activate));
        assert!(ui.input("keyboard-search", Input::Edit("Pin thread".into())));
        assert!(ui.input("keyboard-search", Input::Activate));
        assert!(ui.input("keyboard-record", Input::Activate));
        assert!(ui.shortcut(replacement, Some("keyboard-record")));
        assert!(ui.input("keyboard-when", Input::Edit("composerFocus".into())));
        assert!(ui.input("keyboard-save", Input::Activate));
        assert!(ui.input("settings-close", Input::Activate));
        assert!(!ui.shortcut(pin, Some("draft")));
        assert!(!ui.shortcut(replacement, Some("filter")));
        assert!(ui.shortcut(replacement, Some("draft")));
        finish(&mut ui);
        let saved = fs::read_to_string(&copy).unwrap();
        assert!(saved.contains("12345678901234567890.123"));
        let state: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(state["keybinding_schema"], 1);
        assert!(saved.contains("23456789012345678901.23"));
        assert_eq!(state["keybindings"][0]["context_id"], "preserve");
        assert_eq!(state["keybindings"][1]["command"], "future.action");
        assert_eq!(state["keybindings"][0]["when"], "composerFocus");
        let mut reopened = Session::new(snapshot::open_snapshot(&copy).unwrap(), 1280., 680.);
        assert!(!reopened.shortcut(pin, Some("draft")));
        assert!(reopened.shortcut(replacement, Some("draft")));
        assert_eq!(fs::read_to_string(&source).unwrap(), original);
    }

    #[test]
    fn sidebar_pin_copy_coalesces_restoration_and_preserves_unedited_fields() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{
            "keybinding_schema":1, "keybindings":[{"command":"thread.pin","key":"mod+r"}],
            "sidebar_working_section":false,
            "threads":[
                {"id":"old","title":"Old","project_name":"","messages":[],"updated_at_ms":1,"active_rank":7,
                 "model_options":{ "future": 12345678901234567890.123 }},
                {"id":"ranked","title":"Ranked","project_name":"","messages":[],"pinned":true,"pin_rank":2,"updated_at_ms":2,"idle_settle_resumed_at":2},
                {"id":"later","title":"Later","project_name":"","messages":[],"snoozed_until_ms":4100000000000,"active_rank":4,"updated_at_ms":3,"idle_settle_resumed_at":3}
            ]
        }"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        let pin = Shortcut::character('r', false, false);
        assert_eq!(ui.model().order(), ["ranked"]);
        assert!(!ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
        assert!(ui.shortcut(pin, Some("draft")));
        assert_eq!(ui.model().order(), ["old", "ranked"]);
        assert!(ui.shortcut(pin, Some("draft")));
        assert_eq!(ui.model().order(), ["ranked", "old"]);
        assert!(ui.input("threads", Input::Open(crate::folds::SNOOZED)));
        assert!(ui.input("threads", Input::Open(2)));
        assert!(ui.shortcut(pin, Some("draft")));
        assert_eq!(ui.model().order(), ["later", "ranked", "old"]);
        let requests = ui.take_requests();
        assert_eq!(requests.len(), 2);
        for request in requests {
            assert!(ui.complete(request.run().unwrap()));
        }
        finish(&mut ui);
        assert!(ui.input("new", Input::Activate));
        let id = ui.model().current.clone();
        assert!(ui.shortcut(pin, Some("draft")));
        finish(&mut ui);
        finish(&mut ui);
        drop(ui);
        let saved = fs::read_to_string(copy).unwrap();
        assert!(saved.contains(r#"{ "future": 12345678901234567890.123 }"#));
        let reopened = snapshot::decode(saved.as_bytes(), EpochMs::now()).unwrap();
        let mut order = reopened.order();
        assert!(reopened.threads[&id].shelf.pinned);
        order.retain(|thread| *thread != id);
        assert_eq!(order, ["later", "ranked", "old"]);
        let data: Value = serde_json::from_str(&saved).unwrap();
        let threads = &data["threads"];
        assert_eq!(threads.as_array().unwrap().len(), 4);
        assert_eq!(threads[3]["id"], id);
        assert_eq!(threads[0]["idle_settle_resumed_at"], 1);
        assert!(threads[0]["active_rank"].is_null());
        assert_eq!(threads[1]["pin_rank"], 2);
        assert_eq!(threads[2]["active_rank"], 4);
        assert!(threads[2]["snoozed_until_ms"].is_null());
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn sidebar_model_effort_update_preserves_unknown_options_and_saves_new_threads() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"threads":[{"id":"a","model_id":"gpt-5.5","model_options":{"future":{"factor":12345678901234567890.123},"effort":"medium"},"title":"One","project_name":"","messages":[]}]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        assert_eq!(ui.node("effort").unwrap().control.name(), "Medium");
        assert!(ui.input("effort", Input::Activate));
        assert!(ui.input("model-options", Input::Down));
        assert!(ui.input("model-options", Input::Activate));
        assert!(ui.dismiss_dialog());
        assert!(ui.input("new", Input::Activate));
        assert!(ui.input("model", Input::Activate));
        assert!(ui.input("model-query", Input::Edit("5.4".into())));
        assert!(ui.input("model-query", Input::Activate));
        drop(ui);
        let saved = fs::read_to_string(copy).unwrap();
        assert!(saved.contains("12345678901234567890.123"));
        let parsed: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(parsed["threads"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["threads"][1]["model_id"], "gpt-5.4");
        assert_eq!(parsed["threads"][0]["model_options"]["effort"], "high");
        assert_eq!(parsed["threads"][0]["model_id"], "gpt-5.5");
    }

    #[test]
    fn sidebar_model_copy_preserves_the_source_and_other_thread_settings() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let original = r#"{"current_model":"gpt-5.5","threads":[
            {"id":"a","model_id":"gpt-5.5","model_options":{"effort":"high"},"title":"One","project_name":"","messages":[],"future":12345678901234567890.123},
            {"id":"b","model_id":"claude-sonnet-4-6","title":"Two","project_name":"","messages":[]} ]}"#;
        fs::write(&source, original).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1280., 680.);
        assert_eq!(ui.node("effort").unwrap().control.name(), "High");
        assert!(ui.input("model", Input::Activate));
        assert!(ui.input("model-query", Input::Edit("5.4".into())));
        assert!(ui.input("model-query", Input::Activate));
        assert!(ui.input("model-options", Input::Down));
        assert!(ui.input("model-options", Input::Activate));
        assert!(ui.input("favorite-model", Input::Activate));
        assert!(ui.dismiss_dialog());
        drop(ui);
        assert_eq!(fs::read_to_string(source).unwrap(), original);
        let saved = fs::read_to_string(&copy).unwrap();
        assert!(saved.contains("12345678901234567890.123"));
        let parsed: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(parsed["threads"][0]["model_id"], "gpt-5.4");
        assert_eq!(parsed["threads"][0]["model_options"]["effort"], "medium");
        assert_eq!(parsed["threads"][1]["model_id"], "claude-sonnet-4-6");
        assert_eq!(parsed["current_model"], "gpt-5.5");
        assert_eq!(parsed["favorite_models"], json!(["codex/gpt-5.4"]));
        let reopened = Session::new(snapshot::open_snapshot(&copy).unwrap(), 1280., 680.);
        assert_eq!(reopened.node("effort").unwrap().control.name(), "Medium");
    }

    #[test]
    fn sidebar_saved_prompts_copy_coalesces_and_preserves_unmodeled_data() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let opaque = r#""future":12345678901234567890123456789.001"#;
        let original = ARCHIVE.replacen('{', &format!("{{{opaque},"), 1);
        fs::write(&source, &original).unwrap();
        assert!(create_copy(&source, &source).is_err());
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
        assert!(create_copy(&source, &copy).is_err());
        assert_eq!(fs::read_to_string(&copy).unwrap(), original);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o077, 0);
        }
        stash(&mut ui, "first");
        stash(&mut ui, "second");
        stash(&mut ui, "third");
        finish(&mut ui);
        finish(&mut ui);
        assert!(ui.take_requests().is_empty());
        let data = fs::read_to_string(&copy).unwrap();
        assert!(data.contains(opaque));
        let mut saved: Value = serde_json::from_str(&data).unwrap();
        let entries = saved
            .as_object_mut()
            .unwrap()
            .remove("saved_prompts")
            .unwrap();
        assert_eq!(entries[0]["text"], "third");
        assert_eq!(entries[1]["text"], "second");
        assert_eq!(entries[2]["text"], "first");
        assert_eq!(saved, serde_json::from_str::<Value>(&original).unwrap());
        assert!(ui.input("stash", Input::Activate));
        assert!(ui.input("delete-prompt", Input::Activate));
        assert!(ui.input("saved-prompts", Input::Open(1)));
        drop(ui);
        let next = snapshot::decode(&fs::read(&copy).unwrap(), EpochMs::now()).unwrap();
        let items = next.prompts.snapshot();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "third");
        assert_eq!(items[1].text, "first");
        assert_eq!(fs::read_to_string(source).unwrap(), original);
    }

    #[test]
    fn sidebar_saved_prompts_and_navigation_round_trip_together() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        let bytes = br#"{
            "sidebar_project_filter":["linked:old:/other"],
            "sidebar_settled_open":null,
            "opaque":12345678901234567890.001,
            "threads":[
                {"id":"a","title":"A","project_name":"Alpha","project_path":"/alpha","messages":[]},
                {"id":"b","title":"B","project_name":"Beta","project_path":"/beta","settled":true,"messages":[]}
            ]
        }"#;
        fs::write(&source, bytes).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
        assert!(ui.input("threads", Input::Open(crate::folds::SETTLED)));
        stash(&mut ui, "keep this");
        assert!(ui.input("scope", Input::Activate));
        assert!(ui.input("scope-query", Input::Edit("Beta".into())));
        assert!(ui.input("scope-query", Input::Activate));
        assert_eq!(ui.model().order(), ["b"]);
        finish(&mut ui);
        drop(ui);
        let data = fs::read_to_string(&copy).unwrap();
        assert!(data.contains("12345678901234567890.001"));
        let restored = snapshot::decode(data.as_bytes(), EpochMs::now()).unwrap();
        assert!(restored.folds.settled);
        assert_eq!(restored.order(), ["b"]);
        assert_eq!(restored.prompts.snapshot()[0].text, "keep this");
        assert_eq!(fs::read(&source).unwrap(), bytes);
    }

    #[test]
    fn sidebar_saved_prompts_conflict_and_lock_contention_preserve_edits() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("original");
        let copy = dir.path().join("copy");
        fs::write(&source, ARCHIVE).unwrap();
        let mut ui = Session::new(create_copy(&source, &copy).unwrap(), 1100., 640.);
        let lock = bruhs_os::state_file::acquire_lock(&copy).unwrap();
        stash(&mut ui, "keep 🍊");
        finish(&mut ui);
        assert_eq!(fs::read_to_string(&copy).unwrap(), ARCHIVE);
        drop(lock);
        assert!(ui.input("retry-copy", Input::Activate));
        finish(&mut ui);
        assert!(fs::read_to_string(&copy).unwrap().contains("keep 🍊"));
        stash(&mut ui, "also keep");
        fs::write(&copy, "other writer").unwrap();
        finish(&mut ui);
        assert!(ui.input("retry-copy", Input::Activate));
        finish(&mut ui);
        assert_eq!(ui.model().prompts.snapshot().len(), 2);
        drop(ui);
        assert_eq!(fs::read_to_string(copy).unwrap(), "other writer");
    }

    #[test]
    fn sidebar_saved_prompts_preserve_chips_metadata_and_unicode_boundaries() {
        let entry = json!({"id":"one","at_ms":100,"text":"@file","chips":[
            {"id":"chip","start":0,"end":5,"kind":{"type":"file","path":"file"}}
        ],"extra":{"note":"kept"}});
        let mut source = json!({"threads":[{"id":"t","title":"Thread","project_name":"","messages":[]}],
            "saved_prompts":[entry]});
        let bytes = serde_json::to_vec(&source).unwrap();
        let model = snapshot::decode(&bytes, EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1024., 700.);
        ui.input("draft", Input::Edit("🍊 ".into()));
        for _ in 0..2 {
            assert!(ui.input("stash", Input::Activate));
            assert!(ui.input("saved-prompts", Input::Open(0)));
        }
        let t = &ui.model().threads["t"];
        assert_eq!(t.draft, "🍊\n@file\n@file");
        assert_ne!(t.chips[0].id, "chip");
        assert_ne!(t.chips[0].id, t.chips[1].id);
        assert_eq!(t.chips[1].start, 11);
        ui.input("draft", Input::Edit("🍊\n@changed\n@file".into()));
        ui.input("stash", Input::Activate);
        assert!(ui.input("save-prompt", Input::Activate));
        assert_eq!(ui.model().threads["t"].draft, "🍊\n@changed\n@file");
        let entries = ui.model().prompts.snapshot();
        assert_eq!(entries[0].chips.len(), 1);
        assert_eq!(entries[0].chips[0].start, 14);
        let saved: Value = serde_json::from_slice(
            &patch(
                &bytes,
                &Changes {
                    prompts: Some(entries),
                    ..Changes::default()
                },
                0,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(saved["saved_prompts"][1], entry);
        source["saved_prompts"][0]["text"] = json!("🍊x");
        source["saved_prompts"][0]["chips"][0]["start"] = json!(1);
        assert!(snapshot::decode(&serde_json::to_vec(&source).unwrap(), EpochMs::now()).is_err());
        source["saved_prompts"] = json!([entry, entry]);
        assert!(snapshot::decode(&serde_json::to_vec(&source).unwrap(), EpochMs::now()).is_err());
    }
}
