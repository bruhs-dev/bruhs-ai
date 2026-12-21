//! Keep platform pickers and offline recording on the window thread.
//! Never keep a live recording across a thread or foreground change.
use super::*;
use bruhs_models::mobile::{MobileScope, RESPONSE_BYTES};
use std::{future::Future, pin::Pin};

pub type InputResult<T> = Result<T, &'static str>;
pub type Pending<T> = Pin<Box<dyn Future<Output = InputResult<T>>>>;
pub type Recording = Box<dyn FnOnce() -> Pending<String>>;

#[derive(Clone, Copy)]
pub struct Device {
    pub document: fn() -> Pending<Option<String>>,
    pub permission: fn() -> Pending<()>,
    pub record: fn() -> InputResult<Recording>,
}

#[derive(Clone)]
pub enum Edit {
    Document,
    Dictate,
    Permission(InputResult<()>),
    Received(InputResult<Option<String>>),
    Timeout,
}

#[derive(Default)]
pub(super) enum Capture {
    #[default]
    Idle,
    Picking,
    Starting,
    Listening(Recording),
    Finishing,
}

impl Capture {
    pub(super) fn active(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub(super) fn control(&self) -> (&'static str, Raster) {
        match self {
            Self::Starting => ("Cancel dictation", asset!("x")),
            Self::Listening(_) => ("Finish dictation", asset!("square")),
            Self::Finishing => ("Transcribing…", asset!("loader")),
            _ => ("Dictate", asset!("mic")),
        }
    }
}

impl Inbox {
    pub(super) fn stop_media(&mut self, cx: &mut Context<Action>) {
        cx.cancel("media");
        cx.cancel("recognition-timeout");
        self.capture = Capture::Idle;
    }

    pub(super) fn media(&mut self, event: Edit, cx: &mut Context<Action>) {
        if self.commands.busy() || !self.pages.allowed(MobileScope::Prompt) {
            return;
        }
        let Some(device) = self.pages.connection.as_ref().and_then(|c| c.device_inputs) else {
            return;
        };
        let thread = self.opened().map(|v| v.id.clone());
        if thread.is_none() {
            if !self.pages.creating() || !self.pages.can_send_first() || self.opening.is_some() {
                return;
            }
            if matches!(event, Edit::Document | Edit::Dictate) {
                if !self.foreground || self.creation_access != creation::Access::Ready {
                    return;
                }
                if self.pages.tools_open() && matches!(event, Edit::Document) {
                    self.pages.close_picker();
                } else if !self.pages.form_ready() {
                    return;
                }
            }
        } else if !matches!(self.history, Some(History::Ready(_))) {
            return;
        }
        match event {
            Edit::Document if !self.capture.active() => {
                self.capture = Capture::Picking;
                self.media_error = None;
                cx.local("media", async move {
                    Action::Media(Edit::Received((device.document)().await))
                });
            }
            Edit::Dictate => match &self.capture {
                Capture::Idle if self.foreground => {
                    self.capture = Capture::Starting;
                    self.media_error = None;
                    cx.local("media", async move {
                        Action::Media(Edit::Permission((device.permission)().await))
                    });
                }
                Capture::Starting => self.stop_media(cx),
                Capture::Listening(_) => {
                    let Capture::Listening(finish) = std::mem::take(&mut self.capture) else {
                        return;
                    };
                    self.capture = Capture::Finishing;
                    cx.local("media", async move {
                        Action::Media(Edit::Received(finish().await.map(Some)))
                    });
                    cx.after(
                        "recognition-timeout",
                        std::time::Duration::from_secs(15),
                        Action::Media(Edit::Timeout),
                    );
                }
                _ => {}
            },
            Edit::Timeout if matches!(self.capture, Capture::Finishing) => {
                self.stop_media(cx);
                self.media_error = Some("The offline recognizer timed out. Try dictating again.");
            }
            Edit::Permission(permission)
                if self.foreground && matches!(self.capture, Capture::Starting) =>
            {
                match permission.and_then(|()| (device.record)()) {
                    Ok(recording) => self.capture = Capture::Listening(recording),
                    Err(reason) => {
                        self.media_error = Some(reason);
                        self.capture = Capture::Idle;
                    }
                }
            }
            Edit::Received(result)
                if matches!(self.capture, Capture::Picking | Capture::Finishing) =>
            {
                let file = matches!(self.capture, Capture::Picking);
                self.stop_media(cx);
                let text = match result {
                    Err(reason) => {
                        self.media_error = Some(reason);
                        return;
                    }
                    Ok(None) => return,
                    Ok(Some(value)) => value,
                };
                let Some(drafts) = self
                    .pages
                    .connection
                    .as_ref()
                    .and_then(|c| c.drafts.as_ref())
                else {
                    return;
                };
                let current = match &thread {
                    Some(id) => drafts.values.get(id).map_or("", String::as_str),
                    None => &self.pages.draft.text,
                };
                let join = if current.is_empty() {
                    ""
                } else if file {
                    "\n\n"
                } else if current.ends_with(char::is_whitespace) {
                    ""
                } else {
                    " "
                };
                if current.len() + join.len() + text.len() > RESPONSE_BYTES {
                    self.media_error = Some("This would exceed the 32 KiB prompt limit.");
                    return;
                }
                let value = format!("{current}{join}{text}");
                if thread.is_none() {
                    self.pages.draft.text = value;
                    if self.foreground && self.creation_access == creation::Access::Ready {
                        cx.focus("draft");
                    }
                } else {
                    cx.emit(Action::Draft(value));
                    cx.focus("message");
                }
            }
            _ => {}
        }
    }
}
