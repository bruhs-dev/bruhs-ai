use super::{History, Message, Role};
use bruhs_models::{
    logic::{
        composer_text::without_uploaded_file_labels,
        text::is_legacy_agent_error_text,
        transcript::{duration_ms, EMPTY_COMPLETION},
    },
    mobile::{text_slice, text_tail, MobileMessage, MobileTextPage, MobileTurn, TEXT_BYTES},
};
use sha2::{Digest, Sha256};

impl Message {
    fn phone_turn(&self) -> Option<MobileTurn> {
        if self.role != "assistant" {
            return None;
        }
        if self.streaming {
            return Some(MobileTurn::Running {
                started_at_ms: self.started_at_ms?,
            });
        }
        Some(if self.interrupted_by_restart || self.stopped {
            MobileTurn::Stopped
        } else if self.error.is_some()
            || self.content.trim().is_empty()
            || self.content == EMPTY_COMPLETION
        {
            MobileTurn::Failed
        } else {
            MobileTurn::Finished
        })
    }

    fn phone_notice(&self) -> Option<&'static str> {
        match self.phone_turn()? {
            MobileTurn::Stopped if self.interrupted_by_restart => {
                Some("The computer restarted before the agent finished.")
            }
            MobileTurn::Stopped => Some("Response stopped."),
            MobileTurn::Failed if self.error.is_some() => {
                Some("The agent couldn’t finish. Check the error on your computer.")
            }
            MobileTurn::Failed => Some("The agent finished without a text reply."),
            _ => None,
        }
    }

    fn phone_body(&self) -> &str {
        if is_legacy_agent_error_text(&self.content, self.error.as_deref()) {
            return "";
        }
        without_uploaded_file_labels(&self.content, &self.files)
    }

    fn phone_reference(&self, index: usize, content: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(index.to_le_bytes());
        hash.update(self.role.as_bytes());
        hash.update(self.started_at_ms.unwrap_or_default().to_le_bytes());
        hash.update(content.len().to_le_bytes());
        hash.update(text_tail(content, TEXT_BYTES).1.as_bytes());
        format!("{:x}", hash.finalize())
    }
}

impl History {
    pub(crate) fn phone_eligible(&self) -> bool {
        self.messages
            .iter()
            .all(|m| !m.local_only && matches!(m.role.parse(), Ok(Role::User | Role::Assistant)))
    }

    pub(crate) fn phone_last_turn(&self) -> Option<MobileTurn> {
        self.messages.last()?.phone_turn()
    }

    pub(crate) fn phone_len(&self) -> usize {
        self.messages.len()
    }

    pub(crate) fn phone_row(&self, index: usize, budget: usize) -> Option<MobileMessage> {
        let message = self.messages.get(index)?;
        let content = message.phone_body();
        let notice = message.phone_notice();
        let body = if content.trim().is_empty() {
            notice.unwrap_or(content)
        } else {
            content
        };
        let (byte_offset, text) = text_tail(body, budget);
        Some(MobileMessage {
            at_ms: message.completed_at_ms.or(message.started_at_ms),
            duration_ms: duration_ms(
                message.started_at_ms,
                message.completed_at_ms,
                message.duration_ms,
            ),
            index,
            role: message.role.clone(),
            text: text.to_owned(),
            byte_offset,
            full_bytes: body.len(),
            streaming: message.streaming,
            notice: notice.map(str::to_owned),
            reference: message.phone_reference(index, content),
        })
    }

    pub(crate) fn phone_text(
        &self,
        index: usize,
        reference: &str,
        offset: usize,
        revision: Option<&str>,
    ) -> Option<MobileTextPage> {
        if offset > 0 && revision.is_none() {
            return None;
        }
        let message = self.messages.get(index)?;
        let content = message.phone_body();
        if reference != message.phone_reference(index, content) {
            return None;
        }
        let (text, next_offset) = text_slice(content, offset, TEXT_BYTES).ok()?;
        let actual = format!("{:x}", Sha256::digest(content.as_bytes()));
        if revision.is_some_and(|r| r != actual) {
            return None;
        }
        Some(MobileTextPage {
            text: text.to_owned(),
            offset,
            next_offset,
            revision: actual,
            source_truncated: false,
        })
    }
}
