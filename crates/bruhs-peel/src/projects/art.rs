use super::{appearance, Project};
use bruhs_models::{base64::STANDARD, logic::text::project_initials};
use peel::{Rgb, RowMark, TextStyle};
use std::{collections::HashMap, sync::Arc};

#[cfg(test)]
mod tests;

pub(crate) type Saved = Arc<HashMap<String, Artwork>>;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Artwork {
    Emoji(String),
    Png(Arc<[u8]>),
}

#[derive(Default)]
pub(crate) struct Marks {
    pub(crate) saved: Saved,
    discovered: HashMap<String, Arc<[u8]>>,
    tiles: Vec<Arc<RowMark>>,
    paths: HashMap<String, usize>,
    style: Option<TextStyle>,
    pub(crate) scanning: bool,
    pub(crate) scanned: usize,
}

impl Marks {
    pub(crate) fn restore(&mut self, path: &str, value: &serde_json::Value) {
        let art = if let Some(text) = value["emoji"].as_str() {
            if text.len() > 128 || text.trim().is_empty() || text.chars().any(char::is_control) {
                return;
            }
            Artwork::Emoji(text.into())
        } else {
            let Some(data) = value["png"]["data"].as_str().filter(|s| s.len() <= 100_000) else {
                return;
            };
            let Ok(bytes) = STANDARD.decode(data) else {
                return;
            };
            let bytes = Arc::from(bytes);
            if !RowMark::accepts_thumbnail(&bytes) {
                return;
            }
            Artwork::Png(bytes)
        };
        self.set(path, Some(art));
    }

    pub(crate) fn set(&mut self, path: &str, art: Option<Artwork>) {
        if let Some(art) = art {
            Arc::make_mut(&mut self.saved).insert(path.into(), art);
        } else {
            Arc::make_mut(&mut self.saved).remove(path);
            if !self.discovered.contains_key(path) {
                self.scanned = self.scanned.min(self.paths.get(path).copied().unwrap_or(0));
            }
        }
        self.paths.clear();
        self.tiles.clear();
    }

    pub(crate) fn needs_icon(&self, path: &str) -> bool {
        std::path::Path::new(path).is_absolute() && !self.saved.contains_key(path)
    }

    pub(crate) fn reset_discovery(&mut self) -> bool {
        self.scanning = false;
        self.scanned = 0;
        if self.discovered.is_empty() {
            return false;
        }
        self.discovered.clear();
        self.tiles.clear();
        true
    }

    pub(crate) fn discovered(&mut self, path: &str, bytes: &Arc<[u8]>) -> bool {
        if !self.needs_icon(path) || !RowMark::accepts_thumbnail(bytes) {
            return false;
        }
        self.discovered.insert(path.into(), bytes.clone());
        if let Some(tile) = self.paths.get(path).and_then(|&i| self.tiles.get_mut(i)) {
            *tile = Arc::new((**tile).clone().with_thumbnail(bytes.clone()));
        }
        true
    }

    pub(crate) fn prepare(&mut self, projects: &[Project]) {
        let palette = appearance::prose().palette;
        let style = TextStyle {
            size: 8,
            foreground: Some(Rgb::from_hex(palette.text[0])),
            background: Some(Rgb::from_hex(palette.surface[3])),
            ..appearance::sidebar_label()
        };
        if self.style != Some(style) {
            self.style = Some(style);
            self.tiles.clear();
        }
        for project in &projects[self.tiles.len()..] {
            let path = project.path.as_str();
            let folder = path
                .strip_prefix("linked:")
                .and_then(|s| s.split_once(':'))
                .map_or(path, |(_, folder)| folder);
            let initials = || RowMark::new(project_initials(folder, &project.name), style, 3);
            let tile = match self.saved.get(path) {
                Some(Artwork::Emoji(text)) => RowMark::new(
                    text.clone(),
                    TextStyle {
                        size: 12,
                        background: None,
                        ..style
                    },
                    0,
                ),
                Some(Artwork::Png(bytes)) => initials().with_thumbnail(bytes.clone()),
                None => match self.discovered.get(path) {
                    Some(bytes) => initials().with_thumbnail(bytes.clone()),
                    None => initials(),
                },
            };
            if !path.is_empty() && !self.paths.contains_key(path) {
                self.paths.insert(path.into(), self.tiles.len());
            }
            self.tiles.push(Arc::new(tile));
        }
    }

    pub(crate) fn at(&self, index: usize) -> Option<Arc<RowMark>> {
        self.tiles.get(index).cloned()
    }

    pub(crate) fn folder(&self, path: &str) -> Option<Arc<RowMark>> {
        self.at(*self.paths.get(path)?)
    }
}
