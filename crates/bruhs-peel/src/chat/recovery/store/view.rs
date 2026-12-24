use super::super::{Chat, Origin, Workspace};
use crate::{snapshot::StoredMessage, EpochMs};
use serde_json::{json, Map, Value};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Default)]
pub(super) struct View {
    pub(super) artwork: crate::projects::art::Saved,
    pub(super) checkouts: Arc<crate::dock::CheckoutList>,
    pub(super) actions: Option<Arc<crate::panel::scripts::Book>>,
    pub(super) preferred: Option<Arc<std::collections::BTreeMap<String, String>>>,
    pub(super) root: Map<String, Value>,
    pub(super) shortcuts: Option<Arc<Vec<bruhs_models::logic::keybindings::Keybinding>>>,
    pub(super) titles: std::collections::BTreeMap<String, crate::titles::Pending>,
    pub(super) origins: BTreeSet<String>,
    pub(super) pulls: crate::panel::lifecycle::Observations,
    pub(super) threads: Vec<Thread>,
}

pub(super) const KIRO_CHOICES: &str = "kiro_choices";

pub(super) struct Thread {
    pub(super) id: String,
    pub(super) fields: Map<String, Value>,
    pub(super) messages: Vec<Arc<StoredMessage>>,
    pub(super) archived: Option<(Option<EpochMs>, String)>,
}

impl View {
    pub(super) fn of(state: &Workspace) -> serde_json::Result<Self> {
        let archived: std::collections::HashMap<&str, Option<EpochMs>> = state
            .peel_archive
            .iter()
            .map(|entry| (entry.id.as_str(), entry.archived_at))
            .collect();
        let threads = state
            .threads
            .iter()
            .map(|chat| thread(state, chat, archived.get(chat.id.as_str()).copied()))
            .collect::<serde_json::Result<_>>()?;
        Ok(Self {
            root: root(state)?,
            artwork: state
                .store
                .as_ref()
                .map(|extras| extras.artwork.clone())
                .unwrap_or_default(),
            checkouts: state.project_list.clone(),
            actions: state.project_actions.clone(),
            preferred: state.thread_preferred_scripts.clone(),
            shortcuts: state.peel_shortcuts.clone(),
            titles: state
                .store
                .as_ref()
                .map(|extras| extras.titles.clone())
                .unwrap_or_default(),
            origins: state.thread_origins.keys().cloned().collect(),
            pulls: state
                .store
                .as_ref()
                .map(|extras| extras.pulls.clone())
                .unwrap_or_default(),
            threads,
        })
    }
}

fn to(value: &impl serde::Serialize) -> serde_json::Result<Value> {
    serde_json::to_value(value)
}

