use super::{App, Key, Session};
use std::path::PathBuf;

impl<M: App> Session<M> {
    /// Connect the host clipboard's files and images to explicit paste
    /// actions, which read them with [`crate::Context::paste_transfer`].
    /// Without a reader every transfer is empty and paste takes text only.
    pub fn set_transfer_reader(&mut self, read: impl Fn() -> crate::Transfer + 'static) {
        self.context.read_transfer = Some(Box::new(read));
    }

    /// The [`crate::View::accept_files`] zone under a window point.
    pub fn drop_zone_at(&self, x: f64, y: f64) -> Option<Key> {
        self.zone_index(x, y)
            .and_then(|index| self.backgrounds[index].state?.accepts)
    }

    /// Whether a control lies inside a [`crate::View::accept_files`] zone,
    /// so its host passes file drops to the zone instead of inserting them.
    pub fn in_drop_zone(&self, key: &str) -> bool {
        self.node(key).is_some_and(|node| node.drop_zone.is_some())
    }

    /// Track files dragged over the window, or None when they leave it.
    /// Returns true when a zone highlight changed, so the host repaints.
    pub fn drag_files(&mut self, point: Option<(f64, f64)>) -> bool {
        let zone = point.and_then(|(x, y)| self.zone_index(x, y));
        self.dropping = zone.and_then(|index| u32::try_from(index).ok());
        self.paint_fills()
    }

    /// Deliver files dropped at a window point. Returns true when a zone
    /// took them. The highlight clears either way.
    pub fn drop_files(&mut self, x: f64, y: f64, paths: Vec<PathBuf>) -> bool {
        let zone = self.drop_zone_at(x, y);
        self.drag_files(None);
        let Some(action) = zone
            .filter(|_| !paths.is_empty())
            .and_then(|zone| self.model.drop_files(zone, paths))
        else {
            return false;
        };
        self.dispatch(action);
        true
    }

    fn zone_index(&self, x: f64, y: f64) -> Option<usize> {
        self.backgrounds
            .iter()
            .enumerate()
            .rev()
            .find(|(_, fill)| {
                fill.state.is_some_and(|state| state.accepts.is_some())
                    && self
                        .window_rect(fill.scroll, fill.bounds)
                        .is_some_and(|rect| rect.contains(x, y))
            })
            .map(|(index, _)| index)
    }
}

#[cfg(test)]
#[path = "drop_tests.rs"]
mod tests;
