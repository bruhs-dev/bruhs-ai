mod palette;
use super::{Desktop, ThemeFamily, ThemeMode};
use serde_json::{json, Value};
use std::{cell::OnceCell, collections::BTreeMap};

#[derive(Default)]
pub(crate) struct Choices {
    pub(crate) saved: Option<Value>,
    pub(crate) fonts: Option<Value>,
    pub(crate) library: Option<Value>,
    pub(crate) edits: BTreeMap<String, Value>,
    installed: OnceCell<Vec<bruhs_models::theme::Theme>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Scheme,
    Contrast,
    Light,
    Dark,
    Interface,
    Code,
    Prompt,
    Terminal,
}

impl Field {
    fn mode(self) -> Option<&'static str> {
        match self {
            Self::Scheme
            | Self::Contrast
            | Self::Interface
            | Self::Code
            | Self::Prompt
            | Self::Terminal => None,
            Self::Light => Some("light"),
            Self::Dark => Some("dark"),
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Scheme => "scheme",
            Self::Contrast => "contrast",
            Self::Light => "light_theme",
            Self::Dark => "dark_theme",
            Self::Interface => "interface",
            Self::Code => "code",
            Self::Prompt => "prompt",
            Self::Terminal => "terminal",
        }
    }
}

impl Choices {
    pub(crate) fn new(saved: Option<Value>, library: Option<Value>) -> Self {
        Self {
            saved,
            library,
            ..Self::default()
        }
    }

    pub(crate) fn attach(&mut self, source: Self) {
        if source.fonts.is_some() {
            self.fonts = source.fonts;
        }
        if source.saved.is_some() {
            self.saved = source.saved;
        }
        if source.library.is_some() {
            self.library = source.library;
            self.installed.take();
        }
    }

    fn get(&self, section: &str, key: &str) -> Option<&Value> {
        let saved = if section == "fonts" {
            &self.fonts
        } else if section == "appearance" {
            &self.saved
        } else {
            &self.library
        };
        self.edits
            .get(section)
            .and_then(|v| v.get(key))
            .or_else(|| saved.as_ref()?.get(key))
    }

    pub(crate) fn installed(&self) -> &[bruhs_models::theme::Theme] {
        use bruhs_models::theme::Theme;
        self.installed.get_or_init(|| {
            let mut seen = std::collections::HashSet::new();
            self.get("custom_themes", "themes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    Theme::read_value(v.clone(), |m| {
                        (*ThemeFamily::Bruhs.palette(m.into())).into()
                    })
                    .ok()
                })
                .map(|loaded| loaded.theme)
                .filter(|t| seen.insert(t.id.clone()))
                .collect()
        })
    }

    fn themes(&self, mode: &str) -> impl Iterator<Item = &bruhs_models::theme::Theme> {
        use bruhs_models::theme::Mode;
        let mode = if mode == "dark" {
            Mode::Dark
        } else {
            Mode::Light
        };
        self.installed()
            .iter()
            .filter(move |t| t.modes.contains_key(&mode))
    }

    pub(crate) fn contrast(&self) -> u8 {
        super::contrast::read(self.get("appearance", "contrast"))
    }

    fn contrast_steps(&self) -> (Vec<u8>, usize) {
        let current = self.contrast();
        let mut steps: Vec<_> = (50..=200).step_by(5).collect();
        let index = steps.binary_search(&current).unwrap_or_else(|at| {
            steps.insert(at, current);
            at
        });
        (steps, index)
    }

    pub(crate) fn set_contrast(&mut self, percent: u8) {
        self.put("appearance", "contrast", json!(percent.clamp(50, 200)));
    }

    pub(crate) fn options(&self, field: Field) -> (Vec<String>, usize) {
        if field == Field::Contrast {
            let (steps, index) = self.contrast_steps();
            return (
                steps.into_iter().map(|value| format!("{value}%")).collect(),
                index,
            );
        }
        if field.is_font() {
            let mut names = vec![field.default_face().to_owned()];
            names.extend(
                peel::FontFamily::available()
                    .iter()
                    .map(|f| f.name().to_owned()),
            );
            let selected = names
                .iter()
                .position(|s| s == self.font_name(field))
                .unwrap_or(0);
            return (names, selected);
        }
        let saved = self.get("appearance", field.key());
        let Some(mode) = field.mode() else {
            let selected = match saved.and_then(Value::as_str) {
                Some("light") => 1,
                Some("dark") => 2,
                None if self.saved.is_none() => 2,
                _ => 0,
            };
            return (
                vec!["System".into(), "Light".into(), "Dark".into()],
                selected,
            );
        };
        let custom = self.get("custom_themes", mode).and_then(Value::as_str);
        let mut selected = ThemeFamily::ALL
            .iter()
            .position(|f| Some(&json!(f)) == saved)
            .unwrap_or(0);
        let mut names: Vec<String> = ThemeFamily::ALL.iter().map(|f| f.label().into()).collect();
        for theme in self.themes(mode) {
            if Some(theme.id.as_str()) == custom {
                selected = names.len();
            }
            names.push(theme.name.clone());
        }
        (names, selected)
    }

    fn put(&mut self, section: &str, key: &str, value: Value) {
        self.edits
            .entry(section.to_owned())
            .or_insert_with(|| json!({}))[key] = value;
    }

    pub(crate) fn select(&mut self, field: Field, index: usize) -> Option<()> {
        if field == Field::Contrast {
            self.set_contrast(*self.contrast_steps().0.get(index)?);
        } else if field.is_font() {
            let name = if index == 0 {
                ""
            } else {
                peel::FontFamily::available().get(index - 1)?.name()
            };
            self.put("fonts", field.key(), json!(name));
        } else if let Some(mode) = field.mode() {
            if let Some(family) = ThemeFamily::ALL.get(index) {
                self.put("appearance", field.key(), json!(family));
                if self.get("custom_themes", mode).is_some() {
                    self.put("custom_themes", mode, Value::Null);
                }
            } else {
                let id = self
                    .themes(mode)
                    .nth(index.checked_sub(ThemeFamily::ALL.len())?)?
                    .id
                    .clone();
                self.put("custom_themes", mode, Value::String(id));
            }
        } else {
            self.put(
                "appearance",
                "scheme",
                json!(["system", "light", "dark"].get(index)?),
            );
        }
        Some(())
    }

    pub(crate) fn resolve(&self, current: Desktop) -> Desktop {
        let scheme = ["system", "light", "dark"][self.options(Field::Scheme).1];
        let mode = match scheme {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => Desktop::system_mode(),
        };
        let field = if mode == ThemeMode::Dark {
            Field::Dark
        } else {
            Field::Light
        };
        let index = self.options(field).1;
        let desktop = if let Some(preset) = ThemeFamily::ALL.get(index) {
            Desktop::preset(mode, *preset, self.contrast())
        } else {
            use bruhs_models::theme;
            let Some(theme) = self
                .themes(field.mode().expect("palette mode"))
                .nth(index - ThemeFamily::ALL.len())
            else {
                return current;
            };
            let roles = theme::parse_tokens(&theme.modes[&mode.into()]);
            let reference = (*ThemeFamily::Bruhs.palette(mode)).into();
            Desktop::resolve(
                mode,
                theme::resolve(&roles, &reference).into(),
                &roles,
                self.contrast(),
            )
        };
        desktop
            .with_faces(super::fonts::Faces::read(
                self.fonts.as_ref(),
                self.edits.get("fonts"),
            ))
            .with_detail_rows(current.detail_rows)
            .with_effort_bars(current.effort_bars.is_some())
            .with_code_wrap(current.wrap_code)
    }
}

