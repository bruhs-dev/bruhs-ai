use super::*;
use crate::chat::devices::Host;
use bruhs_models::{
    coordination::{linked_thread::LinkedAttachment, TaskState},
    delivery::generation::GenerationOptions,
    logic::composer_text::{exceeds_message_limit, MESSAGE_LIMIT_HINT},
    reactive::LinkedThreadReply,
};
use bruhs_ui::input::SendShortcut;
use peel::{Shortcut, ShortcutFocus, ShortcutKey, ShortcutPress};

const FIELD: &str = "linked-reply";
const SEND: &str = "linked-send";
const WRITE: &str = "linked-reply-write";

/// An initial message or reply bound to one shared checkout and thread.
pub struct Reply {
    pub path: String,
    pub thread: Thread,
    pub payload: LinkedThreadReply,
    pub retry: bool,
    pub attachments: Vec<LinkedAttachment>,
    pub start: Option<GenerationOptions>,
}

#[derive(Clone)]
pub(crate) enum Edit {
    Draft(String),
    Send(u64),
    Sent(Weak<()>, Result<Uuid, String>),
    Keep,
    Discard,
}

fn change(edit: Edit) -> Action {
    act(Change::Reply(edit))
}

#[derive(Default)]
pub(super) struct Draft {
    id: u64,
    pub(super) switch: Option<u64>,
    text: String,
    attempted: Option<LinkedThreadReply>,
    attempted_files: Vec<LinkedAttachment>,
    pub(super) files: Vec<LinkedAttachment>,
    pub(super) fresh: bool,
    sending: Option<Arc<()>>,
    allowed: bool,
    active: bool,
    discard: bool,
    after_discard: Option<Box<Action>>,
    pub(super) notice: Option<String>,
}

mod scheduled;

