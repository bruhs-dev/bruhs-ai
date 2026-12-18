use super::*;
use bruhs_models::theme::{self, Mode, Ramps, Role};
use bruhs_ui::theme::{Palette, ThemeMode};
use serde_json::Value;

pub(super) const MAX_THEME_BYTES: usize = 262_144;

pub(super) type ThemeFile = theme::Theme;
pub(super) type Colors = theme::Tokens;

pub(super) use theme::identifier;

pub(super) fn reference(mode: Mode) -> Ramps {
    (*ThemeFamily::Bruhs.palette(mode.into())).into()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct InstalledTheme {
    pub(super) file: ThemeFile,
    palettes: BTreeMap<ThemeMode, InstalledPalette>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InstalledPalette {
    pub(super) palette: Palette,
    pub(super) images: super::background::Styles,
    pub(super) roles: bruhs_ui::theme::ColorRoles,
}

impl Serialize for InstalledTheme {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.file.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for InstalledTheme {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::load(value)
            .map(|(theme, _)| theme)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedLibrary")]
pub(in crate::views::workspace) struct ThemeLibrary {
    pub(super) themes: Vec<Arc<InstalledTheme>>,
    pub(super) light: Option<String>,
    pub(super) dark: Option<String>,
    #[serde(skip)]
    migrated: bool,
}

// Recover the rest of the workspace even when an individual saved theme is damaged.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedLibrary {
    themes: Vec<Value>,
    light: Option<String>,
    dark: Option<String>,
}

impl From<SavedLibrary> for ThemeLibrary {
    fn from(saved: SavedLibrary) -> Self {
        let mut library = Self::default();
        for value in saved.themes {
            match InstalledTheme::load(value) {
                Ok((theme, migrated)) if library.find(&theme.file.id).is_none() => {
                    library.migrated |= migrated;
                    library.themes.push(Arc::new(theme));
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "Ignoring an invalid saved theme"),
            }
        }
        for (mode, id) in [
            (ThemeMode::Light, saved.light),
            (ThemeMode::Dark, saved.dark),
        ] {
            if id
                .as_deref()
                .and_then(|id| library.find(id))
                .and_then(|t| t.palette(mode))
                .is_some()
            {
                library.select(mode, id);
            }
        }
        library
    }
}

impl ThemeLibrary {
    /// Preserve install order, placing each collection at its first member.
    pub(super) fn card_groups(&self) -> Vec<Vec<Arc<InstalledTheme>>> {
        let mut groups = Vec::new();
        let mut positions = BTreeMap::new();
        for t in &self.themes {
            let index = match t.file.collection() {
                Some(id) => *positions.entry(id).or_insert(groups.len()),
                None => groups.len(),
            };
            if index == groups.len() {
                groups.push(Vec::new());
            }
            groups[index].push(t.clone());
        }
        groups
    }

    pub(super) fn collection(&self, id: &str) -> Vec<Arc<InstalledTheme>> {
        self.themes
            .iter()
            .filter(|t| t.file.collection() == Some(id))
            .cloned()
            .collect()
    }

    pub(super) fn replace_collection(
        &mut self,
        id: &str,
        expected: &[Arc<InstalledTheme>],
        incoming: Vec<Arc<InstalledTheme>>,
    ) -> Result<(), String> {
        if self.collection(id) != expected {
            return Err(
                "Bruhs kept your newer theme changes. Review them before updating again.".into(),
            );
        }
        if incoming.is_empty()
            || incoming.iter().any(|t| {
                t.file.collection() != Some(id)
                    || self
                        .find(&t.file.id)
                        .is_some_and(|old| old.file.collection() != Some(id))
            })
        {
            return Err("One of these theme IDs already belongs to another theme.".into());
        }
        let at = self
            .themes
            .iter()
            .position(|t| t.file.collection() == Some(id))
            .unwrap_or(self.themes.len());
        self.themes.retain(|t| t.file.collection() != Some(id));
        self.themes.splice(at..at, incoming);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            if self
                .selection(mode)
                .is_some_and(|id| self.find(id).and_then(|t| t.palette(mode)).is_none())
            {
                self.select(mode, None);
            }
        }
        Ok(())
    }

    pub(in crate::views::workspace) fn empty(&self) -> bool {
        self.themes.is_empty()
    }
    pub(in crate::views::workspace) fn has_selection(&self) -> bool {
        self.light.is_some() || self.dark.is_some()
    }
    pub(in crate::views::workspace) fn reset_selection(&mut self) {
        self.light = None;
        self.dark = None;
    }
    pub(super) fn find(&self, id: &str) -> Option<&Arc<InstalledTheme>> {
        self.themes.iter().find(|theme| theme.file.id == id)
    }
    pub(super) fn selection(&self, mode: ThemeMode) -> Option<&str> {
        match mode {
            ThemeMode::Light => self.light.as_deref(),
            ThemeMode::Dark => self.dark.as_deref(),
        }
    }
    pub(super) fn select(&mut self, mode: ThemeMode, id: Option<String>) {
        match mode {
            ThemeMode::Light => self.light = id,
            ThemeMode::Dark => self.dark = id,
        }
    }
    pub(super) fn forget_selection(&mut self, id: &str) {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            if self.selection(mode) == Some(id) {
                self.select(mode, None);
            }
        }
    }
}

impl ThemeLibrary {
    pub(in crate::views::workspace) fn migrated(&self) -> bool {
        self.migrated
    }
}

pub(super) fn native_palette(
    mode: ThemeMode,
    colors: &Colors,
    file: &ThemeFile,
) -> Result<InstalledPalette, String> {
    if colors.is_empty() {
        return Err("Set at least one color in each mode.".into());
    }
    let mut parsed: BTreeMap<String, [u8; 4]> = theme::parse_tokens(colors)
        .into_iter()
        .map(|(role, rgba)| (role.id().to_owned(), rgba))
        .collect();
    if parsed.len() != colors.len() {
        return Err("Use CSS colors for every role.".into());
    }
    let applied = super::stylesheet::apply(
        &file.css,
        mode,
        file.earlier_css_variables
            .get(&mode.into())
            .unwrap_or(&BTreeMap::new()),
        &mut parsed,
    );
    let images = applied.images;
    let roles = Role::ALL
        .into_iter()
        .filter_map(|role| Some((role, *parsed.get(role.id())?)))
        .collect();
    let mut palette: Palette = theme::resolve(&roles, &reference(mode.into())).into();
    let canvas = theme::color::Rgb::hex(palette.surface[0]);
    let primary = palette.text[0];
    let reads = |ink: u32| theme::color::Rgb::hex(ink).contrast(canvas) >= 4.5;
    for role in applied.inks_to_keep_readable {
        let ink = match role.slot() {
            Some(theme::Slot::Text(i)) => &mut palette.text[i],
            Some(theme::Slot::Accent(i)) => &mut palette.accent[i],
            _ => continue,
        };
        if !reads(*ink) && reads(primary) {
            *ink = primary;
        }
    }
    Ok(InstalledPalette {
        images,
        palette,
        roles: Arc::new(parsed),
    })
}

impl TryFrom<ThemeFile> for InstalledTheme {
    type Error = String;
    fn try_from(mut file: ThemeFile) -> Result<Self, String> {
        file.validate()?;
        let palettes = file
            .modes
            .iter()
            .map(|(&mode, colors)| {
                let mode = ThemeMode::from(mode);
                Ok((mode, native_palette(mode, colors, &file)?))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self { file, palettes })
    }
}

impl InstalledTheme {
    pub(super) fn load(value: Value) -> Result<(Self, bool), String> {
        let loaded = ThemeFile::read_value(value, reference)?;
        Ok((Self::try_from(loaded.theme)?, loaded.migrated))
    }

    pub(super) fn relabel(&self, name: String) -> Option<Self> {
        let mut file = self.file.clone();
        file.name = name;
        file.id.clear();
        file.collection = None;
        Self::try_from(file).ok()
    }

    pub(super) fn keep_collection(&mut self, previous: &Self) {
        if let Some(collection) = &previous.file.collection {
            self.file.collection = Some(collection.clone());
        }
    }

    pub(super) fn installed_palette(&self, mode: ThemeMode) -> Option<&InstalledPalette> {
        self.palettes.get(&mode)
    }
    pub(super) fn palette(&self, mode: ThemeMode) -> Option<&Palette> {
        self.palettes.get(&mode).map(|p| &p.palette)
    }
    pub(super) fn parse(json: &str) -> Result<Self, String> {
        if json.len() > MAX_THEME_BYTES {
            return Err("Theme files must be 256 KiB or smaller.".into());
        }
        let vscode_json_with_comments_and_trailing_commas: Value =
            parse_jsonc(json).map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
        if super::vscode::recognizes(&vscode_json_with_comments_and_trailing_commas) {
            return Self::try_from(super::vscode::convert(
                &vscode_json_with_comments_and_trailing_commas,
            )?);
        }
        let strict_bruhs_json: Value =
            serde_json::from_str(json).map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
        Self::load(strict_bruhs_json).map(|(theme, _)| theme)
    }
    pub(super) fn json(&self) -> String {
        self.file.json()
    }
}

pub(super) trait FileExt {
    fn css(&self) -> &str;
    fn set_css(&mut self, css: &str);
    fn managed(&self) -> bool;
    fn collection(&self) -> Option<&str>;
    fn collection_label(&self) -> Option<&str>;
    fn set_collection(&mut self, id: &str, label: &str);
    fn single(id: String, name: String, mode: ThemeMode, colors: Colors) -> Self;
    fn duplicate(&self) -> Self;
    fn copy_name(&self) -> String;
    fn colors_for(&self, mode: ThemeMode) -> Option<&Colors>;
    fn set_colors(&mut self, mode: ThemeMode, colors: Colors);
    fn modes_present(&self) -> Vec<ThemeMode>;
    fn seed(name: &str, light: &Palette, dark: &Palette) -> Self;
}

impl FileExt for ThemeFile {
    fn css(&self) -> &str {
        &self.css
    }

    fn set_css(&mut self, css: &str) {
        self.css = if css.trim().is_empty() {
            String::new()
        } else {
            css.to_owned()
        };
    }

    fn managed(&self) -> bool {
        self.managed
    }

    fn collection(&self) -> Option<&str> {
        self.collection.as_ref().map(|c| c.id.as_str())
    }

    fn collection_label(&self) -> Option<&str> {
        self.collection.as_ref().map(|c| c.label.as_str())
    }

    fn set_collection(&mut self, id: &str, label: &str) {
        self.collection = Some(theme::Collection {
            id: id.into(),
            label: label.into(),
        });
    }

    fn single(id: String, name: String, mode: ThemeMode, colors: Colors) -> Self {
        Self {
            id,
            ..Self::new(name, BTreeMap::from([(mode.into(), colors)]))
        }
    }

    fn duplicate(&self) -> Self {
        let mut file = self.clone();
        file.name = self.copy_name();
        file.id.clear();
        file.collection = None;
        file.managed = false;
        file
    }

    fn copy_name(&self) -> String {
        let mut prefix = String::new();
        let mut length = 0;
        for ch in self.name.chars() {
            length += ch.len_utf16();
            if length > 43 {
                break;
            }
            prefix.push(ch);
        }
        format!("{prefix} copy")
    }

    fn colors_for(&self, mode: ThemeMode) -> Option<&Colors> {
        self.modes.get(&mode.into())
    }

    fn set_colors(&mut self, mode: ThemeMode, colors: Colors) {
        self.modes.insert(mode.into(), colors);
    }

    fn modes_present(&self) -> Vec<ThemeMode> {
        self.modes.keys().map(|&mode| mode.into()).collect()
    }

    fn seed(name: &str, light: &Palette, dark: &Palette) -> Self {
        let colors = |p: &Palette| {
            Role::ALL
                .into_iter()
                .filter_map(|role| {
                    let value = match role.slot()? {
                        theme::Slot::Surface(i) => p.surface[i],
                        theme::Slot::Text(i) => p.text[i],
                        theme::Slot::Accent(i) => p.accent[i],
                    };
                    Some((role, format!("#{value:06x}")))
                })
                .collect()
        };
        Self {
            id: identifier(name),
            ..Self::new(
                name,
                BTreeMap::from([(Mode::Light, colors(light)), (Mode::Dark, colors(dark))]),
            )
        }
    }
}

/// Parse JSON with optional UTF-8 BOM, `//` and `/* */` comments, and trailing
/// commas before `}` or `]` (VS Code theme / extension manifest format).
pub(super) fn parse_jsonc<T: serde::de::DeserializeOwned>(
    input: &str,
) -> Result<T, serde_json::Error> {
    let stripped = strip_jsonc(input);
    serde_json::from_str(&stripped)
}

fn strip_jsonc(input: &str) -> String {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let bytes = input.as_bytes();
    let len = bytes.len();
    // Pass 1: strip // and /* ... */ comments while preserving string literals.
    let mut no_comments = Vec::with_capacity(len);
    let mut i = 0;
    while i < len {
        match bytes[i] {
            b'"' => {
                no_comments.push(b'"');
                i += 1;
                while i < len {
                    let b = bytes[i];
                    no_comments.push(b);
                    i += 1;
                    if b == b'\\' && i < len {
                        no_comments.push(bytes[i]);
                        i += 1;
                    } else if b == b'"' {
                        break;
                    }
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'/' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        no_comments.push(b'\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(len);
            }
            b => {
                no_comments.push(b);
                i += 1;
            }
        }
    }

    // Pass 2: drop trailing commas immediately preceding `}` or `]` outside strings.
    let mut out = Vec::with_capacity(no_comments.len());
    let mut j = 0;
    while j < no_comments.len() {
        match no_comments[j] {
            b'"' => {
                out.push(b'"');
                j += 1;
                while j < no_comments.len() {
                    let b = no_comments[j];
                    out.push(b);
                    j += 1;
                    if b == b'\\' && j < no_comments.len() {
                        out.push(no_comments[j]);
                        j += 1;
                    } else if b == b'"' {
                        break;
                    }
                }
            }
            b',' => {
                let mut k = j + 1;
                while k < no_comments.len() && no_comments[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < no_comments.len() && matches!(no_comments[k], b'}' | b']') {
                    j += 1;
                } else {
                    out.push(b',');
                    j += 1;
                }
            }
            b => {
                out.push(b);
                j += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        parse_jsonc, FileExt as _, InstalledTheme, Role, ThemeFamily, ThemeFile, ThemeLibrary,
        ThemeMode,
    };

    #[test]
    fn theme_input_edits_leave_hover_colors_alone() {
        let hover = |fill: &str| {
            let json = serde_json::json!({
                "bruhs-theme": 1, "name": "Sea",
                "modes": {"dark": {"field": fill, "surface-strong": "#357084"}}
            });
            let theme = InstalledTheme::parse(&json.to_string()).unwrap();
            let restored = InstalledTheme::parse(&theme.json()).unwrap();
            assert_eq!(
                restored.file.colors_for(ThemeMode::Dark).unwrap()[&Role::Field],
                fill
            );
            restored.palette(ThemeMode::Dark).unwrap().surface[4]
        };
        assert_eq!(
            hover("#aaffaa"),
            hover("#111111"),
            "changing the input fill changed hover colors"
        );
        assert_eq!(hover("#aaffaa"), 0x357084);
    }

    #[test]
    fn theme_css_roles_survive_export_without_replacing_saved_swatches() {
        let light = ThemeFamily::Grove.palette(ThemeMode::Light);
        let dark = ThemeFamily::Grove.palette(ThemeMode::Dark);
        let mut file = ThemeFile::seed("Orchard", light, dark);
        let css = r#"
            :root {
                --bruhs-palette: roles;
                --role-canvas: #fafafa;
                --role-surface: #ebebeb;
                --role-surface-card: #ffffff;
                --role-text: #121212;
                --role-text-secondary: #404040;
                --role-text-tertiary: #525252;
                --role-accent: #015947;
                --role-accent-fill: #003a33;
                --role-accent-soft-text: var(--role-text);
            }
            :root.dark {
                --role-canvas: #101010;
                --role-surface: #181818;
                --role-surface-card: #282828;
                --role-text: #ededed;
                --role-text-secondary: #cfcfcf;
                --role-text-tertiary: #ababab;
                --role-accent: #7cfacd;
                --role-accent-fill: #37c99b;
            }
        "#;
        file.set_css(css);
        let theme = InstalledTheme::try_from(file).unwrap();
        let restored = InstalledTheme::parse(&theme.json()).unwrap();
        assert_eq!(restored.file.css(), css);
        for (mode, surfaces, text, focus, fill) in [
            (
                ThemeMode::Light,
                [0xfafafa, 0xebebeb, 0xffffff],
                [0x121212, 0x404040, 0x525252],
                0x015947,
                0x003a33,
            ),
            (
                ThemeMode::Dark,
                [0x101010, 0x181818, 0x282828],
                [0xededed, 0xcfcfcf, 0xababab],
                0x7cfacd,
                0x37c99b,
            ),
        ] {
            let p = restored.palette(mode).unwrap();
            assert_eq!(p.surface[..3], surfaces);
            assert_eq!([p.text[0], p.text[3], p.text[4]], text);
            assert_eq!(p.accent[1], text[0]);
            assert_eq!([p.accent[3], p.accent[4]], [focus, fill]);
        }
        let mut original = restored.file;
        original.set_css("");
        let reset = InstalledTheme::try_from(original).unwrap();
        assert_eq!(reset.palette(ThemeMode::Light), Some(light));
        assert_eq!(reset.palette(ThemeMode::Dark), Some(dark));
    }

    #[test]
    fn theme_file_round_trips_both_builtin_palettes() {
        for &family in ThemeFamily::ALL.iter() {
            let light = family.palette(ThemeMode::Light);
            let dark = family.palette(ThemeMode::Dark);
            let theme = InstalledTheme::try_from(ThemeFile::seed("Example", light, dark)).unwrap();
            let restored = InstalledTheme::parse(&theme.json()).unwrap();
            assert_eq!(restored.palette(ThemeMode::Light), Some(light));
            assert_eq!(restored.palette(ThemeMode::Dark), Some(dark));
        }
    }

    #[test]
    fn damaged_theme_leaves_other_saved_themes_usable() {
        let saved = serde_json::json!({"themes":[null, {"bruhs-theme":1, "name":"Aurora",
            "modes":{"dark":{"canvas":"red"}}}], "light":"aurora", "dark":"aurora"});
        let library: ThemeLibrary = serde_json::from_value(saved).unwrap();
        assert_eq!(library.themes.len(), 1);
        assert_eq!(library.selection(ThemeMode::Dark), Some("aurora"));
        assert_eq!(library.selection(ThemeMode::Light), None);
    }
    #[test]
    fn community_collection_refresh_preserves_local_edits_and_unrelated_selections() {
        use std::sync::Arc;
        let theme = |name: &str, mode: ThemeMode, color: &str| {
            let mut file = ThemeFile::single(
                name.into(),
                name.into(),
                mode,
                [(Role::Canvas, String::from(color))].into(),
            );
            file.set_collection("open-vsx:studio.harbor", "Harbor");
            Arc::new(InstalledTheme::try_from(file).unwrap())
        };
        let collection = "open-vsx:studio.harbor";
        let dark = theme("night", ThemeMode::Dark, "#122331");
        let light = theme("day", ThemeMode::Light, "#fdfbf8");
        let mut lib = ThemeLibrary::default();
        lib.replace_collection(collection, &[], vec![dark, light.clone()])
            .unwrap();
        lib.select(ThemeMode::Dark, Some("night".into()));
        lib.select(ThemeMode::Light, Some("day".into()));
        let initial = lib.collection(collection);
        let edited = theme("night", ThemeMode::Dark, "#161410");
        lib.themes[0] = edited;
        let before = lib.clone();
        assert!(lib
            .replace_collection(collection, &initial, vec![light.clone()])
            .is_err());
        assert_eq!(lib, before);
        let current = lib.collection(collection);
        lib.replace_collection(collection, &current, vec![light])
            .unwrap();
        assert_eq!(lib.selection(ThemeMode::Light), Some("day"));
        assert_eq!(lib.selection(ThemeMode::Dark), None);
    }

    #[test]
    fn jsonc_strips_comments_trailing_commas_and_bom_without_touching_strings() {
        let input = "\u{feff}{\n  // line comment\n  \"url\": \"https://example.com/*not*/\",\n  /* block\n     comment */\n  \"list\": [1, 2,],\n}\n";
        let value: serde_json::Value = parse_jsonc(input).unwrap();
        assert_eq!(value["url"], "https://example.com/*not*/");
        assert_eq!(value["list"], serde_json::json!([1, 2]));
    }
}
