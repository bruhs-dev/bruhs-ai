use super::super::{Content, Permission, Prompt};
use super::{Action, Button, Command, Context, Form, Key, View, QUESTION_ADVANCE};
use bruhs_models::{
    api::QuestionUpload,
    ids::ThreadId,
    logic::attachments::{MAX_FILES_PER_MESSAGE, TOO_MANY_FILES},
    Uuid,
};
use peel::{button, label, row, ButtonBinding};
use std::{future::Future, ops::Range, path::PathBuf, pin::Pin, sync::Arc};

pub(in crate::chat::permission) const JOB: Key = "question-files";

/// A change to the files staged for one answer. The host owns the upload
/// and resolves its ID when the provider accepts the answer.
#[derive(Clone)]
pub enum QuestionFile {
    Path(PathBuf),
    Clipboard(Arc<[u8]>),
    Remove,
}

type ResultFile = Result<(), String>;
type Delivery = Pin<Box<dyn Future<Output = ResultFile>>>;
type SendFile = Arc<dyn Fn(QuestionUpload, QuestionFile) -> Delivery + Send + Sync>;

#[derive(Clone)]
pub(super) struct Host {
    thread: ThreadId,
    request: String,
    send: SendFile,
}

impl Permission {
    /// Enable native picker and clipboard uploads for a structured question.
    #[must_use]
    pub fn with_question_files<F: Future<Output = ResultFile> + 'static>(
        mut self,
        thread: ThreadId,
        send: impl Fn(QuestionUpload, QuestionFile) -> F + Send + Sync + 'static,
    ) -> Self {
        if let Prompt::Question(question) = &mut self.prompt {
            question.files = Some(Host {
                thread,
                request: self.id.clone(),
                send: Arc::new(move |upload, source| Box::pin(send(upload, source))),
            });
        }
        self
    }
}

struct Offer {
    upload: QuestionUpload,
    source: Option<QuestionFile>,
    failure: Option<String>,
}

#[derive(Default)]
pub(super) struct Files {
    offers: Vec<Offer>,
    pub(super) current: usize,
    pub(super) pending: bool,
    pub(super) notice: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Event {
    Picked(Result<Vec<PathBuf>, String>),
    Paste(Range<usize>),
    Finished(Vec<(Uuid, ResultFile)>),
    Removed(Uuid, ResultFile),
}

impl Event {
    pub(in crate::chat::permission) fn completion(&self) -> bool {
        matches!(self, Self::Finished(_) | Self::Removed(..))
    }
}

fn action(key: u64, editor: u64, event: Event) -> Action {
    Action::Permission(Command::File(key, editor, event))
}

impl super::super::Live {
    pub(in crate::chat) fn question_paste(
        &self,
        key: u64,
        selection: Range<usize>,
    ) -> Option<Action> {
        let review = self.conversations.get(&key)?.reviews.front()?;
        let Content::Question(form) = &review.content else {
            return None;
        };
        (!review.busy && form.accepts_files())
            .then(|| action(key, form.editor_id, Event::Paste(selection)))
    }
}

impl Files {
    pub(super) fn ready_through(&self, position: usize) -> bool {
        !self.pending
            && self
                .offers
                .iter()
                .all(|offer| offer.upload.question > position || offer.source.is_none())
    }

    pub(super) fn interrupt(&mut self) {
        self.pending = false;
        for offer in &mut self.offers {
            if offer.source.is_some() && offer.failure.is_none() {
                offer.failure = Some("Attachment interrupted. Retry or remove it.".into());
            }
        }
    }

    pub(super) fn edited(&self) -> bool {
        self.pending || !self.offers.is_empty()
    }
}

impl Form {
    pub(super) fn accepts_files(&self) -> bool {
        self.request.files.is_some() && self.request.items[self.position].allow_custom
    }

    fn offer(&self) -> Option<&Offer> {
        self.files
            .offers
            .iter()
            .filter(|o| o.upload.question == self.position)
            .nth(self.files.current)
    }

    fn count(&self) -> usize {
        self.files
            .offers
            .iter()
            .filter(|o| o.upload.question == self.position)
            .count()
    }