fn root(state: &Workspace) -> serde_json::Result<Map<String, Value>> {
    let mut root = Map::new();
    let mut put = |name: &str, value: Value| {
        root.insert(name.to_owned(), value);
    };
    put("current_model", to(&state.current_model)?);
    put("active_thread_id", to(&state.active_thread_id)?);
    put("favorite_models", to(&state.favorite_models)?);
    put("saved_prompts", to(&state.saved_prompts)?);
    let origins: Map<String, Value> = state
        .thread_origins
        .iter()
        .map(|(id, Origin::SideChat(parent))| (id.clone(), json!({ "side_chat": parent })))
        .collect();
    put("thread_origins", Value::Object(origins));
    put(
        "hidden_inline_thread_details",
        to(&state.hidden_inline_thread_details)?,
    );
    put("right_panel_width", to(&state.right_panel_width)?);
    if let Some(height) = state.terminal_drawer_height {
        put("terminal_drawer_height", to(&height)?);
    }
    put("editor_id", to(&state.editor_id)?);
    put("thread_folder_opener", to(&state.thread_folder_opener)?);
    put("chat_width", to(&state.chat_width)?);
    #[cfg(target_os = "macos")]
    if let Some(zoom) = state.zoom {
        put(
            "zoom",
            to(&(!bruhs_ui::zoom::is_default(zoom)).then_some(zoom))?,
        );
    }
    for section in ["appearance", "custom_themes"] {
        if let Some(edits) = state.theme_edits.get(section) {
            put(section, edits.clone());
        }
    }
    if let Some(prefs) = &state.browser_preferences {
        put("browser_preferences", prefs.clone());
    }
    let mut fonts = state
        .theme_edits
        .get("fonts")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(wrapping) = state.fonts {
        fonts.insert("wrap".into(), to(&wrapping.wrap)?);
    }
    if !fonts.is_empty() {
        put("fonts", Value::Object(fonts));
    }
    if let Some(prefs) = &state.thread_notifications {
        put("thread_notifications", to(prefs)?);
    }
    put(
        "task_view_mode",
        to(&state
            .task_view_mode
            .unwrap_or(bruhs_models::TaskViewMode::List)
            .as_str())?,
    );
    put(
        "health_interval",
        to(&state
            .health_interval
            .unwrap_or(crate::dock::settings::providers::DEFAULT_INTERVAL))?,
    );
    put("calendar_rail_hidden", to(&state.calendar_rail_hidden)?);
    if let Some(prefs) = &state.scheduling_preferences {
        put("scheduling_preferences", to(prefs)?);
    }
    put("day_plan_undo", to(&state.day_plan_undo)?);
    put("projects", to(&state.projects)?);
    put("project_list", to(&state.project_list)?);
    put("work_items", to(&state.work_items)?);
    put("calendar_events", to(&state.calendar_events)?);
    put("google_events", to(&state.google_events)?);
    put(
        "meeting_notes",
        Value::Array(
            state
                .meeting_notes
                .iter()
                .map(crate::dock::Agenda::note_patch)
                .collect(),
        ),
    );
    put("meeting_folders", to(&state.meeting_folders)?);
    put("recent_projects", to(&state.recent_projects)?);
    put("permission_mode", to(&state.peel_access.mode().as_str())?);
    put("quota_recoveries", to(&state.quota_recoveries)?);
    if let Some(code) = &state.peel_code {
        put("project_start_folder", to(&code.start_folder())?);
        put("clone_host_folders", to(&code.clone_host_folders)?);
        put("maintenance", json!({ "auto_pull": code.auto_pull }));
    }
    put(
        "peel",
        json!({
            "store_version": bruhs_models::logic::desktop_store::STORE_VERSION,
            "shortcuts": null,
            "voice": to(&state.peel_voice)?,
            "access": to(&state.peel_access)?,
            "code": to(&state.peel_code)?,
            "diff_viewed": to(&state.diff_viewed)?,
            "diff_collapsed": state.diff_collapsed,
            "task_linked": to(&state.task_linked)?,
            "calendar_sources": to(&state.calendar_sources)?,
        }),
    );
    if let Some(extras) = &state.store {
        extras.placement.write_root(&mut root);
        if let Some(collapsed) = &extras.collapsed {
            root.insert("labs_sidebar".into(), json!({"collapsed":collapsed}));
        }
        if let Some(flags) = extras.labs {
            root.insert("labs_flags".into(), to(&flags)?);
        }
        if let Some(enabled) = extras.suggestions {
            root.insert("task_models".into(), json!({"prompt_suggestions":enabled}));
        }
        if let Some(prefs) = extras.maintenance {
            let policy = root.entry("maintenance").or_insert_with(|| json!({}));
            policy["retention_days"] = json!(prefs.retention_days);
            policy["keep_awake"] = json!(prefs.keep_awake);
        }
        if let Some(prefs) = &extras.meetings {
            root.insert("meeting_prefs".to_owned(), to(prefs)?);
        }
        if let Some(icon) = &extras.environment_icon {
            root.insert(
                "access_preferences".into(),
                json!({ "environment_icon": icon }),
            );
        }
        if let Some(on) = extras.share_favorites {
            root.insert(
                "environment_sharing".into(),
                json!({ "share_favorite_models": on }),
            );
        }
        if let Some(links) = extras.project_links.as_ref().filter(|l| !l.is_empty()) {
            root.insert("project_links".into(), Value::Object(links.clone()));
        }
        if let Some(links) = extras.shortcut_links.as_ref().filter(|l| !l.is_empty()) {
            root.insert("shortcut_links".into(), Value::Object(links.clone()));
        }
        if let Some(roles) = &extras.roles {
            root.insert("roles".to_owned(), roles.clone());
        }
    }
    Ok(root)
}

