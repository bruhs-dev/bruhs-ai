use super::super::{valid_chips, Conversation, Live};
use crate::{
    chat::{files::Saved, queued::SavedEdit, Attachments},
    projects::Project,
    EpochMs, Sidebar, Thread,
};
use bruhs_models::{
    agent::AgentProvider,
    delivery::writer_catalog::WriterCliModel,
    logic::{
        context_chip::ContextChip,
        desktop_store::{self as shared, keys, Object, ObjectEdit, Shelf, ThreadUpsert},
        queue::{PromptQueue, QueuedPrompt},
    },
    thread_link::ThreadAccess,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::value::RawValue;
use std::{collections::HashSet, io, path::Path, sync::Arc};

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("The saved desktop workspace could not be opened: {error}"),
    )
}

fn field<T: DeserializeOwned>(object: &Object<'_>, name: &str) -> Option<T> {
    object
        .get(name)
        .filter(|value| value.get() != "null")
        .and_then(|value| serde_json::from_str(value.get()).ok())
}

pub(super) fn restore(
    initial: &mut Sidebar,
    doc: &[u8],
    owner: bool,
) -> io::Result<(Sidebar, Option<String>)> {
    let doc = std::str::from_utf8(doc).map_err(invalid)?;
    let root = Object::parse(doc).map_err(invalid)?;
    let records = shared::threads(doc).map_err(invalid)?;
    let launch = &initial.threads[&initial.current];
    let folder = launch
        .project
        .map(|_| launch.reply.project_path().to_owned());
    let saved_active: Option<String> = field(&root, keys::ACTIVE_THREAD_ID);
    let active: Vec<(&str, Option<String>, i64)> = records
        .iter()
        .filter(|record| record.shelf == Shelf::Active)
        .filter_map(|record| {
            let thread = Object::of(record.thread).ok()?;
            let name: String = field(&thread, "project_name").unwrap_or_default();
            let path = field::<String>(&thread, "project_path").filter(|_| !name.is_empty());
            let updated = field::<i64>(&thread, "updated_at_ms").unwrap_or_default();
            Some((record.id.as_str(), path, updated))
        })
        .collect();
    let candidates = active
        .iter()
        .filter(|(_, path, _)| folder.is_none() || path == &folder);
    let chosen = candidates
        .clone()
        .find(|(id, _, _)| saved_active.as_deref() == Some(*id))
        .or_else(|| {
            if folder.is_some() {
                candidates.max_by_key(|(_, _, updated)| *updated)
            } else {
                active.first()
            }
        })
        .map(|(id, _, _)| (*id).to_owned());
    let (text, selected, injected) = match chosen {
        Some(id) => (doc.to_owned(), id, None),
        None => {
            let id = initial.current.clone();
            let mut edit = ObjectEdit::new();
            let launch = &initial.threads[&id];
            edit.set_value("title", &launch.title)
                .and_then(|e| e.set_value("project_name", &initial.project_name(launch)))
                .and_then(|e| e.set_value("project_path", &launch.reply.project_path()))
                .and_then(|e| e.set_value("model_id", &launch.model.id))
                .and_then(|e| e.set_value("updated_at_ms", &launch.updated_at_ms))
                .and_then(|e| e.set_value(keys::MESSAGES, &[(); 0]))
                .map_err(invalid)?;
            let upsert = ThreadUpsert {
                id: id.clone(),
                edit,
                insert: shared::Insert::Back,
            };
            let text = shared::upsert_threads(doc, &[upsert]).map_err(invalid)?;
            (text, id.clone(), Some(id))
        }
    };
    let (mut sidebar, metadata) =
        crate::snapshot::decode_selecting(text.as_bytes(), EpochMs::now(), Some(&selected))?;
    let root = Object::parse(&text).map_err(invalid)?;
    let saved = shared::threads(&text).map_err(invalid)?;
    let mut live = initial.live.take().expect("live");
    live.formatting.plain = field(&root, "composer_rich_text") == Some(false);
    live.send_shortcut = field(&root, "send_shortcut").unwrap_or_default();
    live.follow_up_steer = field::<String>(&root, "follow_up").as_deref() == Some("steer");
    sidebar.titles.instructions = field(&root, "title_instructions").unwrap_or_default();
    sidebar.titles.scoped = field(&root, "title_instructions_by_project").unwrap_or_default();
    sidebar.models.initial = initial.models.initial.clone();
    sidebar.models.load = initial.models.load.take();
    if live.general_home.is_none() {
        live.general_home = bruhs_os::home_dir()
            .and_then(|home| Project::from_directory(&home).ok())
            .map(|home| home.path);
    }
    for thread in sidebar
        .threads
        .values_mut()
        .chain(sidebar.archive.threads.values_mut())
    {
        if thread.project.is_none() {
            thread.reply.set_project_path(live.general_home.clone());
        }
    }
    for project in &sidebar.projects {
        let path = Path::new(&project.path);
        if !project.path.is_empty()
            && !Project::from_directory(path).is_ok_and(|p| p.path == project.path)
        {
            live.unavailable.insert(project.path.clone());
        }
    }
    let blob = present(root.get(keys::PEEL))
        .and_then(|blob| Object::of(blob).ok())
        .map(|blob| RootBlob::read(&blob))
        .unwrap_or_default();
    live.context.idle = field::<String>(&root, "compact_idle")
        .as_deref()
        .map(bruhs_models::logic::compact::IdleSummary::parse)
        .unwrap_or_default();
    live.access = blob.access.map_or_else(
        || crate::model_picker::Access::from_mode(metadata.permissions),
        crate::model_picker::Access::sanitized,
    );
    live.roles = crate::chat::roles::Settings::read(
        field(&root, "roles"),
        field::<String>(&root, "claude_autocompact").as_deref(),
        field::<String>(&root, "claude_effort").as_deref(),
        field(&root, "project_defaults"),
    );
    let mut quota: std::collections::BTreeMap<String, crate::chat::quota::Recovery> =
        field::<std::collections::BTreeMap<String, Box<RawValue>>>(&root, "quota_recoveries")
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(id, raw)| Some((id, serde_json::from_str(raw.get()).ok()?)))
            .collect();
    for record in saved {
        if let Ok(object) = Object::of(record.thread) {
            let recovery = quota.remove(&record.id);
            overlay(&mut sidebar, &mut live, &record.id, &object, recovery);
        }
    }
    blob.apply(&mut sidebar);
    crate::chat::placement::saved::load(&root, &mut live.places, &mut sidebar.dock.code.worktrees);
    if let Some(width) = field::<f64>(&root, "right_panel_width").filter(|width| {
        width.is_finite() && *width >= bruhs_models::logic::layout::RIGHT_PANEL_MIN_WIDTH
    }) {
        sidebar.panel.preferred_width = Some(width);
    }
    sidebar.panel.folder_opener = field(&root, "thread_folder_opener");
    sidebar.dock.labs.flags = if present(root.get("labs_flags")).is_some() {
        field(&root, "labs_flags")
    } else {
        Some(Default::default())
    };
    sidebar.dock.simlock_hosts = sidebar.dock.labs.flags.is_some_and(|p| p.simlock_hosts);
    sidebar.dock.labs.suggestions = if present(root.get("task_models")).is_some() {
        field::<bruhs_models::roles::TaskModels>(&root, "task_models").map(|p| {
            sidebar.dock.labs.suggestion_model = p.suggestion_model;
            p.prompt_suggestions
        })
    } else {
        Some(true)
    };
    sidebar.dock.environments.icon = saved_environment_icon(&root);
    sidebar.dock.environments.saved = saved_sharing(&root);
    sidebar.dock.maintenance.loaded = true;
    sidebar.dock.maintenance.prefs = if present(root.get("maintenance")).is_some() {
        field(&root, "maintenance")
    } else {
        Some(Default::default())
    };
    sidebar.dock.meetings.loaded = true;
    sidebar.dock.meetings.prefs = if present(root.get("meeting_prefs")).is_some() {
        field(&root, "meeting_prefs")
    } else {
        Some(Arc::default())
    };
    #[derive(serde::Deserialize)]
    struct Browser {
        auto_show_floating_preview: Option<bool>,
    }
    sidebar.panel.scripts.suppress_preview = present(root.get("browser_preferences")).is_some()
        && field::<Browser>(&root, "browser_preferences")
            .is_none_or(|prefs| prefs.auto_show_floating_preview == Some(false));
    let actions = field(&root, "project_actions");
    let preferred = field(&root, "thread_preferred_scripts");
    sidebar.panel.scripts.invalid = (actions.is_none()
        && present(root.get("project_actions")).is_some())
        || (preferred.is_none() && present(root.get("thread_preferred_scripts")).is_some());
    sidebar.panel.scripts.restore(actions, preferred);
    sidebar.panel.editor_id =
        field(&root, "editor_id").or_else(|| sidebar.panel.folder_opener.clone());
    if present(root.get("thread_notifications")).is_some() {
        let prefs = sidebar.alerts.prefs;
        sidebar.set_alert_preferences(prefs);
    }
    if let Some(folder) = &folder {
        if let Some(index) = sidebar.projects.iter().position(|p| &p.path == folder) {
            sidebar.scope.clear();
            sidebar.scope.insert(index);
        }
    }
    sidebar.panel.lifecycle = Some(crate::panel::lifecycle::State::restore(&root, owner));
    sidebar.compact_detail = true;
    sidebar.live = Some(live);
    if let Some(id) = &injected {
        let access = sidebar.project_default_access(sidebar.threads[id].project);
        let thread = sidebar.threads.get_mut(id).expect("injected thread");
        thread.access_override = access;
    }
    if owner {
        if let Some(saved) = root
            .get("title_requests")
            .and_then(|raw| serde_json::from_str(raw.get()).ok())
        {
            sidebar.restore_titles(saved);
        }
    }
    sidebar.refresh_shelves();
    Ok((sidebar, injected))
}

