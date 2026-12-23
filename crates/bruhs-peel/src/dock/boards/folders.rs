use super::*;
use crate::projects::Project;

const RESOLVE: Key = "board-resolve-folder";
pub(super) const CHOOSE: Key = "board-choose-project";

#[derive(Clone)]
pub(super) enum Change {
    Choose,
    Selected(u64, Result<Vec<PathBuf>, ()>),
    Resolved(u64, Result<String, ()>),
}

#[derive(Default)]
pub(super) struct Folders {
    pending: Option<Pending>,
    choices: BTreeMap<String, Selection>,
    resume: BTreeMap<String, String>,
}

struct Selection {
    original: String,
    folder: String,
}
struct Pending {
    ticket: u64,
    owner: String,
    project: String,
}
impl Boards {
    pub(super) fn can_choose(&self) -> bool {
        cfg!(target_os = "macos")
            && peel::FOLDER_PICKER
            && self.storage.is_some()
            && !self.busy
            && !self.editing()
            && !self.blocked
            && self.can_replace()
    }

    pub(super) fn cancel_choice(&mut self, cx: &mut Context<Action>) {
        if self.folders.pending.take().is_some() {
            cx.cancel(RESOLVE);
            self.busy = false;
        }
    }

    pub(super) fn present(&mut self, project: String, create: bool, cx: &mut Context<Action>) {
        if self.project != project {
            if let Some(seat) = self.seat.take().filter(|_| cfg!(target_os = "macos")) {
                self.folders.resume.insert(
                    self.project.clone(),
                    seat.input.editor.document().id.clone(),
                );
            }
            self.project = project;
            self.rows = Rows::default();
            self.ids.clear();
            self.fault = None;
            self.notice.clear();
        }
        if create {
            self.folders.resume.remove(&self.project);
            cx.focus("board-chat");
            self.update(Command::New, cx);
        } else if self.seat.is_some() {
            self.focus(cx);
        } else if let Some(id) = self.folders.resume.remove(&self.project) {
            self.reopen(id, cx);
        } else {
            self.list(cx);
        }
    }
}

fn event(change: Change) -> Action {
    edit(Command::Folder(change))
}

impl Sidebar {
    fn board_chat_path(&self) -> &str {
        let thread = &self.threads[&self.current];
        thread
            .project
            .map(|_| thread.reply.project_path())
            .unwrap_or_default()
    }
    pub(super) fn board_folder(&self) -> &str {
        let chat = self.board_chat_path();
        self.dock
            .boards
            .folders
            .choices
            .get(&self.current)
            .filter(|selection| selection.original == chat)
            .map_or(chat, |selection| selection.folder.as_str())
    }

    pub(super) fn board_folder_event(
        &mut self,
        change: Change,
        active: bool,
        cx: &mut Context<Action>,
    ) {
        let pending = self.dock.boards.folders.pending.as_ref();
        let changed = pending.is_some_and(|pending| {
            pending.owner != self.current || pending.project != self.board_chat_path()
        });
        let expected = pending.map(|pending| pending.ticket);
        let board = &mut self.dock.boards;
        if !active || changed || board.editing() || !board.can_replace() {
            board.cancel_choice(cx);
            return;
        }
        let result = match change {
            Change::Choose if board.can_choose() => {
                board.next += 1;
                let ticket = board.next;
                if cx.pick_folder("Choose project folder", move |selection| {
                    event(Change::Selected(ticket, selection.map_err(|_| ())))
                }) {
                    let project = self.board_chat_path().to_owned();
                    let board = &mut self.dock.boards;
                    board.folders.pending = Some(Pending {
                        ticket,
                        owner: self.current.clone(),
                        project,
                    });
                    board.busy = true;
                } else {
                    board.notice = "The folder chooser is unavailable.".to_owned();
                }
                return;
            }
            Change::Selected(ticket, result) if expected == Some(ticket) => match result {
                Ok(mut paths) if paths.len() == 1 => {
                    let path = paths.remove(0);
                    board.next += 1;
                    let ticket = board.next;
                    if let Some(pending) = &mut board.folders.pending {
                        pending.ticket = ticket;
                    }
                    cx.latest(RESOLVE, move || {
                        event(Change::Resolved(
                            ticket,
                            Project::from_directory(&path)
                                .map(|project| project.path)
                                .map_err(|_| ()),
                        ))
                    });
                    return;
                }
                Ok(paths) if paths.is_empty() => Ok(None),
                _ => Err(()),
            },
            Change::Resolved(ticket, result) if expected == Some(ticket) => result.map(Some),
            _ => return,
        };
        board.folders.pending = None;
        board.busy = false;
        match result {
            Ok(Some(folder)) => {
                let original = self.board_chat_path().to_owned();
                let board = &mut self.dock.boards;
                board.folders.choices.insert(
                    self.current.clone(),
                    Selection {
                        original,
                        folder: folder.clone(),
                    },
                );
                board.present(folder, false, cx);
            }
            Ok(None) => board.focus(cx),
            Err(()) => {
                board.notice = "Choose an accessible project folder.".to_owned();
                board.focus(cx);
            }
        }
    }
}
