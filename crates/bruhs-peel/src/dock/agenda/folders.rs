use super::*;
use bruhs_models::{folder_name, MeetingFolder, MeetingFolderItem};
use peel::input;

#[derive(Default)]
pub(super) struct Folders {
    keys: Keys,
    pub(super) compact: bool,
    pub(super) unavailable: bool,
    filter: Option<HashSet<String>>,
    rows: Rows,
    pub(super) selected: Option<usize>,
    pub(super) filing: Rows,
    prompt: Option<Prompt>,
}

enum Prompt {
    Choose,
    Name {
        index: Option<usize>,
        value: String,
        note: Option<String>,
    },
    Delete(usize),
}

#[derive(Clone)]
pub(crate) enum Command {
    All,
    Choose,
    Select(u64),
    New,
    Rename,
    Name(String),
    Delete,
    Save,
    Cancel,
    File(u64, bool),
    Toggle(u64),
}

fn command(cmd: Command) -> Action {
    edit(Edit::Folder(cmd))
}

impl Folders {
    pub(super) fn includes(&self, id: &str) -> bool {
        self.filter.as_ref().is_none_or(|ids| ids.contains(id))
    }
}

impl Agenda {
    pub(crate) fn import_folders(&mut self, raw: &serde_json::value::RawValue) {
        let parsed = serde_json::from_str(raw.get()).map_err(std::io::Error::from);
        if parsed.and_then(|data| self.load_folders(data)).is_err() {
            self.folders.unavailable = true;
        }
    }

    fn refresh_folder_filter(&mut self) {
        self.folders.filter = self
            .current_folder()
            .map(|folder| folder.note_ids().map(str::to_owned).collect());
    }

