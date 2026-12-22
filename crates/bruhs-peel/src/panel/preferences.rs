use bruhs_models::Uuid;
use bruhs_ui::browser::BrowserPreferences;
use peel::{WebAppearance, WebOptions};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::HashSet;
use std::sync::Arc;

const INVALID: &str = "Could not read saved browser preferences.";
const PROFILE: &str = "Could not verify the saved browser profile.";

#[derive(Deserialize)]
#[serde(default)]
struct Settings<'a> {
    zoom_percent: u16,
    appearance: String,
    #[serde(deserialize_with = "viewport")]
    viewport: Option<(u16, u16)>,
    #[serde(borrow)]
    profiles: Vec<&'a RawValue>,
    default_profile: Option<Uuid>,
}

impl Default for Settings<'_> {
    fn default() -> Self {
        Self {
            zoom_percent: 100,
            appearance: "system".into(),
            viewport: None,
            profiles: Vec::new(),
            default_profile: None,
        }
    }
}

#[derive(Deserialize)]
struct Profile {
    id: Uuid,
    name: String,
}

fn object<'a, T: Deserialize<'a>>(raw: &'a RawValue) -> Result<T, &'static str> {
    if !raw.get().starts_with('{') {
        return Err(INVALID);
    }
    serde_json::from_str(raw.get()).map_err(|_| INVALID)
}

fn viewport<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<(u16, u16)>, D::Error> {
    #[derive(Deserialize)]
    #[serde(default)]
    struct Viewport {
        mode: String,
        width: u16,
        height: u16,
    }

    impl Default for Viewport {
        fn default() -> Self {
            Self {
                mode: "fill".into(),
                width: 1280,
                height: 800,
            }
        }
    }

    let view: Viewport = object(<&RawValue>::deserialize(d)?).map_err(serde::de::Error::custom)?;
    match view.mode.as_str() {
        "fill" => Ok(None),
        "responsive"
        | "iphone-se"
        | "iphone-xr"
        | "iphone-12-pro"
        | "iphone-14-pro-max"
        | "pixel-7"
        | "samsung-galaxy-s8-plus"
        | "samsung-galaxy-s20-ultra"
        | "ipad-mini"
        | "ipad-air"
        | "ipad-pro"
        | "surface-pro-7"
        | "surface-duo"
        | "galaxy-z-fold-5"
        | "asus-zenbook-fold"
        | "samsung-galaxy-a51-71"
        | "nest-hub"
        | "nest-hub-max" => Ok(Some((
            view.width.clamp(240, 7680),
            view.height.clamp(240, 7680),
        ))),
        _ => Err(serde::de::Error::custom(INVALID)),
    }
}

pub(crate) type Page = Result<(WebOptions, Arc<BrowserPreferences>), &'static str>;

pub(super) fn page(value: Option<&RawValue>) -> Page {
    let Some(raw) = value.filter(|v| v.get() != "null") else {
        return Ok((WebOptions::default(), Arc::default()));
    };
    let settings: Settings<'_> = object(raw)?;
    let appearance = match settings.appearance.as_str() {
        "system" => WebAppearance::System,
        "light" => WebAppearance::Light,
        "dark" => WebAppearance::Dark,
        _ => return Err(INVALID),
    };
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for entry in settings.profiles {
        let mut profile: Profile = object(entry)?;
        profile.name.make_ascii_lowercase();
        if profile.id.is_nil()
            || !ids.insert(profile.id)
            || profile.name.trim().is_empty()
            || profile.name.chars().count() > 80
            || profile.name.chars().any(char::is_control)
            || matches!(profile.name.as_str(), "default" | "built-in profile")
            || !names.insert(profile.name)
        {
            return Err(PROFILE);
        }
    }
    if settings
        .default_profile
        .is_some_and(|id| !ids.contains(&id))
    {
        return Err(PROFILE);
    }
    Ok((
        WebOptions {
            zoom_percent: settings.zoom_percent.clamp(50, 200),
            viewport: settings.viewport,
            profile: settings.default_profile.map(Uuid::into_bytes),
            appearance,
        },
        Arc::new(object::<BrowserPreferences>(raw)?),
    ))
}

#[cfg(target_os = "macos")]
pub(crate) fn read(path: &std::path::Path) -> Page {
    #[derive(Deserialize)]
    struct Workspace<'a> {
        #[serde(borrow)]
        browser_preferences: Option<&'a RawValue>,
    }
    bruhs_os::state_file::reject_non_file(path).map_err(|_| INVALID)?;
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((WebOptions::default(), Arc::default()))
        }
        Err(_) => return Err(INVALID),
    };
    let workspace: Workspace<'_> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    page(workspace.browser_preferences)
}

impl super::Panel {
    pub(crate) fn browser_settings(&self) -> Result<&BrowserPreferences, &'static str> {
        self.preview.options().map(|_| self.preview.prefs.as_ref())
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn track_saved_profiles(&mut self) {
        let Ok(prefs) = self.browser_settings() else {
            return;
        };
        if !prefs.profiles.is_empty() {
            self.preview.edits = Some(serde_json::json!({"profiles":prefs.profiles}));
        }
    }