    pub(super) fn file_controls(&self, key: u64, binding: &ButtonBinding) -> View<Action> {
        let count = self.count();
        let control = |id, text: &'static str, event| {
            let name = match event {
                Button::Attach => "Attach files to the answer",
                Button::PreviousFile => "Previous attachment",
                Button::NextFile => "Next attachment",
                Button::RemoveFile(_) => "Remove attachment",
                Button::RetryFile(_) => "Retry attachment",
                _ => text,
            };
            button(id, text, super::press(key, binding, event))
                .control_style(peel::ControlStyle {
                    accessibility_label: Some(name.into()),
                    text: crate::appearance::theme().body,
                    radius: 6,
                    ..Default::default()
                })
                .background(peel::Rgb::from_hex(
                    crate::appearance::prose().palette.surface[2],
                ))
                .corner_radius(6)
                .button_binding(binding)
                .enabled(!self.files.pending)
        };
        let mut controls = vec![control(
            "question-attach",
            if count == 0 { "Attach files" } else { "+" },
            Button::Attach,
        )
        .width(if count == 0 { 108 } else { 32 })];
        if let Some(offer) = self.offer() {
            if count > 1 {
                controls.push(control("question-file-prev", "‹", Button::PreviousFile).width(28));
            }
            let name = if count > 1 {
                format!("{}/{} {}", self.files.current + 1, count, offer.upload.name)
            } else {
                offer.upload.name.clone()
            };
            controls.push(label("question-file-name", name));
            if count > 1 {
                controls.push(control("question-file-next", "›", Button::NextFile).width(28));
            }
            if offer.failure.is_some() {
                controls.push(
                    control(
                        "question-file-retry",
                        "Retry",
                        Button::RetryFile(offer.upload.upload_id),
                    )
                    .width(54),
                );
            }
            controls.push(
                control(
                    "question-file-remove",
                    "Remove",
                    Button::RemoveFile(offer.upload.upload_id),
                )
                .width(68),
            );
        }
        row(controls).gap(4).height(32)
    }

    pub(super) fn file_notice(&self) -> Option<&str> {
        if self.files.pending {
            return Some("Updating attachments…");
        }
        self.files
            .notice
            .as_deref()
            .or_else(|| self.offer()?.failure.as_deref())
    }

    pub(super) fn file_button(&mut self, key: u64, button: Button, cx: &mut Context<Action>) {
        if self.files.pending || !self.accepts_files() {
            return;
        }
        let editor = self.editor_id;
        self.files.notice = None;
        let count = self.count();
        match button {
            Button::Attach => {
                if !cx.pick_files("Attach files to the answer", move |paths| {
                    action(key, editor, Event::Picked(paths.map_err(|e| e.to_string())))
                }) {
                    self.files.notice = Some("The file picker is unavailable.".into());
                }
            }
            Button::PreviousFile if count > 1 => {
                self.files.current = (self.files.current + count - 1) % count
            }
            Button::NextFile if count > 1 => self.files.current = (self.files.current + 1) % count,
            Button::RetryFile(id) => {
                let Some(offer) = self.offer().filter(|offer| offer.upload.upload_id == id) else {
                    return;
                };
                let Some(source) = offer.source.clone() else {
                    return;
                };
                self.send_files(key, vec![(offer.upload.clone(), source)], cx);
            }
            Button::RemoveFile(id) => {
                let Some(offer) = self.offer().filter(|o| o.upload.upload_id == id) else {
                    return;
                };
                if offer.source.is_some() {
                    self.forget(id);
                    return;
                }
                let host = self.request.files.as_ref().expect("file service");
                let result = (host.send)(offer.upload.clone(), QuestionFile::Remove);
                self.files.pending = true;
                cx.local_for(JOB, key, async move {
                    action(key, editor, Event::Removed(id, result.await))
                });
            }
            _ => {}
        }
    }

    fn forget(&mut self, id: Uuid) {
        self.files.offers.retain(|o| o.upload.upload_id != id);
        self.answers[self.position].attachments.retain(|a| *a != id);
        self.files.current = self.files.current.min(self.count().saturating_sub(1));
    }

