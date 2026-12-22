use super::*;
use std::collections::HashMap;

pub(super) struct Retained {
    workspace: PathBuf,
    draft: MeetingNoteDraft,
    folders: HashMap<String, bool>,
}

impl Agenda {
    pub(in crate::dock::agenda) fn retained_note(&self) -> bool {
        self.link.retained.is_some()
    }

    pub(in crate::dock::agenda) fn resume_button(&self) -> Option<View<Action>> {
        self.link.retained.as_ref().map(|_| {
            button(
                "note-resume",
                "Resume unsaved note",
                action(Command::Resume(self.link.sequence)),
            )
            .height(32)
        })
    }

    pub(super) fn retain_note(&mut self, workspace: PathBuf, cx: &mut Context<Action>) {
        let Some(Form::Note(note)) = &self.form else {
            return;
        };
        if self.link.detail.is_none() || self.link.retained.is_some() || note.expected.is_none() {
            return;
        }
        self.link.retained = Some(Retained {
            workspace,
            draft: note.clone(),
            folders: self
                .meeting_folders
                .iter()
                .zip(self.folders.filing.items())
                .filter_map(|(folder, row)| Some((folder.id.clone(), row.checked?)))
                .collect(),
        });
        self.finish_editor(cx);
        cx.focus("note-resume");
        cx.announce("Draft kept until you close the app. Resume the note to save your changes.");
    }
}

impl Sidebar {
    pub(in crate::dock::agenda) fn resume_note(&mut self, cx: &mut Context<Action>) {
        let Some(kept) = &self.dock.agenda.link.retained else {
            return;
        };
        let id = kept.draft.id.clone();
        let note = MeetingNote::find_unique(&self.dock.agenda.notes, &id);
        if !self.local_writable()
            || self.dock.open()
            || self.dock.library.source.as_ref() != Some(&kept.workspace)
            || !note.is_ok_and(|n| {
                kept.draft
                    .expected
                    .as_ref()
                    .is_some_and(|original| original.created_at == n.created_at)
            })
        {
            cx.announce("This draft requires its original writable note.");
            return;
        }
        let same = self.dock.agenda.saved_note().is_some_and(|n| n.id == id);
        if !same && self.open_meeting_record(&id, cx).is_err() {
            return;
        }
        let a = &mut self.dock.agenda;
        let Some(kept) = a.link.retained.take() else {
            return;
        };
        a.begin(Form::Note(kept.draft), cx);
        let mut rows = a.folders.filing.items().to_vec();
        for (row, folder) in rows.iter_mut().zip(a.meeting_folders.iter()) {
            if let Some(check) = kept.folders.get(&folder.id) {
                row.checked = Some(*check);
            }
        }
        a.folders.filing = Rows::new(rows).expect("existing note folder keys");
    }
}