impl Draft {
    pub(super) fn bind(&mut self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        *self = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            ..Self::default()
        };
    }

    pub(super) fn authorize(&mut self, allowed: bool, state: Option<TaskState>) {
        self.allowed = allowed;
        self.active = state.is_some_and(|s| s.active() || s == TaskState::Ready);
    }

    pub(super) fn allowed(&self) -> bool {
        self.allowed
    }
    pub(super) fn sending(&self) -> bool {
        self.sending.is_some()
    }
    pub(super) fn dirty(&self) -> bool {
        !self.files.is_empty() || !self.text.is_empty() || self.attempted.is_some()
    }
    pub(super) fn composing(&self) -> bool {
        self.allowed || self.dirty()
    }
    pub(super) fn confirm(&mut self, cx: &mut Context<Action>) {
        self.discard = !self.discard;
        self.after_discard = None;
        self.switch = None;
        cx.focus(if self.discard { "linked-keep" } else { FIELD });
    }
    pub(super) fn reviewing(&self) -> bool {
        self.discard
    }

    pub(super) fn locked(&self) -> bool {
        self.fresh && self.attempted.is_some()
    }
    fn retry(&self) -> Option<&LinkedThreadReply> {
        self.attempted
            .as_ref()
            .filter(|r| r.message == self.text.trim() && self.files == self.attempted_files)
    }
    fn ready(&self) -> bool {
        self.allowed
            && !self.sending()
            && (!self.active || self.retry().is_some())
            && (!self.locked() || self.retry().is_some())
            && (!self.text.trim().is_empty() || !self.files.is_empty())
            && !exceeds_message_limit(self.text.trim())
    }
    pub(super) fn review(&self) -> View<Action> {
        column([
            label("linked-discard-prompt", "Discard the unsent reply?").height(32),
            row([
                button("linked-keep", "Keep editing", change(Edit::Keep)),
                button("linked-discard", "Discard reply", change(Edit::Discard)),
            ])
            .height(32),
        ])
        .gap(10)
    }
    pub(super) fn composer(&self, shortcut: SendShortcut) -> View<Action> {
        self.reply_controls(shortcut, None)
    }

    pub(super) fn workspace_composer(
        &self,
        shortcut: SendShortcut,
        bar: View<Action>,
        height: u16,
    ) -> View<Action> {
        self.reply_controls(shortcut, Some((bar, height)))
    }

    fn hint(&self) -> Option<&str> {
        if self.sending() {
            Some("Sending reply…")
        } else if exceeds_message_limit(self.text.trim()) {
            Some(MESSAGE_LIMIT_HINT)
        } else if self.locked() && self.retry().is_none() {
            Some("Restore your original message to retry, or go back to discard.")
        } else if !self.allowed {
            Some("Reply access unavailable. Your draft stays here.")
        } else if self.active && self.retry().is_none() {
            Some("The host is working. This thread updates automatically.")
        } else {
            self.notice.as_deref()
        }
    }
    fn field(&self, shortcut: SendShortcut, name: &str) -> View<Action> {
        let id = self.id;
        let field = peel::editor(FIELD, name, id, &self.text, |s| change(Edit::Draft(s)));
        if shortcut.requires_modifier(&self.text) {
            field.on_command(crate::chat::composer::plain_newline)
        } else {
            field.on_submit(change(Edit::Send(id)))
        }
    }
    fn reply_controls(
        &self,
        shortcut: SendShortcut,
        tools: Option<(View<Action>, u16)>,
    ) -> View<Action> {
        let mut controls = Vec::new();
        let hint = self.hint();
        if let Some(hint) = hint {
            controls.push(label("linked-reply-status", hint).height(28).control_style(
                ControlStyle {
                    wrap_label: true,
                    ..Default::default()
                },
            ));
        }
        let id = self.id;
        let field = self.field(shortcut, "Reply to shared conversation");
        let title = if self.retry().is_some() && !self.sending() {
            "Retry"
        } else if self.fresh {
            "Start"
        } else {
            "Send"
        };
        let submit = button(SEND, title, change(Edit::Send(id)))
            .width(68)
            .height(32)
            .enabled(self.ready());
        if let Some((bar, height)) = tools {
            let composer = appearance::composer();
            let radius = crate::tokens::CHAT_COMPOSER_RADIUS;
            let field = field.control_style(ControlStyle {
                fill: Some(composer.fill),
                placeholder: Some(composer.placeholder),
                caret: Some(composer.caret),
                selection: Some(composer.selection),
                text: peel::TextStyle {
                    foreground: Some(composer.value),
                    font: appearance::prompt_font(),
                    size: crate::tokens::APP_INPUT_TEXT_SIZE,
                    ..appearance::theme().body
                },
                text_padding: Some((6, 5)),
                ..Default::default()
            });
            let input = if self.active && self.retry().is_none() {
                field.height(50)
            } else {
                row([field, submit]).gap(6).height(50).center_items()
            };
            let card = column([input, bar])
                .gap(4)
                .padding(8)
                .background(composer.fill)
                .corner_radius(radius - 1);
            let total = height + 72;
            controls.push(
                column([card])
                    .padding(1)
                    .background(composer.border)
                    .corner_radius(radius)
                    .height(total),
            );
            return column(controls)
                .gap(4)
                .height(total + if hint.is_some() { 32 } else { 0 });
        }
        controls.push(
            row([field, submit.width(76)])
                .height(62)
                .gap(8)
                .center_items(),
        );
        column(controls)
            .gap(4)
            .height(if hint.is_some() { 94 } else { 62 })
    }
}

impl Page {
    pub(crate) fn review_navigation(&mut self, next: Action, cx: &mut Context<Action>) -> bool {
        if self.draft.sending() || self.controls.busy() {
            cx.announce("Sending reply…");
            return true;
        }
        if !self.draft.dirty() {
            return false;
        }
        if self.pending.is_some() {
            cx.announce("Checking shared access…");
            return true;
        }
        if !self.draft.reviewing() {
            self.draft.confirm(cx)
        }
        self.draft.after_discard = Some(Box::new(next));
        true
    }

