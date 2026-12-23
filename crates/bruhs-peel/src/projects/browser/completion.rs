use super::*;
use bruhs_models::logic::project_picker::{complete, Completion};
use peel::{Shortcut, ShortcutKey};

fn key(key: ShortcutKey) -> Shortcut {
    Shortcut {
        key,
        primary: key == ShortcutKey::Enter,
        alt: false,
        shift: false,
    }
}

impl Browser {
    pub(super) fn path_keys(&self, mut path: View<Action>, direct: Event) -> View<Action> {
        if self.path.is_empty() {
            path = path.field_shortcut(key(ShortcutKey::Backspace), Action::Projects);
        }
        if self.error.is_some() || self.selecting {
            return path;
        }
        if self.listing.is_none() || self.highlighted.is_some() || self.completion().is_some() {
            path = path.field_shortcut(key(ShortcutKey::Tab), Action::Folder(Event::Complete));
        }
        if self.listing.is_none() {
            return path;
        }
        if !self.path.trim().is_empty() {
            path = path
                .field_shortcut(key(ShortcutKey::Enter), Action::Folder(direct.clone()))
                .on_submit(Action::Folder(
                    self.highlighted.map_or(direct, Event::Enter),
                ));
        }
        path.on_arrows(
            Action::Folder(Event::MoveFolder(false)),
            Action::Folder(Event::MoveFolder(true)),
        )
    }

    fn completion(&self) -> Option<Completion<'_>> {
        let (_, prefix) = split_path(&self.path, WINDOWS);
        complete(
            prefix,
            self.listing
                .as_ref()?
                .children
                .iter()
                .map(|entry| entry.name.as_str())
                .filter(|name| matches_folder(name, prefix)),
        )
    }

    pub(super) fn move_folder(&mut self, down: bool, cx: &mut Context<Action>) {
        let rows = self.entries.items();
        if rows.is_empty() || self.selecting || self.clone_form.is_some() || self.error.is_some() {
            return;
        }
        let current = self.highlighted.and_then(|id| self.entries.position(id));
        let index = if down {
            current.map_or(0, |i| (i + 1) % rows.len())
        } else {
            (current.unwrap_or(0) + rows.len() - 1) % rows.len()
        };
        let item = &rows[index];
        self.highlighted = Some(item.id);
        cx.select("folders", item.id);
        cx.announce(&item.label);
    }

    pub(super) fn complete(&mut self, cx: &mut Context<Action>) {
        if self.selecting || self.clone_form.is_some() || self.error.is_some() {
            return;
        }
        let path = if let Some(id) = self.highlighted {
            let Some(index) = self.entries.position(id) else {
                return;
            };
            let Some(path) = self.entries.items()[index].detail.as_deref() else {
                return;
            };
            directory_input(path, WINDOWS)
        } else {
            let (dir, _) = split_path(&self.path, WINDOWS);
            match self.completion() {
                Some(Completion::Folder(name)) => directory_input(&format!("{dir}{name}"), WINDOWS),
                Some(Completion::Prefix(prefix)) => format!("{dir}{prefix}"),
                None => return,
            }
        };
        self.edit(path, cx);
        cx.focus("project-path");
    }
}
