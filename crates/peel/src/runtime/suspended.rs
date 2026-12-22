use super::{App, Control, Key, Session};
use std::collections::HashMap;

pub(crate) struct SuspendedEditors<T> {
    page: Option<(Key, u64, T)>,
    inline: Option<(Key, u64, T)>,
    dialog: Option<(Key, u64, T)>,
}

impl<T> Default for SuspendedEditors<T> {
    fn default() -> Self {
        Self {
            page: None,
            inline: None,
            dialog: None,
        }
    }
}

impl<M: App> Session<M> {
    pub(crate) fn sync_suspended_editor<T>(
        &self,
        editors: &mut SuspendedEditors<T>,
        mounted: &mut HashMap<Key, T>,
        editor_id: impl Fn(&T) -> Option<u64>,
        detach: impl Fn(&T),
        attach: impl Fn(&mut T),
    ) {
        let dialog = self.dialog_bounds().is_some();
        let requested = if dialog {
            let mut hidden = mounted.iter().filter_map(|(&key, control)| {
                let id = editor_id(control)?;
                self.node(key).is_none().then_some((key, id))
            });
            match (hidden.next(), hidden.next()) {
                (Some(only), None) => Some(only),
                _ => editors.dialog.as_ref().map(|(key, id, _)| (*key, *id)),
            }
        } else {
            self.model().suspended_editor()
        };
        let mut sync = |slot: &mut Option<(Key, u64, T)>, requested: Option<(Key, u64)>| {
            if let Some((key, id, mut control)) = slot.take() {
                if requested == Some((key, id)) && self.node(key).is_none() {
                    *slot = Some((key, id, control));
                    return;
                }
                let returning = matches!(
                    self.node(key).map(|n| &n.control),
                    Some(Control::Editor { document_id, .. }) if *document_id == id
                );
                if returning {
                    mounted.entry(key).or_insert_with(|| {
                        attach(&mut control);
                        control
                    });
                }
            }
            if let Some((key, id)) = requested {
                if self.node(key).is_none() && mounted.get(key).and_then(&editor_id) == Some(id) {
                    let editor = mounted.remove(key).expect("matched editor");
                    detach(&editor);
                    *slot = Some((key, id, editor));
                }
            }
        };
        if dialog {
            sync(&mut editors.dialog, requested);
            return;
        }
        editors.dialog = None;
        let nested = matches!((&editors.page, requested),
            (Some((page, ..)), Some((other, _))) if *page != other && self.node(page).is_none());
        if nested {
            sync(&mut editors.inline, requested);
        } else {
            sync(&mut editors.inline, None);
            sync(&mut editors.page, requested);
        }
    }
}
