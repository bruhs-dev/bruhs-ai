use super::*;
use peel::{document, TextBuffer, TextSnapshot, TextStyle};

const BODY: Key = "note-content";
const CLOSE: Key = "note-back";
pub(super) struct Detail {
    id: String,
    created: i64,
    body: std::cell::RefCell<Option<(TextStyle, TextSnapshot)>>,
}

impl Detail {
    fn new(note: &MeetingNote) -> Self {
        Self {
            id: note.id.clone(),
            created: note.created_at,
            body: Default::default(),
        }
    }
    fn snapshot(&self, note: &MeetingNote, style: TextStyle) -> TextSnapshot {
        if let Some((previous, snapshot)) = self.body.borrow().as_ref() {
            if *previous == style {
                return snapshot.clone();
            }
        }
        let mut body = TextBuffer::default();
        body.set_paragraph(Some(peel::Paragraph {
            line_height: 21,
            ..Default::default()
        }));
        body.push_styled(&note.body, style);
        let snapshot = body.snapshot();
        self.body.replace(Some((style, snapshot.clone())));
        snapshot
    }

    fn current<'a>(&self, notes: &'a [MeetingNote]) -> Option<&'a MeetingNote> {
        MeetingNote::find_unique(notes, &self.id)
            .ok()
            .filter(|note| note.created_at == self.created)
    }
}

impl Agenda {
    pub(in crate::dock::agenda) fn viewing_note(&self) -> bool {
        self.link.detail.is_some()
    }

    pub(in crate::dock::agenda) fn note_back(&self) -> Option<Action> {
        if self.inline_note() {
            return Some(action(Command::Close(self.editor_id)));
        }
        self.link
            .detail
            .as_ref()
            .map(|_| action(Command::Back(self.editor_id)))
    }

    pub(in crate::dock::agenda) fn saved_note(&self) -> Option<&MeetingNote> {
        self.link.detail.as_ref()?.current(&self.notes)
    }

    pub(in crate::dock::agenda) fn dismiss_note_page(&mut self, cx: &mut Context<Action>) {
        if self.link.detail.is_some() {
            self.leave_note(cx);
        }
    }

    pub(in crate::dock::agenda) fn leave_note(&mut self, cx: &mut Context<Action>) {
        self.pause_inline();
        self.link.clear(cx);
    }

    pub(super) fn back_to_notes(&mut self, cx: &mut Context<Action>) {
        self.pause_inline();
        let Some(detail) = self.link.detail.take() else {
            return;
        };
        self.link.clear(cx);
        let index = self.targets.iter().position(|target| {
            matches!(*target,Target::Note(i) if self.notes.get(i).is_some_and(|n| n.id==detail.id && n.created_at == detail.created))
        });
        if let Some(row) = index.and_then(|i| self.rows.items().get(i)) {
            cx.select("agenda-list", row.id);
        }
        cx.focus_first_available(vec!["agenda-list", "agenda-search", "agenda-new"]);
    }

    pub(in crate::dock::agenda) fn return_to_note(&mut self, cx: &mut Context<Action>) -> bool {
        if self.link.detail.is_none() {
            return false;
        }
        if let Some(note) = self.saved_note() {
            self.link.detail = Some(Detail::new(note));
            self.link.discard = false;
            self.link.applied_editor = None;
            cx.focus(BODY);
        } else {
            self.back_to_notes(cx);
        }
        true
    }

    pub(in crate::dock::agenda) fn continue_note_edit(&mut self, cx: &mut Context<Action>) {
        let Some(note) = self.saved_note() else {
            self.finish_editor(cx);
            return;
        };
        let draft = MeetingNoteDraft::edit(note);
        self.link.detail = Some(Detail::new(note));
        self.link.applied_editor.get_or_insert(self.editor_id);
        self.editor_id += 1;
        self.begin_filing(draft.id.clone(), false);
        self.form = Some(Form::Note(draft));
        cx.announce(APPLIED);
    }

    pub(super) fn edit_saved_note(&mut self, folders: bool, cx: &mut Context<Action>) {
        let Some(note) = self.saved_note() else {
            cx.announce("This note is no longer available.");
            return;
        };
        self.begin(Form::Note(MeetingNoteDraft::edit(note)), cx);
        if folders {
            cx.focus_first_available(vec!["note-folders", "agenda-title"]);
        }
    }
}

impl Sidebar {
    pub(in crate::dock::agenda) fn open_note(&mut self, id: &str, cx: &mut Context<Action>) {
        let a = &mut self.dock.agenda;
        let note = match MeetingNote::find_unique(&a.notes, id) {
            Ok(note) => note,
            Err(err) => {
                cx.announce(err.message());
                return;
            }
        };
        a.link.clear(cx);
        if cfg!(target_os = "macos")
            && self.dock.library.available()
            && self.workspace_copy.is_none()
        {
            a.editor_id += 1;
            a.link.workspace = self.dock.library.source.clone();
            a.link.detail = Some(Detail::new(note));
            cx.focus(BODY);
        } else {
            a.begin(Form::Note(MeetingNoteDraft::edit(note)), cx);
        }
        let resume = a.returning_to_draft(id) && a.viewing_note();
        self.inspect_note(cx);
        if resume {
            self.resume_note(cx);
        }
    }

