use super::{ProjectDefaults, Service, Settings};
use crate::Sidebar;
use bruhs_models::logic::{desktop_store::Object, run_place::WorkspaceChoice};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub(crate) struct Saved {
    root: Map<String, Value>,
    threads: HashMap<String, Map<String, Value>>,
}

fn value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

impl Saved {
    pub(crate) fn capture(sidebar: &Sidebar) -> Self {
        let mut saved = Self::default();
        if let Some(live) = &sidebar.live {
            saved.root = root(&live.places, &sidebar.dock.code.worktrees);
        }
        for (id, thread) in sidebar.threads.iter().chain(&sidebar.archive.threads) {
            let place = thread.reply.place();
            let mut fields = Map::new();
            fields.insert("run_locked".into(), Value::Bool(place.locked));
            fields.insert("worktree_path".into(), value(&place.worktree));
            fields.insert("project_settings_root".into(), value(&place.settings_root));
            fields.insert("draft_placement".into(), value(&place.draft));
            fields.insert("branch".into(), value(&thread.reply.branch()));
            saved.threads.insert(id.clone(), fields);
        }
        saved
    }

    pub(crate) fn write_root(&self, root: &mut Map<String, Value>) {
        root.extend(self.root.clone());
    }

    pub(crate) fn write_thread(&self, id: &str, fields: &mut Map<String, Value>) {
        if let Some(saved) = self.threads.get(id) {
            fields.extend(saved.clone());
        }
    }
}

fn root(places: &Service, settings: &Settings) -> Map<String, Value> {
    let projects: Map<String, Value> = places
        .projects
        .iter()
        .map(|(path, defaults)| (path.clone(), project(defaults)))
        .collect();
    let mut root = Map::new();
    let mut put = |name: &str, value: Value| {
        root.insert(name.to_owned(), value);
    };
    put(
        "run_choice",
        Value::String(
            places
                .run_choice
                .map(WorkspaceChoice::as_str)
                .unwrap_or_default()
                .into(),
        ),
    );
    put("previous_worktree", value(&places.previous));
    if !projects.is_empty() {
        put("project_defaults", Value::Object(projects));
    }
    put(
        "worktree_prefs",
        value(&(settings.prefs != Default::default()).then_some(settings.prefs)),
    );
    put("branch_naming", value(&settings.naming));
    put(
        "cleanup_deleted_worktrees",
        Value::Bool(settings.cleanup_deleted),
    );
    put("cleanup_keep_when", value(&settings.keep_when));
    put("worktree_retention", value(&settings.retention));
    put("pending_scratch_cleanups", value(&places.cleanup.scratch));
    put(
        "pending_worktree_cleanups",
        Value::Array(places.cleanup.pending.clone()),
    );
    root
}

const PROJECT_KEYS: [&str; 10] = [
    "placement",
    "cleanup_mode",
    "cleanup_deleted_worktrees",
    "cleanup_keep_when",
    "worktree_retention",
    "start_from_remote",
    "submodules",
    "branch_mode",
    "branch_prefix",
    "branch_instructions",
];

fn lenient<T: DeserializeOwned>(entry: &Value, name: &str) -> Option<T> {
    entry
        .get(name)
        .filter(|value| !value.is_null())
        .and_then(|value| T::deserialize(value).ok())
}

fn project_defaults(entry: &Value) -> ProjectDefaults {
    ProjectDefaults {
        placement: lenient(entry, "placement"),
        cleanup_mode: lenient(entry, "cleanup_mode"),
        cleanup_deleted_worktrees: lenient(entry, "cleanup_deleted_worktrees"),
        cleanup_keep_when: lenient(entry, "cleanup_keep_when"),
        worktree_retention: lenient(entry, "worktree_retention"),
        start_from_remote: lenient(entry, "start_from_remote"),
        submodules: lenient(entry, "submodules"),
        branch_mode: lenient(entry, "branch_mode"),
        branch_prefix: lenient(entry, "branch_prefix"),
        branch_instructions: lenient(entry, "branch_instructions"),
    }
}

fn project(defaults: &ProjectDefaults) -> Value {
    let mut fields = Map::new();
    let mut put = |name: &str, value: Value| {
        fields.insert(name.to_owned(), value);
    };
    put("placement", value(&defaults.placement));
    put("cleanup_mode", value(&defaults.cleanup_mode));
    put(
        "cleanup_deleted_worktrees",
        value(&defaults.cleanup_deleted_worktrees),
    );
    put("cleanup_keep_when", value(&defaults.cleanup_keep_when));
    put("worktree_retention", value(&defaults.worktree_retention));
    put("start_from_remote", value(&defaults.start_from_remote));
    put("submodules", value(&defaults.submodules));
    put("branch_mode", value(&defaults.branch_mode));
    put("branch_prefix", value(&defaults.branch_prefix));
    put("branch_instructions", value(&defaults.branch_instructions));
    Value::Object(fields)
}

fn field<T: DeserializeOwned>(root: &Object<'_>, name: &str) -> Option<T> {
    root.get(name)
        .filter(|raw| raw.get() != "null")
        .and_then(|raw| serde_json::from_str(raw.get()).ok())
}

pub(crate) fn load(root: &Object<'_>, places: &mut Service, settings: &mut Settings) {
    places.hide_context_after_start = field::<Value>(root, "fonts")
        .and_then(|fonts| fonts.get("hide_context_after_start")?.as_bool())
        .unwrap_or_default();
    places.run_choice = field::<String>(root, "run_choice")
        .filter(|choice| !choice.is_empty())
        .map(|choice| WorkspaceChoice::parse(&choice));
    places.previous = field(root, "previous_worktree");
    places.projects = field::<HashMap<String, Value>>(root, "project_defaults")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(path, entry)| {
            let modeled = PROJECT_KEYS
                .iter()
                .any(|name| entry.get(name).is_some_and(|value| !value.is_null()));
            modeled.then(|| (path, project_defaults(&entry)))
        })
        .collect();
    *settings = Settings {
        prefs: field(root, "worktree_prefs").unwrap_or_default(),
        naming: field(root, "branch_naming").unwrap_or_default(),
        cleanup_deleted: field(root, "cleanup_deleted_worktrees").unwrap_or_default(),
        keep_when: field(root, "cleanup_keep_when").unwrap_or_default(),
        retention: field(root, "worktree_retention").unwrap_or_default(),
    };
    places.cleanup.pending = field(root, "pending_worktree_cleanups").unwrap_or_default();
    places.cleanup.scratch = field(root, "pending_scratch_cleanups").unwrap_or_default();
}
