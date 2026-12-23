use super::{EpochMs, History, Message, Role, StoredMessage};
use crate::chat::Event;
use bruhs_models::api::UsageInfo;
use bruhs_models::logic::attachments::UploadedFile;
use bruhs_models::logic::portable::{
    thread_context, with_import_context, PortableMessage, PortablePart, PortableToolCall,
};
use bruhs_models::logic::rich_response::{rewrite_response_media, CHOICE_FENCE};
use std::{collections::BTreeMap, sync::Arc};

impl StoredMessage {
    pub(crate) fn sample(content: &str) -> Arc<Self> {
        Arc::new(Self {
            role: "assistant".into(),
            content: content.into(),
            ..Default::default()
        })
    }
}

impl History {
    pub(crate) fn first_user_message(&self) -> Option<&Arc<StoredMessage>> {
        self.messages
            .iter()
            .find(|m| m.role == "user")
            .map(|m| &m.data)
    }

    pub(crate) fn can_retry(&self) -> bool {
        matches!(self.messages.as_slice(), [.., question, reply]
            if !question.local_only && !reply.local_only && question.role == "user" && !question.content.trim().is_empty()
            && reply.role == "assistant" && reply.error.is_some() && !reply.streaming)
    }

    pub(crate) fn failed_turn(&self) -> Option<(Option<i64>, Option<i64>, usize)> {
        let last = self
            .messages
            .last()
            .filter(|m| m.role == "assistant" && m.error.is_some() && !m.streaming)?;
        Some((
            last.started_at_ms,
            last.completed_at_ms,
            self.messages.len(),
        ))
    }

    pub(crate) fn take_failed_prompt(
        &mut self,
        valid: impl Fn(&UploadedFile) -> bool,
    ) -> Option<(String, Vec<UploadedFile>)> {
        if !self.can_retry()
            || !self.messages[self.messages.len() - 2]
                .files
                .iter()
                .all(valid)
        {
            return None;
        }
        self.changes.take();
        self.messages.pop();
        let question = Arc::unwrap_or_clone(self.messages.pop()?.data);
        self.expanded = false;
        self.forget_rows_from(self.messages.len());
        self.has_activity = self
            .messages
            .iter()
            .any(|message| message.has_activity(self.visibility));
        self.invalidate();
        Some((question.content, question.files))
    }

