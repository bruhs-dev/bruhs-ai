use super::*;
use bruhs_models::coordination::{TaskMessage, TaskState};
use bruhs_models::logic::rich_response::markdown_with_allowed_images;
use bruhs_ui::text::document::parse_markdown;
use peel::TextAction;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) enum Link {
    Open(Arc<str>),
    Done(Arc<str>, bool),
}

pub(super) struct Transcript {
    messages: Vec<TaskMessage>,
    body: TextSnapshot,
    state: TaskState,
    title: String,
    live: String,
    error: Option<String>,
    pub(super) actions: Rc<[TextAction<Action>]>,
}

fn answer(out: &mut TextBuffer, source: &str) {
    let safe = markdown_with_allowed_images(source, &Default::default());
    appearance::transcript().append(out, &parse_markdown(&safe));
    out.set_paragraph(None);
}

fn render(messages: &[TaskMessage]) -> TextSnapshot {
    let mut out = TextBuffer::default();
    let prose = appearance::transcript();
    let (ink, mut bubble) = crate::snapshot::user_bubble(&prose);
    bubble.before = 10;
    for message in messages {
        if message.role == "user" {
            out.set_paragraph(Some(bubble));
            out.push_styled(&message.text, ink);
            out.push_styled("\n", ink);
            out.set_paragraph(None);
        } else {
            answer(&mut out, &message.text);
            out.push_styled("\n", prose.body);
        }
        out.push("\n");
    }
    out.snapshot()
}

impl Page {
    pub(super) fn render_project(&mut self, thread: LinkedThread) {
        let previous = self
            .transcript
            .as_deref()
            .filter(|_| self.refreshing && self.history.is_some());
        let same = previous.filter(|old| {
            old.messages.len() == thread.messages.len()
                && old
                    .messages
                    .iter()
                    .zip(&thread.messages)
                    .all(|(a, b)| a.role == b.role && a.text == b.text)
        });
        if same.is_some_and(|old| {
            old.state == thread.state
                && old.title == thread.title
                && old.live == thread.live_output
                && old.error == thread.error
        }) {
            return;
        }
        let body = same.map_or_else(|| render(&thread.messages), |old| old.body.clone());
        let mut text = self
            .history
            .as_ref()
            .filter(|_| previous.is_some())
            .map(|old| TextBuffer::for_document(&old.identity()))
            .unwrap_or_default();
        let theme = appearance::theme();
        text.push_styled(
            &format!("{} · {}\n\n", thread.title, project::status(thread.state)),
            theme.secondary,
        );
        text.push_snapshot(&body);
        if !thread.live_output.is_empty() {
            answer(&mut text, &thread.live_output);
        }
        if let Some(error) = &thread.error {
            let (ink, panel) = crate::snapshot::error_row(theme.secondary, theme.window);
            text.push("\n\n");
            text.set_paragraph(Some(panel));
            text.push_styled(error, ink);
        }
        let next = text.snapshot();
        let mut actions = Vec::new();
        crate::panel::append_links(&next, &mut actions, |url| {
            act(Change::Link(Link::Open(url)))
        });
        self.transcript = Some(Box::new(Transcript {
            body,
            messages: thread.messages,
            title: thread.title,
            state: thread.state,
            live: thread.live_output,
            error: thread.error,
            actions: actions.into(),
        }));
        self.history = Some(next);
    }

    pub(super) fn follow_link(
        &self,
        change: Link,
        backend: Option<Arc<dyn crate::panel::Backend>>,
        cx: &mut Context<Action>,
    ) {
        let url = match &change {
            Link::Open(url) | Link::Done(url, _) => url,
        };
        let current_link = self.transcript.as_ref().is_some_and(|t| {
            t.actions.iter().any(|a| {
                matches!(&a.action, Action::Folder(Event::Linked(Change::Link(Link::Open(current))))
                    if Arc::ptr_eq(current, url))
            })
        });
        if self.history.is_none()
            || self.draft.reviewing()
            || self.project_overlay().is_some()
            || !current_link
        {
            return;
        }
        if let Link::Done(_, ok) = change {
            if !ok {
                cx.announce("Couldn’t open the link.");
            }
            return;
        }
        let Some(host) = backend else {
            cx.announce("Opening links is unavailable here.");
            return;
        };
        let url = url.clone();
        if !cx.submit("linked-project-url", move || {
            let result = if url.starts_with("mailto:") {
                host.open_mail(&url)
            } else {
                host.open_preview(&url)
            };
            act(Change::Link(Link::Done(url, result.is_ok())))
        }) {
            cx.announce("A link is already opening.");
        }
    }
}
