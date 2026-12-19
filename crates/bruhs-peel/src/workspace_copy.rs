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
        let comma = if fields.is_empty() { "" } else { "," };
        let insertion = [format!("{comma}\"{name}\":").into_bytes(), value].concat();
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
mod tests;
