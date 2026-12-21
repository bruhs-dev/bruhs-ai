use super::*;
use bruhs_models::theme::{self, Mode, Role, Slot, Theme, Tokens};

fn seed(family: ThemeFamily, mode: Mode) -> Tokens {
    let p = family.palette(mode.into());
    Role::ALL
        .into_iter()
        .filter_map(|role| {
            let value = match role.slot()? {
                Slot::Surface(i) => p.surface[i],
                Slot::Text(i) => p.text[i],
                Slot::Accent(i) => p.accent[i],
            };
            Some((role, format!("#{value:06x}")))
        })
        .collect()
}

impl Desktop {
    pub(crate) fn palette_mode(self) -> Mode {
        self.mode.into()
    }

    pub(crate) fn preview_file(self, mode: Mode, file: &Theme) -> Self {
        Self::custom(mode, file, self.contrast)
            .with_faces(self.fonts)
            .with_detail_rows(self.detail_rows)
            .with_effort_bars(self.effort_bars.is_some())
            .with_code_wrap(self.wrap_code)
    }
}

impl Choices {
    pub(crate) fn palette_selected(&self, mode: Mode, id: &str) -> bool {
        self.get(
            "custom_themes",
            if mode == Mode::Dark { "dark" } else { "light" },
        )
        .and_then(Value::as_str)
            == Some(id)
    }

