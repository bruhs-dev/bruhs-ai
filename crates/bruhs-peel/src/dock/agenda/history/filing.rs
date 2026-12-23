use super::*;
use bruhs_models::{folder_name, MeetingFolder, MeetingFolderItem};

pub(super) const BUTTON: Key = "meeting-file";
const OPTIONS: Key = "meeting-file-options";
const NAME: Key = "meeting-file-name";
const CHECK: Key = "meeting-file-check";
const CANCEL: Key = "meeting-file-cancel";

#[derive(Clone)]
pub(crate) enum Change {
    Open(u64),
    Cancel,
    Name(String),
    Create,
    Select(u64, Option<bool>),
    Checked(bool),
}

fn change(edit: Change) -> Action {
    command(Command::File(edit))
}

pub(super) fn open(row: u64) -> Action {
    change(Change::Open(row))
}

enum Target {
    Existing(usize),
    New(String),
}

pub(super) struct Filing {
    folders: Arc<Vec<MeetingFolder>>,
    rows: Rows,
    name: String,
    pending: Option<Target>,
}

impl Filing {
    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let pending = self.pending.is_some();
        let width = (bounds.width - 24.).clamp(0., 410.);
        let visible =
            u16::try_from(self.rows.items().len().clamp(1, 6)).expect("at most six folder rows");
        let height = (bounds.height - 24.).clamp(
            0.,
            if pending {
                92.
            } else {
                136. + 38. * f64::from(visible)
            },
        );
        let dismiss = change(Change::Cancel);
        let mut body = vec![row([
            heading(
                "meeting-file-title",
                if pending {
                    "Checking recording…"
                } else {
                    "Add to folder"
                },
            ),
            button(CANCEL, "Cancel", dismiss.clone()).width(74),
        ])
        .height(32)
        .center_items()];
        if !pending {
            if self.rows.items().is_empty() {
                body.push(label(
                    "meeting-file-empty",
                    "Create a folder for this meeting.",
                ));
            } else {
                body.push(
                    list_box(OPTIONS, "Meeting folders", self.rows.clone(), |key| {
                        change(Change::Select(key, None))
                    })
                    .on_check(|key, value| change(Change::Select(key, Some(value)))),
                );
            }
            body.push(
                row([
                    peel::input(NAME, "New folder name", &self.name, |value| {
                        change(Change::Name(value))
                    })
                    .on_submit(change(Change::Create)),
                    button("meeting-file-create", "Create", change(Change::Create))
                        .enabled(folder_name(&self.name).is_some())
                        .width(78),
                ])
                .height(32)
                .gap(6),
            );
        }
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .gap(10)
                .padding(14)
                .corner_radius(12)
                .background(appearance::theme().surface),
            dismiss,
        }
    }
}

impl Sidebar {
    pub(super) fn file_meeting(&mut self, edit: Change, cx: &mut Context<Action>) {
        let writable = self.local_writable();
        let a = &mut self.dock.agenda;
        let Some(detail) = a.history.summary.as_ref() else {
            return;
        };
        if a.form.is_some() || detail.panel.is_some() {
            return;
        }
        let h = &mut a.history;
        if matches!(edit, Change::Cancel) || !writable || a.folders.unavailable {
            if h.filing.take().is_some() {
                cx.cancel(CHECK);
                cx.focus(BUTTON);
            }
            return;
        }
        let detail = h.summary.as_ref().expect("open detail");
        let item = MeetingFolderItem::Meeting(detail.record.id.clone());
        let Some(form) = &mut h.filing else {
            if !matches!(edit,Change::Open(row) if row==detail.row)
                || bruhs_models::ids::validate_id(&detail.record.id).is_err()
            {
                return;
            }
            let folders = a.meeting_folders.clone();
            let rows = Rows::new(folders.iter().map(|folder| {
                let row = Item::new(h.next, folder.name.as_str()).checked(folder.contains(&item));
                h.next += 1;
                row
            }))
            .expect("monotonic folder choices");
            cx.focus(if folders.is_empty() { NAME } else { OPTIONS });
            h.filing = Some(Filing {
                folders,
                rows,
                name: String::new(),
                pending: None,
            });
            return;
        };
        if let Change::Checked(ok) = edit {
            let Some(target) = form.pending.take() else {
                return;
            };
            let current = Arc::ptr_eq(&form.folders, &a.meeting_folders);
            h.filing = None;
            cx.focus(BUTTON);
            if !ok || !current {
                cx.announce("The recording or folders changed. Nothing was filed.");
                return;
            }
            let folders = Arc::make_mut(&mut a.meeting_folders);
            let index = match target {
                Target::Existing(index) => index,
                Target::New(name) => {
                    folders.push(MeetingFolder::new(Uuid::new_v4().to_string(), name));
                    folders.len() - 1
                }
            };
            let added = folders[index].toggle(item);
            if !added && a.folders.selected == Some(index) {
                h.remove_filed_row(detail.row);
            }
            a.rebuild_folders();
            if let Some(copy) = self.workspace_copy.as_mut() {
                copy.save_meeting_folders(a.meeting_folders.clone(), cx);
            }
            self.schedule_checkpoint(cx, false);
            cx.announce(if added {
                "Meeting added to folder."
            } else {
                "Meeting removed from folder."
            });
            return;
        }
        if form.pending.is_some() {
            return;
        }
        let Some(path) = self.dock.library.source.clone() else {
            return;
        };
        form.pending = Some(match edit {
            Change::Name(name) => {
                form.name = name;
                return;
            }
            Change::Select(key, value) => {
                let Some(i) = form.rows.position(key) else {
                    return;
                };
                if value.is_some() && form.rows.items()[i].checked == value {
                    return;
                }
                Target::Existing(i)
            }
            Change::Create => {
                let Some(name) = folder_name(&form.name) else {
                    return;
                };
                Target::New(name)
            }
            _ => return,
        });
        let record = detail.record.clone();
        cx.latest(CHECK, move || {
            change(Change::Checked(
                notes::recording(&path, &record.id, Some(record.started)).is_some(),
            ))
        });
        cx.focus(CANCEL);
    }
}