    pub(crate) fn reset_wrapping(&mut self) {
        if !self.messages.is_empty()
            && (self.text.get().is_some()
                || self.messages.iter().any(|m| m.rendered.get().is_some()))
        {
            self.invalidate();
            for message in &mut self.messages {
                message.rendered.take();
            }
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.text.take();
        self.stream.take();
        self.actions.take();
        self.closing_links.take();
    }

    pub(crate) fn retry_prompt(&self, title: &str, prompt: &str) -> Option<String> {
        self.conversation_context(title)
            .map(|context| with_import_context(&context, prompt))
    }

    pub(crate) fn conversation_context(&self, title: &str) -> Option<String> {
        self.context_with_history(title, self.fork_history())
    }

    pub(super) fn context_with_history(
        &self,
        title: &str,
        history: Option<&[PortableMessage]>,
    ) -> Option<String> {
        let title = if self.messages.first().is_some_and(|m| m.local_only) {
            "Conversation"
        } else {
            title
        };
        let messages: Vec<_> = self
            .messages
            .iter()
            .filter(|m| !m.local_only && m.error.is_none())
            .filter_map(|m| {
                let mut parts = Vec::new();
                if !m.thinking.trim().is_empty() {
                    parts.push(PortablePart::Thinking(m.thinking.clone()));
                }
                parts.extend(m.tool_calls.iter().map(|call| {
                    PortablePart::ToolCall(PortableToolCall {
                        id: call.id.clone(),
                        tool: call.tool.clone(),
                        input: call.input.clone(),
                        output: call.output.clone(),
                        is_error: call.is_error,
                    })
                }));
                if !m.content.trim().is_empty() {
                    parts.push(PortablePart::Text(m.content.clone()));
                }
                (!parts.is_empty()).then(|| PortableMessage {
                    role: Role::parse_lossy(&m.role),
                    parts,
                    started_at_ms: m.started_at_ms,
                    model: None,
                })
            })
            .collect();
        if let Some(history) = history {
            use bruhs_models::logic::portable::{transcript_markdown, IMPORT_CONTEXT_MAX_CHARS};
            Some(transcript_markdown(
                title,
                "bruhs",
                history.iter().chain(&messages),
                IMPORT_CONTEXT_MAX_CHARS,
            ))
        } else {
            thread_context(title, &messages)
        }
    }

    pub(crate) fn transcript_snapshot(&self, owner: Option<u64>) -> peel::TextSnapshot {
        let text = self.snapshot(owner);
        let finalized = self
            .live_turn()
            .map_or_else(|| text.utf16_len(), |_| self.tail.get());
        text.clone().with_final_snippets_before(finalized)
    }

    pub(crate) fn live_turn(&self) -> Option<(Option<i64>, bool)> {
        let message = self.messages.last().filter(|m| m.streaming)?;
        Some((
            message.started_at_ms,
            message.content.is_empty()
                && message.thinking.is_empty()
                && message.tool_calls.is_empty(),
        ))
    }

    pub(crate) fn answering_with(&mut self, model: &str) {
        if let Some(message) = self.messages.last_mut() {
            Arc::make_mut(&mut message.data).model = Some(model.to_owned());
        }
    }

    pub(crate) fn begin(&mut self, prompt: String, files: Vec<UploadedFile>) {
        self.document = Default::default();
        self.media.clear();
        self.invalidate();
        self.messages.push(
            StoredMessage {
                role: "user".into(),
                content: prompt,
                files,
                ..StoredMessage::default()
            }
            .into(),
        );
        self.messages.push(Message {
            streaming: true,
            data: Arc::new(StoredMessage {
                role: "assistant".into(),
                started_at_ms: Some(EpochMs::now().as_millis()),
                ..Default::default()
            }),
            ..Message::default()
        });
    }

    pub(crate) fn apply(&mut self, event: Event) -> Option<usize> {
        use bruhs_ui::diff::changes_file;
        let current = self.messages.last_mut().expect("assistant placeholder");
        let message = Arc::make_mut(&mut current.data);
        let mut edits_changed = false;
        match event {
            Event::Text(text) => {
                if text.is_empty() {
                    return None;
                }
                message.content.push_str(&text);
                if let Some(answer) = current.rendered.get_mut() {
                    if !text.contains(CHOICE_FENCE) && answer.try_append(&text) {
                        if let Some(buffer) = self.stream.get_mut() {
                            if buffer.extend_snapshot(&answer.snapshot()) {
                                let next = buffer.snapshot();
                                if let Some(placed) = self.starts.get_mut().last_mut() {
                                    placed.body.end = next.utf16_len();
                                }
                                self.text = next.into();
                                return None;
                            }
                        }
                        self.invalidate();
                        return None;
                    }
                }
                current.rendered.take();
                self.invalidate();
                return None;
            }
            Event::Thinking(text) => message.thinking.push_str(&text),
            Event::Tool(mut tool) => {
                tool.text_offset = Some(message.content.len());
                edits_changed = changes_file(&tool);
                message.tool_calls.push(tool);
            }
            Event::Output { id, text, error } => {
                if let Some(call) = message.tool_calls.iter_mut().find(|tool| tool.id == id) {
                    edits_changed = changes_file(call);
                    call.output = Some(text);
                    call.is_error = error;
                    edits_changed |= changes_file(call);
                } else {
                    message
                        .tool_calls
                        .push(bruhs_models::logic::transcript::ToolCall {
                            id,
                            text_offset: Some(message.content.len()),
                            tool: "Tool result".into(),
                            input: serde_json::Value::Null,
                            output: Some(text),
                            is_error: error,
                        });
                }
            }
            Event::Usage(usage) => {
                message.usage = Some(keep_window(usage, message.usage));
                return None;
            }
            Event::Media(bindings) => {
                self.media.extend(bindings);
                if !rewrite_media(message, &self.media) {
                    return None;
                }
                current.rendered.take();
            }
            Event::Files(files) => {
                if files.is_empty() {
                    return None;
                }
                message.files.extend(files);
            }
            Event::Result {
                answer,
                duration_ms,
                usage,
            } => {
                message.duration_ms = Some(duration_ms);
                if let Some(usage) = usage {
                    message.usage = Some(keep_window(usage, message.usage));
                }
                let filled = message.content.trim().is_empty() && message.content != answer;
                if filled {
                    message.content = answer;
                }
                if !(rewrite_media(message, &self.media) | filled) {
                    return None;
                }
                current.rendered.take();
            }
            Event::Permission(_)
            | Event::PermissionCancelled(_)
            | Event::Session(_)
            | Event::Limited(_)
            | Event::Secret(_)
            | Event::SecretResolved(_)
            | Event::Done
            | Event::Failed(_)
            | Event::Threads(_)
            | Event::Blocked(_) => {
                unreachable!("turn lifecycle event")
            }
        }
        self.has_activity |= current.has_activity(self.visibility);
        self.invalidate();
        edits_changed.then(|| {
            self.refresh_changes();
            self.messages.len() - 1
        })
    }

    pub(crate) fn finish(&mut self, stopped: bool, error: Option<String>) {
        let current = self.messages.last_mut().expect("assistant placeholder");
        current.streaming = false;
        let message = Arc::make_mut(&mut current.data);
        if !stopped && error.is_none() && message.content.is_empty() {
            message.content = bruhs_models::logic::transcript::EMPTY_COMPLETION.into();
        }
        message.stopped = stopped;
        message.error = error;
        message.completed_at_ms = message
            .started_at_ms
            .zip(message.duration_ms)
            .map(|(start, ms)| start.saturating_add(i64::try_from(ms).unwrap_or(i64::MAX)))
            .or_else(|| Some(EpochMs::now().as_millis()));
        if super::media::worth_parsing(&message.content) || message.content.contains(CHOICE_FENCE) {
            current.rendered.take();
        }
        if !stopped
            && message.error.is_none()
            && current.rendered.get().is_some()
            && message.tool_calls.is_empty()
        {
            if let Some(buffer) = self.stream.take() {
                self.close_turn(buffer);
            }
        } else {
            let links = self.actions.take();
            self.invalidate();
            self.closing_links.set(links);
        }
    }
}

fn keep_window(mut usage: UsageInfo, prior: Option<UsageInfo>) -> UsageInfo {
    usage.context_tokens = usage
        .context_tokens
        .or_else(|| prior.and_then(|prior| prior.context_tokens));
    usage
}

fn rewrite_media(message: &mut StoredMessage, media: &BTreeMap<String, String>) -> bool {
    if media.is_empty() {
        return false;
    }
    let content = rewrite_response_media(&message.content, media);
    if content == message.content {
        return false;
    }
    message.content = content;
    true
}

#[cfg(test)]
mod event_tests;
mod steer;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_streamed_markdown_reuses_completed_paragraphs() {
        use bruhs_ui::text::work;
        let mut history = History::default();
        history.begin("question".into(), Vec::new());
        let source = "Completed **paragraph**.\n\n".repeat(1000) + "Final paragraph";
        history.apply(Event::Text(source));
        let first = history.snapshot(None).clone();
        work::take();
        let new = "More café 🍊 with `code`.\n\nNext";
        for chunk in ["\n", "\n", new, " answer"] {
            history.apply(Event::Text(chunk.into()));
            history.snapshot(None);
        }
        history.finish(false, None);
        let last = history.snapshot(None);
        let measured = work::take();
        assert_eq!(
            measured.source_bytes,
            new.len(),
            "reparsed unchanged history"
        );
        assert_eq!(measured.paragraphs, 2);
        assert_eq!(last.appended_since(&first), Some(first.text().len()));
        assert!(crate::snapshot::prose(last, &history.reveals())
            .ends_with("Final paragraph\n\nMore café 🍊 with code.\n\nNext answer"));
    }

