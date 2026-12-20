use super::*;
use crate::{appearance, icons};
use peel::{button, label, row, ControlStyle, Rgb};
use std::time::Duration;

const TIMER: &str = "chat-notice";

#[derive(Default)]
pub(super) struct Feedback {
    serial: u64,
    message: Option<(u64, String)>,
}

impl Feedback {
    pub(super) fn show(&mut self, key: u64, text: String, cx: &mut Context<Action>) {
        self.serial += 1;
        cx.announce(&text);
        self.message = Some((key, text));
        cx.after(
            TIMER,
            Duration::from_secs(8),
            Action::DismissNotice(self.serial),
        );
    }
}

impl Sidebar {
    pub(crate) fn chat_feedback(&mut self, message: &str, cx: &mut Context<Action>) {
        if let Some(live) = &mut self.live {
            live.feedback
                .show(self.threads[&self.current].key, message.to_owned(), cx);
        } else {
            cx.announce(message);
        }
    }

    pub(crate) fn dismiss_notice(&mut self, serial: u64, cx: &mut Context<Action>) {
        if let Some(live) = self.live.as_mut().filter(|l| l.feedback.serial == serial) {
            live.feedback.message = None;
            cx.cancel(TIMER);
        }
    }
}

impl Live {
    pub(crate) fn feedback_view(
        &self,
        key: u64,
        width: f64,
        answering: bool,
    ) -> Option<View<Action>> {
        let (owner, message) = self.feedback.message.as_ref()?;
        if *owner != key {
            return None;
        }
        let theme = appearance::theme();
        let surface = Rgb::from_hex(appearance::prose().palette.surface[2]);
        let close_width = if cfg!(target_os = "macos") { 24 } else { 72 };
        let available = width - f64::from(close_width + 24);
        let lines =
            appearance::wrapped_lines(message, available, 8.).min(if answering { 2 } else { 4 });
        let text = label("notice", message.as_str()).control_style(ControlStyle {
            text: theme.body,
            wrap_label: true,
            line_height: Some(20.),
            ..Default::default()
        });
        let dismiss = button(
            "dismiss-notice",
            "Dismiss",
            Action::DismissNotice(self.feedback.serial),
        )
        .control_style(ControlStyle {
            accessibility_label: Some("Dismiss notice".into()),
            ..Default::default()
        })
        .icon(appearance::icon(icons::CLOSE, "").bytes)
        .width(close_width);
        Some(
            row([text, dismiss])
                .gap(8)
                .padding_xy(8, 0)
                .height((lines * 20).max(24))
                .background(appearance::overlay(theme.window, surface, 75))
                .corner_radius(6),
        )
    }
}

impl Live {
    pub fn alert(&self, thread: &Thread) -> bool {
        self.failed_save()
            || self.missing_project(thread)
            || self.command_notice(thread).is_some()
            || invalid(thread).is_some()
            || self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.missing_retry_file || c.steer_error().is_some())
    }

    pub fn notice(&self, thread: &Thread) -> Option<View<Action>> {
        if self.failed_save() {
            return Some(button(
                "retry-save",
                "Chat save failed, retry",
                Action::RetrySave,
            ));
        }
        if thread.reply.place().unverified_scratch.is_some() {
            return Some(label(
                "notice",
                "Scratch folder could not be verified. Sending is disabled.",
            ));
        }
        if self.missing_project(thread) {
            let running = self
                .conversations
                .get(&thread.key)
                .is_some_and(|c| c.running.is_some());
            return Some(label(
                "notice",
                if self.can_change_project(thread.key) {
                    "Folder unavailable. Choose a project folder to continue."
                } else if !self.switchable {
                    "Folder unavailable. Restore the folder to continue."
                } else if running {
                    "Folder unavailable. Interrupt the reply to change folders."
                } else {
                    "Folder unavailable. Remove queued messages to change folders."
                },
            ));
        }
        if let Some(message) = self.command_notice(thread).or_else(|| invalid(thread)) {
            return Some(label("notice", message));
        }
        let state = self.conversations.get(&thread.key);
        if let Some(error) = state.and_then(Conversation::steer_error) {
            return Some(label("notice", error.to_owned()));
        }
        if state.is_some_and(|c| c.missing_retry_file) {
            return Some(label(
                "notice",
                "Copy unavailable. Attach the file again and resend.",
            ));
        }
        let queued = state.map_or(0, |c| c.queue.len());
        let provider = AgentProvider::for_model(&thread.model.id);
        let access = self.access_for(thread);
        let status = if self.needs_answer(thread.key) {
            "Needs an answer"
        } else if state.is_some_and(|c| !c.reviews.is_empty()) {
            "Needs approval"
        } else if self.secret_pending(thread.key) {
            "Needs input"
        } else if self.working(thread.key) {
            "Working"
        } else if queued > 0 {
            "Queue paused"
        } else if state.is_some_and(|c| c.desktop_history) {
            "Imported history. Replies start a new session"
        } else {
            if provider == AgentProvider::Antigravity
                && access.mode() != bruhs_models::agent::PermissionMode::BypassPermissions
            {
                return Some(label("notice", access.notice(provider)));
            }
            self.storage_warning()?
        };
        let suffix = if queued > 0 {
            format!(", {queued} queued")
        } else {
            String::new()
        };
        let mode = access.notice(provider);
        Some(label(
            "notice",
            format!("{}, {mode}, {status}{suffix}", thread.model.label()),
        ))
    }
}