    pub(in crate::dock::agenda) fn saved_note_page(
        &self,
        compact: bool,
        bounds: Rect,
    ) -> Option<View<Action>> {
        let a = &self.dock.agenda;
        let detail = a.link.detail.as_ref()?;
        let note = a.saved_note();
        let theme = appearance::theme();
        let sidebar = self.visible && !compact;
        let width = bounds.width
            - if sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        let small = width < 520.;
        let mut toolbar = Vec::new();
        if !small {
            toolbar.push(self.dock_back(compact));
        }
        toolbar.push(item(
            CLOSE,
            "Notes",
            icons::ARROW_LEFT,
            "Back to meeting notes",
            Command::Back(a.editor_id),
            false,
            82,
        ));
        toolbar.push(spacer());
        let inline = a.inline_note();
        let failed = self.live.as_ref().is_some_and(|live| live.failed_save());
        let mut content = Vec::new();
        if let Some(note) = note {
            let writable = self.local_writable();
            if writable && a.link.retained.is_none() && !a.folders.unavailable {
                toolbar.push(item(
                    "note-file",
                    "Add to folder",
                    icons::FOLDER,
                    "Edit note folders",
                    Command::Edit(a.editor_id, true),
                    small,
                    146,
                ));
            }
            if note.recording_id.is_some() && !inline {
                toolbar.push(
                    item(
                        "note-recording",
                        "Recording",
                        icons::MIC,
                        "Open linked recording",
                        Command::Show(a.editor_id),
                        small,
                        112,
                    )
                    .enabled(a.link.available.is_some()),
                );
            }
            if let Some(resume) = a.resume_button() {
                content.push(resume);
            } else if writable {
                toolbar.push(item(
                    "note-edit",
                    "Edit",
                    icons::PENCIL,
                    "Edit note",
                    Command::Edit(a.editor_id, false),
                    false,
                    74,
                ));
            }
            if inline {
                a.inline_editor(width, writable, failed, &mut content);
            }
            content.push(
                heading("note-title", &note.title)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 20,
                            ..theme.heading
                        },
                        truncate_tail: true,
                        ..Default::default()
                    })
                    .accessibility(&note.title)
                    .height(27),
            );
            let edited = wall(note.updated_at).map_or_else(String::new, |at| {
                format!(
                    "{} {}",
                    at.format("%Y-%m-%d"),
                    at.format(bruhs_ui::clock_format::pattern())
                )
            });
            content.push(
                row([
                    label("note-edited-icon", "")
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            svg: Some(appearance::icon(icons::FILE_TEXT, "").bytes),
                            svg_size: Some(14),
                            ..Default::default()
                        })
                        .width(16),
                    label("note-edited", format!("Edited {edited}")).control_style(ControlStyle {
                        text: appearance::small_action(),
                        ..Default::default()
                    }),
                ])
                .gap(6)
                .center_items()
                .height(22),
            );
            if !inline && note.recording_id.is_some() && a.link.available.is_none() {
                let hint = if a.link.pending == Some(Purpose::Check) {
                    "Checking recording…"
                } else {
                    "Linked recording is not available locally. The note and link are retained."
                };
                content.push(
                    label("note-unavailable", hint)
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(if small { 54 } else { 36 }),
                );
            }
            content.push(spacer().height(8));
            let text = TextStyle {
                font: appearance::neon(),
                size: 14,
                ..theme.body
            };
            let body = document(BODY, "Meeting note content", detail.snapshot(note, text))
                .control_style(ControlStyle {
                    fill: Some(theme.window),
                    text_padding: Some((0, 0)),
                    text,
                    ..Default::default()
                });
            content.push(if inline {
                let lines = note.body.lines().take(14).fold(0u16, |n, line| {
                    n.saturating_add(appearance::wrapped_lines(line, width.min(760.) - 32., 9.))
                });
                body.height(lines.clamp(5, 14) * 24)
            } else {
                body
            });
        } else {
            content.push(label(
                "note-unavailable",
                "This meeting note is no longer available.",
            ));
        }
        let mut page = vec![
            row(toolbar)
                .gap(4)
                .padding_xy(10, 6)
                .height(44)
                .center_items(),
            spacer().height(1).background(appearance::overlay(
                theme.window,
                theme.heading.foreground.unwrap_or(theme.surface),
                10,
            )),
        ];
        let body = column(content)
            .padding_xy(16, if bounds.height < 480. { 16 } else { 34 })
            .gap(6);
        let body = if inline {
            body.scroll_y_fit("note-editor-scroll")
                .scroll_label("Edit meeting note and review saved content")
        } else {
            body
        };
        page.push(if width > 760. {
            row([spacer(), body.width(760), spacer()]).gap(0)
        } else {
            body
        });
        if failed {
            page.push(button("retry-save", "Save failed, retry", Action::RetrySave).height(32));
        }
        if let Some(error) = a.error.filter(|_| a.form.is_none()) {
            page.push(label("note-error", error).height(44));
        }
        Some(
            row(sidebar
                .then(|| self.sidebar(false))
                .into_iter()
                .chain([column(page).gap(0).background(theme.window)]))
            .gap(0),
        )
    }
}

fn item(
    key: Key,
    title: &str,
    icon: &'static str,
    name: &str,
    cmd: Command,
    compact: bool,
    width: u16,
) -> View<Action> {
    let style = ControlStyle {
        text: TextStyle {
            font: appearance::medium(),
            size: 13,
            ..appearance::theme().body
        },
        svg: Some(appearance::icon(icon, "").bytes),
        svg_size: Some(14),
        svg_spacing: 6,
        border: (key == "note-edit").then_some(appearance::theme().surface),
        radius: 7,
        centered: true,
        ..Default::default()
    };
    button(key, if compact { "" } else { title }, action(cmd))
        .control_style(style)
        .accessibility(name)
        .width(if compact { 34 } else { width })
        .height(30)
}