    #[test]
    fn sidebar_streamed_markdown_matches_fresh_text_and_styles() {
        for chunks in [
            &[
                "Tail", " café", "2", " ", "**bold", "**", "!", "\n\nNew", " tail",
            ][..],
            &["[old][id]\n\nTail", " grows", "\n\n[id]: /url", "\n"],
            &[
                "before\n\n```rust\n",
                "let x",
                " = 1;",
                "\n```",
                "\n\nTail",
                " end",
            ],
            &["one", "\n---", "\n\n- a", "\n- b", "\n\n", "Different"],
            &[
                "   ",
                "🍊",
                "**été",
                "**",
                " ",
                "x",
                "\r\n\r\nPlain",
                " words",
            ],
        ] {
            let mut history = History::default();
            history.begin("hi".into(), Vec::new());
            let mut source = String::new();
            for chunk in chunks {
                source.push_str(chunk);
                history.apply(Event::Text((*chunk).into()));
                let staged = history.snapshot(None);
                let mut fresh = History::default();
                fresh.begin("hi".into(), Vec::new());
                fresh.apply(Event::Text(source.clone()));
                let rebuilt = fresh.snapshot(None);
                assert_eq!(staged.text(), rebuilt.text(), "{source:?}");
                let expand = |text: &peel::TextSnapshot| {
                    let mut styles = vec![None; text.utf16_len()];
                    for run in text.runs() {
                        styles[run.utf16].fill(Some(run.style));
                    }
                    styles
                };
                assert!(expand(staged) == expand(rebuilt), "{source:?}");
            }
            let stream = history.snapshot(None).clone();
            history.finish(false, None);
            let done = history.snapshot(None).clone();
            assert_eq!(
                stream.text(),
                crate::snapshot::prose(&done, &history.reveals())
            );
            history.begin("next".into(), Vec::new());
            assert!(!history.snapshot(None).same_document(&stream));
        }
    }
}