fn saved_environment_icon(root: &Object<'_>) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Saved {
        environment_icon: Option<String>,
    }
    let default = || Some(crate::dock::settings::environments::DEFAULT_ICON.to_owned());
    if present(root.get("access_preferences")).is_none() {
        return default();
    }
    field::<Saved>(root, "access_preferences")?
        .environment_icon
        .or_else(default)
}

fn saved_sharing(root: &Object<'_>) -> crate::dock::settings::environments::linking::Saved {
    #[derive(serde::Deserialize)]
    struct Sharing {
        #[serde(default)]
        share_favorite_models: bool,
    }
    let mut saved = crate::dock::settings::environments::linking::Saved::default();
    if present(root.get("environment_sharing")).is_some() {
        saved.favorites =
            field::<Sharing>(root, "environment_sharing").map(|s| s.share_favorite_models);
    }
    for (name, links) in [
        ("project_links", &mut saved.projects),
        ("shortcut_links", &mut saved.shortcuts),
    ] {
        if present(root.get(name)).is_some() {
            *links = field::<serde_json::Map<_, _>>(root, name)
                .filter(|links| links.get("hosts").is_none_or(serde_json::Value::is_array));
        }
    }
    saved
}

fn present(value: Option<&RawValue>) -> Option<&RawValue> {
    value.filter(|value| value.get() != "null")
}

