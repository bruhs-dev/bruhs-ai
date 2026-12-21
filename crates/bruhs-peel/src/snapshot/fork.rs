use super::*;
use bruhs_models::logic::portable::{PortableMessage, PortablePart, PortableToolCall};
use peel::{label, row, spacer, Context, ControlStyle, View};

#[derive(Clone, Debug, PartialEq, serde::Serialize, Deserialize)]
pub(crate) struct ForkContext {
    pub(crate) parent: String,
    pub(crate) title: String,
    pub(crate) history: Vec<PortableMessage>,
}

#[cfg(test)]
#[path = "fork/tests.rs"]
mod tests;

const SOURCE_HEIGHT: u16 = 32;
const SOURCE_INSET: u16 = 16;
const SOURCE_ICON: u16 = 14;
const SOURCE_GAP: u16 = 8;

fn with_attachment_names(message: &StoredMessage) -> String {
    let text = bruhs_models::logic::composer_text::without_uploaded_file_labels(
        &message.content,
        &message.files,
    )
    .trim();
    if message.files.is_empty() {
        return text.to_owned();
    }
    let names: Vec<_> = message.files.iter().map(|f| f.name.as_str()).collect();
    let separator = if text.is_empty() { "" } else { "\n" };
    format!("{text}{separator}[Attachments: {}]", names.join(", "))
}

fn portable(message: &StoredMessage) -> PortableMessage {
    let mut parts = Vec::new();
    if !message.thinking.trim().is_empty() {
        parts.push(PortablePart::Thinking(message.thinking.clone()));
    }
    parts.extend(message.tool_calls.iter().map(|call| {
        PortablePart::ToolCall(PortableToolCall {
            id: call.id.clone(),
            tool: call.tool.clone(),
            input: call.input.clone(),
            output: call.output.clone(),
            is_error: call.is_error,
        })
    }));
    let text = with_attachment_names(message);
    if !text.trim().is_empty() {
        parts.push(PortablePart::Text(text));
    }
    PortableMessage {
        role: Role::parse_lossy(&message.role),
        parts,
        started_at_ms: message.started_at_ms,
        model: message.model.clone(),
    }
}

impl Message {
    fn finished(&self) -> bool {
        self.has_meta() && !self.stopped
    }
}

impl History {
    pub(crate) fn inherit_placement(&mut self, parent: &Self) {
        self.root.clone_from(&parent.root);
        self.branch.clone_from(&parent.branch);
        self.place.clone_from(&parent.place);
        self.place.cleanup_busy = false;
        self.place.lock();
    }

    pub(crate) fn fork(&self) -> Option<&Arc<ForkContext>> {
        self.fork.as_ref()
    }

    pub(crate) fn set_fork(&mut self, fork: Option<Arc<ForkContext>>) {
        self.fork = fork;
    }

    pub(super) fn fork_history(&self) -> Option<&[PortableMessage]> {
        self.fork.as_deref().map(|fork| fork.history.as_slice())
    }

    pub(crate) fn thread_markdown(&self, title: &str) -> String {
        use bruhs_models::logic::portable::{transcript_markdown, IMPORT_CONTEXT_MAX_CHARS};
        let local: Vec<_> = self
            .messages
            .iter()
            .filter(|m| {
                matches!(Role::parse_lossy(&m.role), Role::User | Role::Assistant)
                    && !m.streaming
                    && !m.local_only
                    && !m.interrupted_by_restart
                    && m.error.is_none()
            })
            .map(|m| portable(m))
            .collect();
        let inherited = self.fork_history().unwrap_or_default();
        let title = if self.messages.first().is_some_and(|m| m.local_only) {
            "Conversation"
        } else {
            title
        };
        transcript_markdown(
            title,
            "bruhs",
            inherited.iter().chain(&local),
            IMPORT_CONTEXT_MAX_CHARS,
        )
    }

    pub(crate) fn can_fork(&self, index: usize) -> bool {
        let Some((reply, earlier)) = self.messages.get(..=index).and_then(<[_]>::split_last) else {
            return false;
        };
        Role::parse_lossy(&reply.role) == Role::Assistant
            && reply.finished()
            && earlier
                .iter()
                .rev()
                .find(|m| Role::parse_lossy(&m.role) != Role::Tool)
                .is_some_and(|m| Role::parse_lossy(&m.role) == Role::User)
    }

