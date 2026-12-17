//! The picker runs on the window thread. Only a confirmed upload ID may
//! enter an answer. A timeout leaves an explicit removal action.
use super::*;
use bruhs_models::{
    logic::attachments::{admit, FileKind},
    Uuid,
};
use paired::Failure;

#[derive(Clone, Copy)]
pub enum Kind {
    Document,
    Photo,
}

#[derive(Clone)]
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct Transfer {
    pub thread: String,
    pub review: MobileQuestion,
    pub index: usize,
    pub id: Uuid,
    pub file: Option<File>,
}

#[derive(Clone)]
pub struct Files {
    pub pick: fn(Kind) -> media::Pending<Option<File>>,
    pub transfer: Arc<dyn Fn(Transfer) -> Result<(), Failure> + Send + Sync>,
}

pub(super) struct Staged {
    key: u64,
    index: usize,
    id: Uuid,
    name: String,
    image_bytes: u64,
    pub(super) ready: bool,
}

#[derive(Clone)]
pub struct Edit(Event);
#[derive(Clone)]
enum Event {
    Pick(u64, Kind),
    Picked(u64, media::InputResult<Option<Arc<File>>>),
    Remove(u64),
    Done(u64, u64, bool, Result<(), Failure>),
}

fn event(e: Event) -> Action {
    Action::AnswerFile(Edit(e))
}

impl Form {
    fn stage(&mut self, file: &File) -> Result<u64, &'static str> {
        let size = u64::try_from(file.bytes.len()).expect("file size fits u64");
        let total = self.files.iter().map(|f| f.image_bytes).sum();
        let kind = admit(self.files.len(), total, &file.name, size)?;
        let key = next_page_id();
        self.files.push(Staged {
            key,
            index: self.index,
            id: Uuid::new_v4(),
            name: file.name.clone(),
            ready: false,
            image_bytes: if kind == FileKind::Image { size } else { 0 },
        });
        Ok(key)
    }

    fn complete(&mut self, key: u64, upload: bool, result: Result<(), Failure>) {
        let Some(index) = self.files.iter().position(|f| f.key == key) else {
            return;
        };
        let file = &mut self.files[index];
        if result.is_err() {
            self.error = Some("Couldn’t confirm the file. Remove it before submitting.");
        } else if upload {
            file.ready = true;
            self.answers[file.index].attachments.push(file.id);
        } else {
            self.files.remove(index);
        }
    }

    pub(super) fn file_controls(
        &self,
        theme: &Theme,
        ready: bool,
        parts: &mut Vec<View<Action>>,
    ) -> u16 {
        let pick = |key, title: &'static str, kind| {
            button(key, title, event(Event::Pick(self.page_id, kind)))
                .enabled(ready)
                .button_binding(&self.binding)
                .height(44)
                .control_style(ControlStyle {
                    accessibility_label: Some(format!("{title} for question {}", self.index + 1)),
                    ..crate::appearance::outline(theme, theme.window)
                })
        };
        parts.push(spacer().height(8));
        parts.push(
            row([
                pick("attach-file", "Attach file", Kind::Document).width(116),
                pick("attach-photo", "Attach photo", Kind::Photo).width(124),
                spacer(),
            ])
            .gap(8)
            .height(44),
        );
        let rows = Rows::new(
            self.files
                .iter()
                .filter(|f| f.index == self.index)
                .map(|f| {
                    let suffix = if f.ready { "" } else { " (unconfirmed)" };
                    Item::new(f.key, format!("Remove {}{suffix}", f.name))
                }),
        )
        .expect("unique attachment IDs");
        60 + self.action_rows(
            theme,
            "answer-files",
            "Attached files",
            rows,
            |id| event(Event::Remove(id)),
            parts,
        )
    }
}

impl Inbox {
    pub(in crate::companion) fn answer_file(&mut self, edit: Edit, cx: &mut Context<Action>) {
        let edit = edit.0;
        if let Event::Done(page, key, upload, result) = edit {
            if self.commands.file != Some(key) {
                return;
            }
            self.commands.file = None;
            if result == Err(Failure::Access) {
                cx.emit(Action::Connection(paired::Event::Failed(Failure::Access)));
            } else if let Some(History::Ready(transcript)) = &mut self.history {
                if let Some(form) = transcript.form.as_mut().filter(|f| f.page_id == page) {
                    form.complete(key, upload, result);
                }
            }
            return;
        }
        if let Event::Picked(page, _) = &edit {
            if self.commands.file != Some(*page) {
                return;
            }
            self.commands.file = None;
        }
        if !self.question_access() || !self.question_ready() {
            return;
        }
        let Some(files) = self
            .pages
            .connection
            .as_ref()
            .and_then(|c| c.answer_files.clone())
        else {
            return;
        };
        let Some(History::Ready(transcript)) = &mut self.history else {
            return;
        };
        let Some((thread, review, form)) = transcript.answer_files() else {
            return;
        };
        let page = form.page_id;
        let (key, file) = match edit {
            Event::Pick(id, kind) if id == page => {
                self.commands.file = Some(page);
                cx.local("answer-picker", async move {
                    event(Event::Picked(
                        page,
                        (files.pick)(kind).await.map(|v| v.map(Arc::new)),
                    ))
                });
                return;
            }
            Event::Picked(id, result) if id == page => {
                let file = match result {
                    Ok(None) => return,
                    Ok(Some(file)) => Arc::unwrap_or_clone(file),
                    Err(issue) => {
                        form.error = Some(issue);
                        return;
                    }
                };
                match form.stage(&file) {
                    Ok(key) => (key, Some(file)),
                    Err(issue) => {
                        form.error = Some(issue);
                        return;
                    }
                }
            }
            Event::Remove(key) => (key, None),
            _ => return,
        };
        let Some(staged) = form
            .files
            .iter_mut()
            .find(|f| f.key == key && f.index == form.index)
        else {
            return;
        };
        staged.ready = false;
        form.answers[form.index]
            .attachments
            .retain(|id| *id != staged.id);
        let upload = file.is_some();
        let transfer = Transfer {
            thread: thread.to_owned(),
            review: review.clone(),
            index: form.index,
            id: staged.id,
            file,
        };
        form.error = None;
        if cx.submit("question-file", move || {
            event(Event::Done(page, key, upload, (files.transfer)(transfer)))
        }) {
            self.commands.file = Some(key);
        } else {
            form.error = Some("Wait for the previous file to finish.");
        }
    }
}