impl Choices {
    pub(crate) fn customized(&self) -> bool {
        self.contrast() != 100
            || self.separate()
            || Field::FONTS.iter().any(|f| !self.font_name(*f).is_empty())
            || [
                ("scheme", "system"),
                ("light_theme", "bruhs"),
                ("dark_theme", "bruhs"),
            ]
            .into_iter()
            .any(|(key, default)| {
                self.get("appearance", key)
                    .and_then(Value::as_str)
                    .is_some_and(|v| v != default)
            })
            || ["light", "dark"]
                .into_iter()
                .any(|key| self.get("custom_themes", key).is_some_and(Value::is_string))
    }

    pub(crate) fn reset(&mut self) {
        if self.contrast() != 100 {
            self.set_contrast(100);
        }
        if self.separate() {
            self.put("fonts", "separate", json!(false));
        }
        for field in Field::FONTS {
            if !self.font_name(field).is_empty() {
                self.put("fonts", field.key(), json!(""));
            }
        }
        for field in [Field::Light, Field::Dark, Field::Scheme] {
            let _ = self.select(field, 0);
        }
    }
}

impl Field {
    pub(crate) const FONTS: [Self; 4] = [Self::Interface, Self::Code, Self::Prompt, Self::Terminal];

    pub(crate) fn is_font(self) -> bool {
        Self::FONTS.contains(&self)
    }
    pub(crate) fn default_face(self) -> &'static str {
        if self == Self::Interface {
            "Default (Monaspace Argon)"
        } else {
            "Default (Monaspace Neon)"
        }
    }
}

impl Choices {
    pub(crate) fn font_name(&self, field: Field) -> &str {
        self.get("fonts", field.key())
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    pub(crate) fn separate(&self) -> bool {
        self.get("fonts", "separate")
            .and_then(Value::as_bool)
            .unwrap_or_default()
    }
    pub(crate) fn toggle_fonts(&mut self) {
        let separate = !self.separate();
        let code = self.font_name(Field::Code).to_owned();
        if separate && !code.is_empty() {
            for f in [Field::Prompt, Field::Terminal] {
                if self.font_name(f).is_empty() {
                    self.put("fonts", f.key(), json!(code));
                }
            }
        }
        self.put("fonts", "separate", json!(separate));
    }
}