    pub(crate) fn load_folders(&mut self, data: Arc<Vec<MeetingFolder>>) -> std::io::Result<()> {
        let mut ids = HashSet::new();
        if data
            .iter()
            .any(|f| f.id.trim().is_empty() || !ids.insert(&f.id))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Ambiguous meeting folder identity",
            ));
        }
        self.meeting_folders = data;
        self.rebuild_folders();
        Ok(())
    }

    pub(super) fn prepare_folders(&mut self, compact: bool) {
        self.folders.compact = compact;
        if !compact && matches!(self.folders.prompt, Some(Prompt::Choose)) {
            self.folders.prompt = None;
        }
    }

    pub(super) fn folder_open(&self) -> bool {
        self.folders.prompt.is_some()
    }

    pub(super) fn leave_folder(&mut self) {
        self.folders.selected = None;
        self.folders.filter = None;
    }

    pub(super) fn current_folder(&self) -> Option<&MeetingFolder> {
        self.meeting_folders.get(self.folders.selected?)
    }

    pub(super) fn rebuild_folders(&mut self) {
        self.refresh_folder_filter();
        let folders = &mut self.folders;
        folders.keys.extend(self.meeting_folders.len());
        let ids: HashSet<_> = self.notes.iter().map(|n| n.id.as_str()).collect();
        folders.rows = Rows::new(
            folders
                .keys
                .values
                .iter()
                .copied()
                .zip(self.meeting_folders.iter())
                .map(|(id, f)| {
                    let count = f.note_ids().filter(|note| ids.contains(note)).count()
                        + f.meeting_ids().count();
                    let item = Item::new(id, f.name.as_str());
                    if count == 0 {
                        item
                    } else {
                        item.trailing(count.to_string())
                    }
                }),
        )
        .expect("unique folder keys");
    }

    pub(super) fn begin_filing(&mut self, id: String, new: bool) {
        let item = MeetingFolderItem::Note(id);
        self.folders.filing = Rows::new(
            self.folders
                .keys
                .values
                .iter()
                .copied()
                .zip(self.meeting_folders.iter())
                .enumerate()
                .map(|(i, (key, folder))| {
                    Item::new(key, folder.name.as_str()).checked(
                        folder.contains(&item) || (new && self.folders.selected == Some(i)),
                    )
                }),
        )
        .expect("unique note folder keys");
    }

    pub(super) fn filing_changed(&self) -> bool {
        let Some(Form::Note(note)) = &self.form else {
            return false;
        };
        let item = MeetingFolderItem::Note(note.id.clone());
        self.folders
            .filing
            .items()
            .iter()
            .zip(self.meeting_folders.iter())
            .enumerate()
            .any(|(i, (row, folder))| {
                let initial = folder.contains(&item)
                    || (note.expected.is_none() && self.folders.selected == Some(i));
                row.checked != Some(initial)
            })
    }

    pub(super) fn file_note(&mut self, key: u64, value: Option<bool>) {
        let rows = &mut self.folders.filing;
        let Some(i) = rows.position(key) else { return };
        let mut items = rows.items().to_vec();
        let flag = &mut items[i].checked;
        *flag = Some(value.unwrap_or(!flag.unwrap_or_default()));
        *rows = Rows::new(items).expect("unchanged keys");
    }

    pub(super) fn save_filing(&mut self, id: &str, delete: bool) -> bool {
        let item = MeetingFolderItem::Note(id.to_owned());
        let mut changed = false;
        for (i, row) in self.folders.filing.items().iter().enumerate() {
            let filed = !delete && row.checked == Some(true);
            if self.meeting_folders[i].contains(&item) != filed {
                let folder = &mut Arc::make_mut(&mut self.meeting_folders)[i];
                if filed {
                    folder.items.push(item.clone());
                } else {
                    folder.items.retain(|it| it != &item);
                }
                changed = true;
            }
        }
        self.folders.filing = Rows::default();
        self.rebuild_folders();
        changed
    }

    fn folder_list(&self) -> View<Action> {
        let folders = &self.folders;
        let list = list_box("meeting-folders", "Folders", folders.rows.clone(), |key| {
            command(Command::Select(key))
        });
        if let Some(i) = folders.selected {
            let key = folders.keys.values[i];
            list.active_row(key)
        } else {
            list.without_default_selection()
        }
    }

    pub(super) fn filing_list(&self) -> Option<View<Action>> {
        let rows = &self.folders.filing;
        let first = rows.items().first()?;
        Some(
            list_box("note-folders", "File note in folders", rows.clone(), |id| {
                command(Command::Toggle(id))
            })
            .on_check(|id, checked| command(Command::File(id, checked)))
            .initial_selection(first.id)
            .height(
                32 * u16::try_from(rows.items().len().min(3))
                    .expect("at most three visible folders"),
            ),
        )
    }

    pub(super) fn notes_button(&self) -> View<Action> {
        appearance::controls().sidebar_action(
            "meeting-notes",
            if self.notes.is_empty() {
                "Notes".to_owned()
            } else {
                format!("Notes  {}", self.notes.len())
            },
            icons::FILE_TEXT,
            command(Command::All),
            self.current_folder().is_none() && self.history.section.is_none(),
        )
    }
    pub(super) fn folder_section(&self, body: &mut Vec<View<Action>>, saved: bool) {
        let controls = appearance::controls();
        let nav: Vec<_> = if saved {
            vec![
                self.history.button(history::Section::All),
                self.notes_button(),
                self.history.button(history::Section::FollowUps),
                self.history.button(history::Section::Decisions),
            ]
        } else {
            vec![self.notes_button()]
        };
        let rows = u16::try_from(nav.len()).expect("meeting views");
        body.push(column(nav).gap(2).height(rows * 34 - 2));
        body.push(style::section("meeting-folders-heading", "Folders", 15, 34));
        if self.folders.unavailable {
            body.push(
                label(
                    "meeting-folder-unavailable",
                    "These folders can’t be read. Notes are still available.",
                )
                .height(52)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    wrap_label: true,
                    ..Default::default()
                }),
            );
            return;
        }
        if !self.meeting_folders.is_empty() {
            let list = self.folder_list();
            body.push(if self.meeting_folders.len() <= 3 {
                list.height(
                    36 * u16::try_from(self.meeting_folders.len()).expect("short folder list"),
                )
            } else {
                list
            });
        }
        body.push(controls.sidebar_action(
            "meeting-folder-new",
            "New folder",
            icons::PLUS,
            command(Command::New),
            false,
        ));
        if self.current_folder().is_some() {
            body.push(
                row([
                    button("meeting-folder-rename", "Rename", command(Command::Rename)),
                    button(
                        "meeting-folder-delete",
                        "Delete folder",
                        command(Command::Delete),
                    ),
                ])
                .height(30),
            );
        }
    }

    pub(super) fn folder_button(&self) -> View<Action> {
        button(
            "meeting-folder-choose",
            self.current_folder().map_or("Folders", |f| f.name.as_str()),
            command(Command::Choose),
        )
        .height(30)
    }

    pub(super) fn create_note_folder(&mut self, cx: &mut Context<Action>) {
        let Some(note) = self.saved_note() else {
            return;
        };
        if self.folders.unavailable {
            return;
        }
        self.folders.prompt = Some(Prompt::Name {
            index: None,
            value: String::new(),
            note: Some(note.id.clone()),
        });
        cx.focus("meeting-folder-name");
    }

    pub(super) fn folder_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let prompt = self.folders.prompt.as_ref()?;
        let dismiss = command(Command::Cancel);
        let cancel = button("meeting-folder-cancel", "Cancel", dismiss.clone());
        let mut body = vec![];
        let max_height = match prompt {
            Prompt::Choose => {
                self.folder_section(&mut body, false);
                body.push(cancel.height(32));
                420.
            }
            Prompt::Name { index, value, note } => {
                body.push(
                    heading(
                        "meeting-folder-heading",
                        if note.is_some() {
                            "New folder for this note"
                        } else if index.is_some() {
                            "Rename folder"
                        } else {
                            "New folder"
                        },
                    )
                    .height(25),
                );
                body.push(
                    input("meeting-folder-name", "Folder name", value, |text| {
                        command(Command::Name(text))
                    })
                    .select_on_focus()
                    .on_submit(command(Command::Save))
                    .on_cancel(dismiss.clone())
                    .height(34),
                );
                body.push(
                    row([
                        cancel,
                        button("meeting-folder-save", "Save", command(Command::Save))
                            .enabled(folder_name(value).is_some()),
                    ])
                    .height(32),
                );
                152.
            }
            Prompt::Delete(index) => {
                let name = &self.meeting_folders.get(*index)?.name;
                body.push(
                    heading("meeting-folder-heading", format!("Delete “{name}”?")).height(28),
                );
                body.push(
                    label(
                        "meeting-folder-warning",
                        "Your notes and recordings will stay on this device.",
                    )
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: appearance::theme().body,
                        ..Default::default()
                    }),
                );
                body.push(
                    row([
                        cancel,
                        appearance::destructive(
                            "meeting-folder-confirm",
                            "Delete folder",
                            command(Command::Save),
                        ),
                    ])
                    .height(32),
                );
                176.
            }
        };
        let width = (bounds.width - 24.).clamp(0., 390.);
        let height = (bounds.height - 24.).clamp(0., max_height);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .padding(16)
                .gap(8)
                .background(appearance::theme().surface)
                .corner_radius(12),
            dismiss,
        })
    }
}