    pub(super) fn reply_event(
        &mut self,
        edit: Edit,
        host: Arc<dyn Host>,
        cx: &mut Context<Action>,
    ) -> Option<Change> {
        if !matches!(self.level, Level::History) || self.pending.is_some() {
            return None;
        }
        let d = &mut self.draft;
        match edit {
            Edit::Keep if d.discard => d.confirm(cx),
            Edit::Discard if d.discard => {
                if let Some(target) = d.switch.take() {
                    *d = Draft {
                        fresh: d.fresh,
                        ..Default::default()
                    };
                    return Some(Change::Switch(target));
                }
                if let Some(next) = d.after_discard.take() {
                    cx.emit(*next)
                }
                *d = Draft {
                    fresh: d.fresh,
                    ..Default::default()
                };
                return Some(Change::Back);
            }
            _ if d.discard => {}
            Edit::Draft(text) if d.composing() => {
                d.text = text;
                d.notice = None;
            }
            Edit::Send(id) if id == d.id && d.ready() && self.history.is_some() => {
                let retry = d.retry().is_some();
                let payload = d.retry().cloned().unwrap_or_else(|| LinkedThreadReply {
                    request_id: Uuid::new_v4(),
                    message: d.text.trim().to_owned(),
                });
                let project = &self.projects[self.project];
                let reply = Reply {
                    path: project.path.clone(),
                    thread: project.threads[self.thread].clone(),
                    payload: payload.clone(),
                    attachments: d.files.clone(),
                    start: d.fresh.then(|| self.controls.options.clone()),
                    retry,
                };
                let owner = Arc::new(());
                let token = Arc::downgrade(&owner);
                let source = self.sources[self.source].clone();
                if cx.submit(WRITE, move || {
                    let result = if token.upgrade().is_some() && source.current(host.as_ref()) {
                        host.reply_link(source.id, reply, token.clone())
                    } else {
                        Err(CHANGED.into())
                    };
                    change(Edit::Sent(token, result))
                }) {
                    d.sending = Some(owner);
                    d.attempted = Some(payload);
                    d.attempted_files.clone_from(&d.files);
                    d.notice = None;
                    cx.focus(FIELD);
                }
            }
            Edit::Sent(token, result)
                if d.sending
                    .as_ref()
                    .is_some_and(|p| Weak::ptr_eq(&token, &Arc::downgrade(p))) =>
            {
                d.sending = None;
                let attempted = d.attempted.as_ref()?;
                let current = self.sources[self.source].current(host.as_ref());
                if current && matches!(result,Ok(id) if id==attempted.request_id) {
                    if d.text.trim() == attempted.message {
                        d.text.clear()
                    }
                    d.attempted = None;
                    d.fresh = false;
                    d.files.clear();
                    d.attempted_files.clear();
                    d.notice = Some("Reply sent.".into());
                    cx.announce("Reply sent.");
                } else {
                    let message = "Reply unconfirmed. Retry the same text to avoid a duplicate.";
                    d.notice = Some(message.into());
                    cx.announce(message);
                    if d.fresh {
                        return None;
                    }
                }
                return Some(Change::Refresh);
            }
            _ => {}
        }
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;

impl Sidebar {
    pub(crate) fn linked_send_shortcut(&self) -> SendShortcut {
        self.live
            .as_ref()
            .filter(|_| cfg!(target_os = "macos"))
            .map(|live| live.send_shortcut)
            .unwrap_or_default()
    }

    pub(crate) fn linked_reply_press(
        &self,
        shortcut: Shortcut,
        focus: Option<ShortcutFocus>,
    ) -> Option<ShortcutPress<Action>> {
        if !cfg!(target_os = "macos")
            || focus?.key != FIELD
            || shortcut.key != ShortcutKey::Enter
            || !shortcut.primary
            || shortcut.shift
            || shortcut.alt
        {
            return None;
        }
        let page = if let Some(picker) = &self.picker {
            picker.links.as_deref()?
        } else {
            self.linked_devices_page()?
        };
        page.project_target()?;
        if page.pending.is_some()
            || page.draft.reviewing()
            || page.project_overlay().is_some()
            || !page.draft.ready()
        {
            return None;
        }
        Some(ShortcutPress::Hold {
            action: change(Edit::Send(page.draft.id)),
            release: Box::new(|_| None),
        })
    }
}