    pub(crate) fn select_palette(&mut self, file: &Theme, pick: Option<Mode>) {
        for (mode, key) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
            if file.modes.contains_key(&mode) && pick.is_none_or(|selected| selected == mode) {
                self.put("custom_themes", key, json!(file.id));
            }
        }
    }

    pub(crate) fn new_palette(&self) -> (Theme, Vec<Mode>) {
        let mut manual = Vec::new();
        let mut theme = Theme::new("", BTreeMap::new());
        for (field, mode) in [(Field::Light, Mode::Light), (Field::Dark, Mode::Dark)] {
            let index = self.options(field).1;
            let colors = if let Some(family) = ThemeFamily::ALL.get(index) {
                seed(*family, mode)
            } else {
                let installed = self
                    .themes(field.mode().expect("family"))
                    .nth(index - ThemeFamily::ALL.len())
                    .expect("installed selection");
                if !installed.managed {
                    manual.push(mode);
                }
                installed.modes[&mode].clone()
            };
            theme.modes.insert(mode, colors);
        }
        (theme, manual)
    }

    pub(crate) fn preset_palette(family: ThemeFamily) -> Theme {
        Theme::new(
            family.label(),
            Mode::ALL
                .into_iter()
                .map(|m| (m, seed(family, m)))
                .collect(),
        )
    }

    fn library_entries(&self) -> Result<Vec<Value>, String> {
        match self.get("custom_themes", "themes") {
            None | Some(Value::Null) => Ok(vec![]),
            Some(Value::Array(entries)) => Ok(entries.clone()),
            _ => Err("This theme library is unreadable.".to_owned()),
        }
    }

    pub(crate) fn change_palette(
        &mut self,
        original: Option<&Theme>,
        next: Option<&Theme>,
    ) -> Result<(), String> {
        self.update_palette(original, next, true)
    }

    pub(crate) fn import_palettes(
        &mut self,
        themes: &[Theme],
        reviewed: &[Theme],
        keep_both: bool,
    ) -> Result<(), String> {
        let mut staged = Self {
            library: self.library.clone(),
            edits: self.edits.clone(),
            ..Self::default()
        };
        for theme in themes {
            let Some(prior) = reviewed.iter().find(|old| old.id == theme.id) else {
                staged.update_palette(None, Some(theme), false)?;
                continue;
            };
            if keep_both {
                let copy = staged.unique_copy(theme)?;
                staged.update_palette(None, Some(&copy), false)?;
            } else {
                let mut replacement = theme.clone();
                replacement.collection.clone_from(&prior.collection);
                staged.update_palette(Some(prior), Some(&replacement), false)?;
                for (mode, key) in [(Mode::Dark, "dark"), (Mode::Light, "light")] {
                    if !theme.modes.contains_key(&mode)
                        && staged.get("custom_themes", key).and_then(Value::as_str)
                            == Some(prior.id.as_str())
                    {
                        staged.put("custom_themes", key, Value::Null);
                    }
                }
            }
        }
        self.edits = staged.edits;
        self.installed.take();
        Ok(())
    }

    fn unique_copy(&self, theme: &Theme) -> Result<Theme, String> {
        let mut copy = theme.clone();
        for number in 1..100 {
            let suffix = format!(" ({number})");
            let mut len = suffix.len();
            let prefix = theme
                .name
                .chars()
                .take_while(|c| {
                    len += c.len_utf16();
                    len <= theme::document::MAX_NAME
                })
                .collect::<String>();
            copy.name = format!("{prefix}{suffix}");
            copy.id.clear();
            copy.validate()?;
            if !self
                .installed()
                .iter()
                .any(|item| item.id == copy.id || item.name.eq_ignore_ascii_case(&copy.name))
            {
                return Ok(copy);
            }
        }
        Err(format!("Too many copies of {}.", theme.name))
    }

    fn update_palette(
        &mut self,
        original: Option<&Theme>,
        next: Option<&Theme>,
        activate: bool,
    ) -> Result<(), String> {
        let mut next = next.cloned();
        if let Some(file) = &mut next {
            file.validate()?;
        }
        let mut entries = self.library_entries()?;
        let expected = original.or(next.as_ref()).ok_or("Select a theme.")?;
        let mut matches = entries.iter().enumerate().filter_map(|(i, v)| {
            let loaded = Theme::read_value(v.clone(), |m| {
                (*ThemeFamily::Bruhs.palette(m.into())).into()
            })
            .ok()
            .map(|loaded| loaded.theme);
            let id = loaded
                .as_ref()
                .map(|t| t.id.as_str())
                .or_else(|| v["id"].as_str());
            (id == Some(expected.id.as_str())).then_some((i, loaded))
        });
        let found = matches.next();
        if matches.next().is_some() {
            return Err("More than one theme has this ID.".to_owned());
        }
        if let Some(file) = next.as_ref() {
            let name = file.name.to_lowercase();
            if self
                .installed()
                .iter()
                .any(|other| Some(other) != original && other.name.to_lowercase() == name)
                || ThemeFamily::ALL
                    .iter()
                    .any(|family| family.label().to_lowercase() == name)
            {
                return Err(
                    "A theme with that name already exists. Choose a different name.".into(),
                );
            }
        }
        match (original, found) {
            (Some(before), Some((index, Some(current))))
                if &current == before && !current.managed =>
            {
                if let Some(file) = next {
                    if file.id != current.id {
                        return Err("A theme ID cannot change.".into());
                    }
                    let mut saved = json!(file);
                    if entries[index][theme::FORMAT_KEY] == theme::FORMAT_VERSION {
                        for (key, value) in entries[index].as_object().expect("theme object") {
                            if key != "css" && saved.get(key).is_none() {
                                saved[key] = value.clone();
                            }
                        }
                    }
                    entries[index] = saved;
                } else {
                    entries.remove(index);
                    for mode in ["light", "dark"] {
                        if self.get("custom_themes", mode).and_then(Value::as_str)
                            == Some(current.id.as_str())
                        {
                            self.put("custom_themes", mode, Value::Null);
                        }
                    }
                }
            }
            (None, None) => {
                let file = next.expect("new theme");
                entries.push(json!(file));
                for (mode, key) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
                    if activate && file.modes.contains_key(&mode) {
                        self.put("custom_themes", key, json!(file.id));
                    }
                }
            }
            (None, Some(_)) => {
                return Err("This theme ID is in use. Choose a different name.".into())
            }
            _ => return Err("This theme has changed. Open the library again.".into()),
        }
        self.put("custom_themes", "themes", Value::Array(entries));
        self.installed.take();
        Ok(())
    }
}