    fn send_files(
        &mut self,
        key: u64,
        batch: Vec<(QuestionUpload, QuestionFile)>,
        cx: &mut Context<Action>,
    ) {
        if batch.is_empty() {
            return;
        }
        let send = self
            .request
            .files
            .as_ref()
            .expect("file service")
            .send
            .clone();
        let editor = self.editor_id;
        self.files.pending = true;
        cx.local_for(JOB, key, async move {
            let mut results = Vec::with_capacity(batch.len());
            for (upload, source) in batch {
                results.push((upload.upload_id, send(upload, source).await));
            }
            action(key, editor, Event::Finished(results))
        });
    }

    fn add_files(
        &mut self,
        key: u64,
        sources: impl IntoIterator<Item = (String, QuestionFile)>,
        cx: &mut Context<Action>,
    ) {
        let Some(host) = &self.request.files else {
            return;
        };
        let mut batch = Vec::new();
        self.files.notice = None;
        for (name, source) in sources {
            if self.files.offers.len() >= MAX_FILES_PER_MESSAGE {
                self.files.notice = Some(TOO_MANY_FILES.into());
                break;
            }
            let upload = QuestionUpload {
                thread_id: host.thread.clone(),
                request_id: host.request.clone(),
                question: self.position,
                upload_id: Uuid::new_v4(),
                name,
            };
            self.files.offers.push(Offer {
                upload: upload.clone(),
                source: Some(source.clone()),
                failure: None,
            });
            batch.push((upload, source));
        }
        self.files.current = self.count().saturating_sub(1);
        self.send_files(key, batch, cx);
    }

    pub(in crate::chat::permission) fn file_event(
        &mut self,
        key: u64,
        editor: u64,
        event: Event,
        cx: &mut Context<Action>,
    ) {
        if self.editor_id != editor || !self.accepts_files() {
            return;
        }
        if !event.completion() {
            cx.cancel(QUESTION_ADVANCE);
        }
        let paths = match event {
            Event::Picked(Ok(paths)) if !self.files.pending => paths,
            Event::Picked(Err(error)) => {
                self.files.notice = Some(error);
                return;
            }
            Event::Paste(range) => {
                let transfer = cx.paste_transfer();
                if !transfer.files.is_empty() {
                    transfer.files
                } else if let Some(image) = transfer.image {
                    if !self.files.pending {
                        self.add_files(
                            key,
                            [(
                                format!("paste.{}", image.format.extension()),
                                QuestionFile::Clipboard(image.bytes.into()),
                            )],
                            cx,
                        );
                    }
                    return;
                } else {
                    let Some(text) = cx.paste_text() else { return };
                    let answer = &mut self.answers[self.position].text;
                    if answer.get(range.clone()).is_none() {
                        return;
                    }
                    answer.replace_range(range.clone(), &text);
                    let caret = range.start + text.len();
                    cx.focus_after_edit(
                        "question-text",
                        peel::edit::TextEdit {
                            range,
                            text,
                            selection: caret..caret,
                        },
                    );
                    return;
                }
            }
            Event::Finished(results) if self.files.pending => {
                self.files.pending = false;
                for (id, result) in results {
                    if let Some(offer) = self
                        .files
                        .offers
                        .iter_mut()
                        .find(|o| o.upload.upload_id == id)
                    {
                        offer.failure = result.err();
                        if offer.failure.is_none() {
                            offer.source = None;
                            self.answers[self.position].attachments.push(id);
                        }
                    }
                }
                if let Some(index) = self
                    .files
                    .offers
                    .iter()
                    .filter(|o| o.upload.question == self.position)
                    .position(|o| o.failure.is_some())
                {
                    self.files.current = index;
                }
                return;
            }
            Event::Removed(id, result) if self.files.pending => {
                self.files.pending = false;
                match result {
                    Ok(()) => self.forget(id),
                    Err(error) => self.files.notice = Some(error),
                }
                return;
            }
            _ => return,
        };
        if !self.files.pending && !paths.is_empty() {
            self.add_files(
                key,
                paths.into_iter().map(|path| {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    (name, QuestionFile::Path(path))
                }),
                cx,
            );
        }
    }
}