#[derive(Default)]
struct RootBlob {
    shortcuts: Option<Vec<bruhs_models::logic::keybindings::Keybinding>>,
    voice: Option<crate::chat::VoiceSettings>,
    access: Option<crate::model_picker::Access>,
    code: Option<crate::chat::CodePreferences>,
    diff_viewed: Option<Arc<bruhs_models::logic::review::ViewedBook>>,
    diff_collapsed: bool,
    task_linked: Vec<String>,
    calendar_sources: Option<Arc<crate::dock::inbox::CalendarSources>>,
}

impl RootBlob {
    fn read(blob: &Object<'_>) -> Self {
        use keys::root;
        Self {
            shortcuts: field(blob, root::SHORTCUTS),
            voice: field(blob, root::VOICE),
            access: field(blob, root::ACCESS),
            code: field(blob, root::CODE),
            diff_viewed: field(blob, root::DIFF_VIEWED),
            diff_collapsed: field(blob, root::DIFF_COLLAPSED).unwrap_or_default(),
            task_linked: field(blob, root::TASK_LINKED).unwrap_or_default(),
            calendar_sources: field(blob, root::CALENDAR_SOURCES),
        }
    }

    fn apply(self, sidebar: &mut Sidebar) {
        if let Some(saved) = self.shortcuts {
            let rules = bruhs_models::logic::keybindings::fill_new_defaults(
                &saved,
                sidebar.keybindings.rules(),
            );
            sidebar.keybindings = crate::dock::keyboard::Shortcuts::custom(rules);
        }
        if self.voice.is_some() {
            sidebar.dock.voice.restore(self.voice);
        }
        if self.code.is_some() {
            sidebar.dock.code.restore(self.code);
        }
        if let Some(viewed) = self.diff_viewed {
            sidebar.panel.viewed = viewed;
        }
        sidebar.panel.collapsed = self.diff_collapsed;
        for id in self.task_linked {
            if sidebar.threads.contains_key(&id) || sidebar.archive.threads.contains_key(&id) {
                sidebar.task_linked.insert(id);
            }
        }
        if let Some(sources) = self.calendar_sources {
            sidebar
                .dock
                .inbox
                .restore(sources, &mut sidebar.dock.agenda);
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ThreadBlob {
    draft: Option<String>,
    chips: Vec<ContextChip>,
    files: Vec<Saved>,
    edit: Option<SavedEdit>,
    model: Option<Arc<WriterCliModel>>,
    thread_access: Option<ThreadAccess>,
    desktop_history: bool,
}

fn thread_mut<'a>(sidebar: &'a mut Sidebar, id: &str) -> Option<&'a mut Thread> {
    if sidebar.threads.contains_key(id) {
        sidebar.threads.get_mut(id)
    } else {
        sidebar.archive.threads.get_mut(id)
    }
}

fn session(id: Option<String>, owner: Option<String>) -> (Option<String>, Option<AgentProvider>) {
    match (id, owner.and_then(|owner| owner.parse().ok())) {
        (Some(id), Some(owner)) if !id.is_empty() => (Some(id), Some(owner)),
        _ => (None, None),
    }
}

fn overlay(
    sidebar: &mut Sidebar,
    live: &mut Live,
    id: &str,
    saved: &Object<'_>,
    quota: Option<crate::chat::quota::Recovery>,
) {
    let blob: ThreadBlob = field(saved, keys::PEEL).unwrap_or_default();
    let (session, owner) = session(field(saved, "session_id"), field(saved, "session_provider"));
    let mut queued = HashSet::new();
    let queue: Vec<QueuedPrompt> = field::<Vec<QueuedPrompt>>(saved, "prompt_queue")
        .unwrap_or_default()
        .into_iter()
        .filter(|q| {
            q.thread_id == id
                && !q.id.is_empty()
                && valid_chips(&q.text, &q.chips)
                && queued.insert(q.id.clone())
        })
        .collect();
    let fresh = field::<bool>(saved, "fresh_session").unwrap_or_default() && session.is_none();
    let inherited = field::<String>(saved, "import_context").map(Arc::<str>::from);
    let own = field::<bool>(saved, "project_permission_override").unwrap_or_default()
        && field::<String>(saved, "project_name").is_some_and(|name| !name.is_empty());
    let mut role = crate::chat::roles::Assigned::restored(
        field(saved, "role"),
        field(saved, "instructions_stamp"),
    );
    role.resolve(
        &live.roles.book,
        &field::<String>(saved, "project_name").unwrap_or_default(),
    );
    let access = own.then(|| {
        crate::model_picker::Access::from_mode(
            field::<String>(saved, "permission_mode")
                .as_deref()
                .map(bruhs_models::agent::PermissionMode::parse_lossy)
                .unwrap_or_default(),
        )
    });
    let Some(thread) = thread_mut(sidebar, id) else {
        return;
    };
    if thread.project.is_none() {
        live.places
            .restore_scratch(thread, field(saved, "project_path"));
    }
    if let Some(draft) = blob.draft {
        thread.draft = draft;
    }
    if valid_chips(&thread.draft, &blob.chips) {
        thread.chips = blob.chips;
    }
    thread.access = blob.thread_access.unwrap_or(ThreadAccess::Off);
    thread.access_override = access;
    if blob.files.len() <= bruhs_models::logic::attachments::MAX_FILES_PER_MESSAGE {
        thread.files = Attachments::restore(blob.files, live.store.as_ref());
    }
    thread.model.metadata = blob.model;
    thread.model.kiro = field(saved, "kiro_choices").unwrap_or_default();
    let edit = blob.edit.filter(|edit| {
        queued.contains(&edit.id) && valid_chips(&edit.prior_draft, &edit.prior_chips)
    });
    let mut state = Conversation {
        session,
        session_provider: owner,
        import_history: fresh,
        desktop_history: blob.desktop_history,
        inherited,
        import_key: field(saved, "import_key"),
        held: !queue.is_empty(),
        queue: PromptQueue::from_items(queue),
        role,
        ..Default::default()
    };
    state.restore_quota(quota, thread, live.access_for(thread).mode());
    state.restore_rows(id, edit, &mut live.last_queue_key);
    live.conversations.insert(thread.key, state);
}