pub(super) fn thread(
    state: &Workspace,
    chat: &Chat,
    archived: Option<Option<EpochMs>>,
) -> serde_json::Result<Thread> {
    let mut fields = Map::new();
    let mut put = |name: &str, value: Value| {
        fields.insert(name.to_owned(), value);
    };
    put("title", to(&chat.title)?);
    put("project_name", to(&chat.project_name)?);
    put("project_path", to(&chat.project_path)?);
    put("updated_at_ms", to(&chat.updated_at_ms)?);
    put("pinned", to(&chat.pinned)?);
    put("settled", to(&chat.settled)?);
    put("settled_at_ms", to(&chat.settled_at_ms)?);
    put("idle_settle_resumed_at", to(&chat.idle_settle_resumed_at)?);
    put("snoozed_until_ms", to(&chat.snoozed_until_ms)?);
    if let Some((pin, active)) = state
        .store
        .as_ref()
        .and_then(|extras| extras.ranks.get(&chat.id))
    {
        put("pin_rank", to(pin)?);
        put("active_rank", to(active)?);
    }
    put("model_id", to(&chat.model_id)?);
    put("model_options", to(&chat.model_options)?);
    put(
        KIRO_CHOICES,
        if chat.kiro_choices.is_empty() {
            json!({})
        } else {
            to(&chat.kiro_choices)?
        },
    );
    put("prompt_queue", to(&chat.prompt_queue)?);
    put("fresh_session", to(&chat.fresh_session)?);
    put("session_id", to(&chat.session_id)?);
    put(
        "session_provider",
        to(&chat.session_provider.map(|provider| provider.as_str()))?,
    );
    put("import_context", to(&chat.import_context)?);
    put("import_key", to(&chat.import_key)?);
    let own = chat.access.filter(|_| !chat.project_name.is_empty());
    put(
        "permission_mode",
        to(&own.unwrap_or(state.peel_access).mode().as_str())?,
    );
    put("project_permission_override", to(&own.is_some())?);
    put("role", to(&chat.role)?);
    put("instructions_stamp", to(&chat.instructions_stamp)?);
    put("fork", to(&chat.fork)?);
    let mut peel = Map::new();
    if archived.is_none() {
        peel.insert("draft".into(), to(&chat.peel_draft)?);
    }
    peel.insert("chips".into(), to(&chat.peel_chips)?);
    peel.insert("files".into(), to(&chat.peel_files)?);
    peel.insert("edit".into(), to(&chat.peel_edit)?);
    peel.insert("model".into(), to(&chat.peel_model)?);
    peel.insert("thread_access".into(), to(&chat.thread_access)?);
    peel.insert("desktop_history".into(), to(&chat.desktop_history)?);
    put("peel", Value::Object(peel));
    if let Some(extras) = &state.store {
        extras.placement.write_thread(&chat.id, &mut fields);
    }
    Ok(Thread {
        id: chat.id.clone(),
        fields,
        messages: chat.messages.clone(),
        archived: archived.map(|at| (at, chat.peel_draft.clone())),
    })
}

pub(super) fn message(message: &StoredMessage) -> serde_json::Result<Map<String, Value>> {
    let Value::Object(mut fields) = to(message)? else {
        return Err(serde::ser::Error::custom("a message is an object"));
    };
    if fields
        .remove("local_only")
        .is_some_and(|value| value == Value::Bool(true))
    {
        fields.insert("peel".into(), json!({ "local_only": true }));
    }
    Ok(fields)
}