    pub(crate) fn browser_edits(&self) -> Option<&serde_json::Value> {
        self.preview.edits.as_ref()
    }

    pub(crate) fn restore_browser_edits(&mut self, value: serde_json::Value) {
        if let Ok(raw) = serde_json::value::to_raw_value(&value) {
            self.restore_browser(Some(&raw));
            self.preview.edits = Some(value);
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn pending_browser(&self) -> Option<&std::path::Path> {
        self.preview.link_settings().ok().flatten()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn finish_browser_read(&mut self, page: Page) {
        if self.pending_browser().is_some() {
            self.preview.configure(page);
        }
    }

    pub(crate) fn update_browser(&mut self, prefs: BrowserPreferences) -> Result<(), &'static str> {
        let before = serde_json::to_value(self.browser_settings()?).map_err(|_| INVALID)?;
        let raw = serde_json::value::to_raw_value(&prefs).map_err(|_| INVALID)?;
        let mut diff = serde_json::to_value(&prefs).map_err(|_| INVALID)?;
        diff.as_object_mut()
            .ok_or(INVALID)?
            .retain(|k, v| before.get(k) != Some(v));
        self.preview.apply(page(Some(&raw)))?;
        self.scripts.suppress_preview = !prefs.auto_show_floating_preview;
        let writes = self
            .preview
            .edits
            .get_or_insert_with(|| serde_json::json!({}));
        writes
            .as_object_mut()
            .ok_or(INVALID)?
            .extend(diff.as_object().ok_or(INVALID)?.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<WebOptions, &'static str> {
        page(Some(serde_json::from_str(text).unwrap())).map(|p| p.0)
    }

    #[test]
    fn preview_preferences_missing_null_and_legacy_fields_use_defaults() {
        for options in [
            page(None).unwrap().0,
            read("null").unwrap(),
            read("{}").unwrap(),
            read(r#"{"engine":"google","viewport":{"mode":"fill","width":375},"default_profile":null}"#).unwrap(),
        ] {
            assert_eq!(options.zoom_percent, 100);
            assert_eq!(options.viewport, None);
            assert_eq!(options.profile, None);
            assert!(matches!(options.appearance, WebAppearance::System));
        }
    }

    #[test]
    fn preview_preferences_use_selected_profile_bytes_and_saved_preset_dimensions() {
        let options = read(
            r#"{
            "zoom_percent":125,"appearance":"dark",
            "viewport":{"mode":"iphone-12-pro","width":844,"height":390},
            "profiles":[
                {"name":"Private","id":"cafe0000-0123-4567-8989-123456789abc"},
                {"name":"Work","id":"abcdef01-2345-4678-9abc-def123456789"}
            ],
            "default_profile":"abcdef01-2345-4678-9abc-def123456789"
        }"#,
        )
        .unwrap();
        assert_eq!(
            options.profile,
            Some(0xabcd_ef01_2345_4678_9abc_def1_2345_6789_u128.to_be_bytes())
        );
        assert_eq!(options.viewport, Some((844, 390)));
        assert_eq!(options.zoom_percent, 125);
        assert!(matches!(options.appearance, WebAppearance::Dark));
    }

    #[test]
    fn preview_preferences_clamp_zoom_and_viewport_like_desktop() {
        let small = read(r#"{"zoom_percent":0,"appearance":"light","viewport":{"mode":"responsive","width":1,"height":9000}}"#).unwrap();
        assert_eq!(small.zoom_percent, 50);
        assert!(matches!(small.appearance, WebAppearance::Light));
        assert_eq!(small.viewport, Some((240, 7680)));
        let large = read(r#"{"zoom_percent":201,"viewport":{"mode":"nest-hub-max"}}"#).unwrap();
        assert_eq!(large.zoom_percent, 200);
        assert_eq!(large.viewport, Some((1280, 800)));
    }

    #[test]
    fn preview_preferences_reject_malformed_values_and_ambiguous_profiles() {
        for invalid in [
            "[]",
            r#"{"viewport":[]}"#,
            r#"{"viewport":null}"#,
            r#"{"viewport":{"mode":"unknown"}}"#,
            r#"{"appearance":"blue"}"#,
            r#"{"zoom_percent":"100"}"#,
            r#"{"default_profile":"invalid"}"#,
            r#"{"default_profile":"abcdef01-2345-4678-9abc-def123456789"}"#,
            r#"{"profiles":[{"id":"00000000-0000-0000-0000-000000000000","name":"Nil"}],"default_profile":"00000000-0000-0000-0000-000000000000"}"#,
            r#"{"profiles":[{"id":"abcdef01-2345-4678-9abc-def123456789"}]}"#,
            r#"{"profiles":[{"id":"abcdef01-2345-4678-9abc-def123456789","name":"A"},{"id":"ABCDEF01-2345-4678-9ABC-DEF123456789","name":"B"}],"default_profile":"abcdef01-2345-4678-9abc-def123456789"}"#,
            r#"{"profiles":[{"id":"abcdef01-2345-4678-9abc-def123456789","name":"Default"}]}"#,
            r#"{"default_profile":null,"default_profile":null}"#,
        ] {
            assert!(read(invalid).is_err(), "{invalid}");
        }
    }
}