impl History {
    pub(super) fn remove_filed_row(&mut self, id: u64) {
        let Some(Ok(data)) = &mut self.result else {
            return;
        };
        let Some(i) = data.rows.position(id) else {
            return;
        };
        let data = Arc::make_mut(data);
        let mut rows = data.rows.items().to_vec();
        rows.remove(i);
        data.links.remove(i);
        let rows = Rows::new(rows).expect("removing preserves unique keys");
        #[cfg(target_os = "macos")]
        let rows = cards::decorate(rows, Section::All);
        data.rows = rows;
    }

    pub(super) fn close_row(
        &self,
        detail: &detail::Detail,
        compact: bool,
        cx: &mut Context<Action>,
    ) {
        let Some(Ok(data)) = &self.result else { return };
        let id = detail.row;
        #[cfg(target_os = "macos")]
        let id = cards::return_row(data, id, &detail.record);
        if data.rows.position(id).is_some() {
            cx.select(LIST, id);
        } else if let Some(first) = data.rows.items().first() {
            cx.select(LIST, first.id);
        } else {
            cx.focus(if !self.in_folder {
                RELOAD
            } else if compact {
                "meeting-folder-choose"
            } else {
                "meeting-folders"
            });
            return;
        }
        cx.focus(LIST);
    }

    pub(in crate::dock::agenda) fn folder_history(
        &self,
        content: &mut Vec<View<Action>>,
        empty: bool,
    ) -> Option<View<Action>> {
        if !self.in_folder {
            return self.view();
        }
        let section = match &self.result {
            None => label("meeting-folder-reading", "Reading saved recordings…").height(30),
            Some(Err(())) => {
                label("meeting-folder-error", "Couldn’t read these recordings.").height(30)
            }
            Some(Ok(data)) => {
                let first = data.rows.items().first()?;
                let list = list_box(LIST, "Recordings in folder", data.rows.clone(), |id| {
                    command(Command::Open(id))
                })
                .initial_selection(first.id);
                column([
                    heading("meeting-folder-recordings", "Recordings").height(28),
                    list,
                ])
                .gap(6)
            }
        };
        if empty {
            return Some(section);
        }
        content.push(section);
        content.push(heading("meeting-folder-notes", "Notes").height(28));
        None
    }
}

impl Sidebar {
    pub(in crate::dock::agenda) fn load_folder_recordings(&mut self, cx: &mut Context<Action>) {
        let Some(path) = self.dock.library.source.clone() else {
            return;
        };
        let a = &mut self.dock.agenda;
        let Some(folder) = a.current_folder() else {
            return;
        };
        let ids: HashSet<_> = folder.meeting_ids().map(str::to_owned).collect();
        if ids.is_empty() {
            return;
        }
        let h = &mut a.history;
        h.in_folder = true;
        let first = h.next;
        cx.latest(READ, move || {
            let result = read_filtered(&path, Section::All, 0., first, Some(&ids));
            command(Command::Loaded(result))
        });
    }
}