    fn fork_through(&self, index: usize, parent: String, title: String) -> ForkContext {
        let mut history = self
            .fork
            .as_ref()
            .map(|fork| fork.history.clone())
            .unwrap_or_default();
        history.extend(
            self.messages[..=index]
                .iter()
                .filter(|m| {
                    Role::parse_lossy(&m.role) != Role::Tool
                        && !m.streaming
                        && !m.local_only
                        && m.error.is_none()
                })
                .map(|m| portable(m)),
        );
        ForkContext {
            parent,
            title,
            history,
        }
    }
}

fn caption_width(caption: &str) -> u16 {
    let chars = u16::try_from(caption.chars().count()).unwrap_or(u16::MAX / 8);
    chars.saturating_mul(31) / 4 + 2
}

fn truncated(caption: &str, room: u16) -> String {
    if caption_width(caption) <= room {
        return caption.to_owned();
    }
    let fits = usize::from(room.saturating_sub(2).saturating_mul(4) / 31);
    let mut cut: String = caption.chars().take(fits.saturating_sub(1)).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

impl Sidebar {
    pub(crate) fn fork_from_reply(&mut self, index: usize, cx: &mut Context<crate::Action>) {
        let parent = &self.threads[&self.current];
        if !parent.reply.can_fork(index) {
            return;
        }
        let fork = parent
            .reply
            .fork_through(index, self.current.clone(), parent.title.clone());
        let title = format!("{} fork", parent.title);
        let project = parent.project;
        let model = parent.model.clone();
        let access_override = parent.access_override;
        let key = self.insert_thread(project, crate::ThreadStart::Fork, model, cx);
        let id = self.id(key).to_owned();
        let child = self.threads.get_mut(&id).expect("new fork");
        child.title = title;
        child.access_override = access_override;
        child.reply.set_fork(Some(Arc::new(fork)));
        self.save_new_thread(&id, cx);
        self.query.clear();
        self.refresh();
        self.activate_thread(key, cx);
    }

    pub(crate) fn open_fork_source(&mut self, cx: &mut Context<crate::Action>) {
        let Some(parent) = self.threads[&self.current]
            .reply
            .fork()
            .map(|fork| fork.parent.clone())
        else {
            return;
        };
        if let Some(key) = self.threads.get(&parent).map(|t| t.key) {
            self.activate_thread(key, cx);
        }
    }

    pub(crate) fn fork_source(&self, width: f64) -> Option<View<crate::Action>> {
        let fork = self.threads[&self.current].reply.fork()?;
        let parent = self.threads.get(&fork.parent).map(|t| t.title.as_str());
        let title = parent.unwrap_or(&fork.title);
        let muted = Rgb::from_hex(appearance::prose().palette.text[4]);
        let text = TextStyle {
            foreground: Some(muted),
            size: 12,
            ..appearance::small_label()
        };
        let link = "Open original thread";
        let link_width = parent.map_or(0, |_| {
            bruhs_ui::controls::Controls::small_width(link, false) + SOURCE_GAP
        });
        let room = bruhs_models::num::ToIntSaturating::to_u16_saturating(width)
            .saturating_sub(2 * SOURCE_INSET + SOURCE_ICON + SOURCE_GAP + link_width);
        let caption = truncated(&format!("Forked from {title}"), room);
        let mut items = vec![
            spacer().width(SOURCE_INSET),
            label("fork-source-icon", "")
                .control_style(ControlStyle {
                    text,
                    svg: Some(appearance::tinted_icon(icons::GIT_BRANCH, muted)),
                    svg_size: Some(SOURCE_ICON),
                    ..Default::default()
                })
                .width(SOURCE_ICON)
                .height(SOURCE_ICON),
            label("fork-source", caption.clone())
                .control_style(ControlStyle {
                    text,
                    line_height: Some(f64::from(SOURCE_HEIGHT)),
                    ..Default::default()
                })
                .width(caption_width(&caption))
                .height(SOURCE_HEIGHT),
        ];
        if parent.is_some() {
            let surface = appearance::theme().window;
            let title = link;
            items.push(
                appearance::controls()
                    .small_button(
                        "open-fork-source",
                        title,
                        None,
                        crate::Action::Meta(MetaEvent::OpenForkSource),
                        bruhs_ui::controls::ButtonStyle::Ghost,
                        surface,
                    )
                    .width(bruhs_ui::controls::Controls::small_width(title, false)),
            );
        }
        items.push(spacer());
        Some(
            row(items)
                .gap(SOURCE_GAP)
                .center_items()
                .height(SOURCE_HEIGHT),
        )
    }
}