impl Sidebar {
    pub(super) fn edit_folder(&mut self, cmd: Command, cx: &mut Context<Action>) {
        let can_file = self.local_writable();
        let a = &mut self.dock.agenda;
        if a.form.is_some()
            && (!a.inline_note() || matches!(cmd, Command::File(..) | Command::Toggle(_)))
        {
            if matches!(a.form, Some(Form::Note(_))) && !a.confirm {
                match cmd {
                    Command::File(id, desired) => a.file_note(id, Some(desired)),
                    Command::Toggle(id) => a.file_note(id, None),
                    _ => {}
                }
            }
            return;
        }
        let current_note = a.saved_note().map(|n| n.id.clone());
        let folders = &mut a.folders;
        if folders.unavailable && !matches!(cmd, Command::All | Command::Cancel | Command::Choose) {
            return;
        }
        let compact = folders.compact;
        let mut focus = if compact {
            "meeting-folder-choose"
        } else {
            "meeting-folders"
        };
        let mut changed = false;
        match cmd {
            Command::Cancel => {
                if let Some(prompt) = folders.prompt.take() {
                    if matches!(prompt, Prompt::Name { note: Some(_), .. }) {
                        focus = "note-file";
                    } else if !compact && matches!(prompt, Prompt::Name { index: None, .. }) {
                        focus = "meeting-folder-new";
                    }
                    cx.focus(focus);
                }
                return;
            }
            Command::Name(value) => {
                if let Some(Prompt::Name { value: field, .. }) = &mut folders.prompt {
                    *field = value;
                }
                return;
            }
            Command::Save => {
                match folders.prompt.as_ref() {
                    Some(Prompt::Name { index, value, note }) => {
                        let Some(name) = folder_name(value) else {
                            return;
                        };
                        let data = Arc::make_mut(&mut a.meeting_folders);
                        if let Some(note) = note {
                            if !can_file || current_note.as_ref() != Some(note) {
                                return;
                            }
                            let mut folder = MeetingFolder::new(Uuid::new_v4().to_string(), name);
                            folder.items.push(MeetingFolderItem::Note(note.clone()));
                            data.push(folder);
                            folders.prompt = None;
                            a.rebuild_folders();
                            if let Some(Form::Note(draft)) = &a.form {
                                a.begin_filing(draft.id.clone(), false);
                            }
                            cx.focus("note-file");
                            self.schedule_checkpoint(cx, false);
                            return;
                        } else if let Some(index) = index {
                            data[*index].name = name;
                        } else {
                            folders.selected = Some(data.len());
                            data.push(MeetingFolder::new(Uuid::new_v4().to_string(), name));
                            a.query.clear();
                        }
                    }
                    Some(Prompt::Delete(i)) => {
                        Arc::make_mut(&mut a.meeting_folders).remove(*i);
                        folders.keys.values.remove(*i);
                        folders.selected = None;
                        if !compact {
                            focus = "meeting-notes";
                        }
                    }
                    _ => return,
                }
                changed = true;
            }
            _ if matches!(
                folders.prompt,
                Some(Prompt::Name { .. } | Prompt::Delete(_))
            ) =>
            {
                return
            }
            Command::Choose => {
                folders.prompt = Some(Prompt::Choose);
                cx.focus("meeting-notes");
                return;
            }
            Command::All => {
                folders.selected = None;
                if !compact {
                    focus = "meeting-notes";
                }
            }
            Command::Select(key) => {
                let Some(i) = folders.rows.position(key) else {
                    return;
                };
                folders.selected = Some(i);
            }
            Command::New | Command::Rename => {
                let index = if matches!(cmd, Command::Rename) {
                    let Some(i) = folders.selected else { return };
                    Some(i)
                } else {
                    None
                };
                let value = index
                    .map(|i| a.meeting_folders[i].name.clone())
                    .unwrap_or_default();
                folders.prompt = Some(Prompt::Name {
                    index,
                    value,
                    note: None,
                });
                cx.focus("meeting-folder-name");
                return;
            }
            Command::Delete => {
                let Some(i) = folders.selected else { return };
                folders.prompt = Some(Prompt::Delete(i));
                cx.focus("meeting-folder-cancel");
                return;
            }
            Command::File(..) | Command::Toggle(_) => return,
        }
        a.history.clear(cx);
        folders.prompt = None;
        a.dismiss_note_page(cx);
        if changed {
            a.rebuild_folders();
            if let Some(copy) = self.workspace_copy.as_mut() {
                copy.save_meeting_folders(a.meeting_folders.clone(), cx);
            }
        }
        if !changed {
            a.refresh_folder_filter();
        }
        a.refresh(true, &self.dock.board.items);
        self.load_folder_recordings(cx);
        cx.focus(focus);
        if changed {
            self.schedule_checkpoint(cx, false);
        }
    }
}
