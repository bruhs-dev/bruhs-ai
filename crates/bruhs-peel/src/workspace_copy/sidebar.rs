use super::{Action, Arc, Context, CopyWriter, RawValue};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn patch(
    raw: Option<&RawValue>,
    collapsed: &BTreeSet<String>,
) -> serde_json::Result<Vec<u8>> {
    let mut fields: BTreeMap<String, Box<RawValue>> = raw
        .map(|value| serde_json::from_str(value.get()))
        .transpose()?
        .unwrap_or_default();
    fields.insert(
        "collapsed".into(),
        serde_json::value::to_raw_value(collapsed)?,
    );
    serde_json::to_vec(&fields)
}

pub(super) fn preference_bytes(
    raw: Option<&RawValue>,
    edits: &serde_json::Value,
) -> serde_json::Result<Vec<u8>> {
    if edits.is_number() || edits.is_null() {
        return serde_json::to_vec(edits);
    }
    let mut fields: BTreeMap<String, Box<RawValue>> = raw
        .map(|value| serde_json::from_str::<Option<_>>(value.get()))
        .transpose()?
        .flatten()
        .unwrap_or_default();
    if let Some(edits) = edits.as_object() {
        for (name, value) in edits {
            fields.insert(name.clone(), serde_json::value::to_raw_value(value)?);
        }
    }
    serde_json::to_vec(&fields)
}

impl CopyWriter {
    pub fn save_code(&mut self, prefs: crate::chat::CodePreferences, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().code = Some(prefs);
        self.schedule(cx);
    }

    pub fn save_browser(&mut self, edits: serde_json::Value, cx: &mut Context<Action>) {
        self.pending
            .get_or_insert_default()
            .preferences
            .insert("browser_preferences", edits);
        self.schedule(cx);
    }

    pub fn save_theme(
        &mut self,
        edits: &BTreeMap<String, serde_json::Value>,
        cx: &mut Context<Action>,
    ) {
        let preferences = &mut self.pending.get_or_insert_default().preferences;
        for section in ["appearance", "custom_themes", "fonts"] {
            if let Some(value) = edits.get(section) {
                let fields = preferences
                    .entry(section)
                    .or_insert_with(|| serde_json::json!({}));
                if let (Some(old), Some(new)) = (fields.as_object_mut(), value.as_object()) {
                    old.extend(new.clone());
                }
            }
        }
        self.schedule(cx);
    }

    pub fn save_wrap(&mut self, wrap: Option<bool>, cx: &mut Context<Action>) {
        self.pending
            .get_or_insert_default()
            .preferences
            .entry("fonts")
            .or_insert_with(|| serde_json::json!({}))["wrap"] = serde_json::json!(wrap);
        self.schedule(cx);
    }

    pub fn save_terminal_height(&mut self, height: u16, cx: &mut Context<Action>) {
        self.pending
            .get_or_insert_default()
            .preferences
            .insert("terminal_drawer_height", height.into());
        self.schedule(cx);
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn save_zoom(&mut self, zoom: f32, cx: &mut Context<Action>) {
        let saved = (!bruhs_ui::zoom::is_default(zoom)).then_some(zoom);
        self.pending
            .get_or_insert_default()
            .preferences
            .insert("zoom", serde_json::json!(saved));
        self.schedule(cx);
    }

    pub fn save_width(&mut self, width: crate::details::ChatWidth, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().width = Some(width);
        self.schedule(cx);
    }

    pub fn save_alerts(&mut self, prefs: crate::alerts::Preferences, cx: &mut Context<Action>) {
        self.pending.get_or_insert_default().alerts = Some(prefs);
        self.schedule(cx);
    }

    pub(crate) fn save_folders(
        &mut self,
        collapsed: Arc<BTreeSet<String>>,
        cx: &mut Context<Action>,
    ) {
        self.pending.get_or_insert_default().collapsed = Some(collapsed);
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
}

#[cfg(feature = "test-support")]
impl CopyWriter {
    pub(crate) fn preview_bytes(&self) -> std::io::Result<String> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| std::io::Error::other("Workspace writer stopped"))?;
        if let Some(changes) = &self.pending {
            file.save(self.generation, changes)
                .map_err(std::io::Error::other)?;
        }
        std::fs::read_to_string(&file.path)
    }
}
