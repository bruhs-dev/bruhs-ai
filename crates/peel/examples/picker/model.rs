use peel::*;
use std::{collections::HashMap, time::Duration};

#[derive(Default)]
struct Conversation {
    draft: String,
    transcript: TextBuffer,
    paragraphs: usize,
}

fn schedule(cx: &mut Context<Action>) {
    cx.latest("reply", || {
        std::thread::sleep(Duration::from_millis(90));
        Action::Paragraph
    });
}

#[derive(Clone)]
pub enum Action {
    Edit(String),
    Matches(Rows),
    Clear,
    Open(u64),
    Reverse,
    Back,
    Draft(String),
    ToggleStream,
    Paragraph,
}

pub struct Picker {
    all: Rows,
    visible: Rows,
    query: String,
    opened: Option<u64>,
    pending: bool,
    conversations: HashMap<u64, Conversation>,
    streaming: bool,
}

impl Picker {
    pub fn sample() -> Self {
        let topics = [
            "Release notes",
            "Mobile pairing",
            "Keyboard navigation",
            "Search indexing",
            "Design review",
            "Rendering performance",
            "Meeting follow-up",
            "Weekly planning",
        ];
        let all = Rows::new((0..10_000_u32).zip(topics.into_iter().cycle()).map(
            |(index, topic)| {
                Item::new(u64::from(index), format!("{topic}   ·   #{:05}", index + 1))
            },
        ))
        .expect("unique sample IDs");
        Self {
            visible: all.clone(),
            all,
            query: String::new(),
            opened: None,
            pending: false,
            conversations: HashMap::new(),
            streaming: false,
        }
    }
}

impl App for Picker {
    type Action = Action;
    fn view(&self) -> View<Action> {
        if let Some(id) = self.opened {
            let item = &self.all.items()[self.all.position(id).expect("sample item")];
            let thread = &self.conversations[&id];
            return column([
                heading("title", item.label.as_ref()),
                label("message", "Synthetic conversation · Drafts stay in memory"),
                document("transcript", "Reply", thread.transcript.snapshot()),
                input("draft", "Write a draft", &thread.draft, Action::Draft)
                    .on_cancel(Action::Back),
                row([
                    button("back", "Back", Action::Back),
                    button(
                        "stream",
                        if self.streaming {
                            "Pause"
                        } else {
                            "Stream reply"
                        },
                        Action::ToggleStream,
                    ),
                ])
                .height(32),
            ])
            .padding(20);
        }
        let status = if self.pending {
            "Searching…".into()
        } else if self.visible.items().is_empty() {
            "No matches. Try a topic or thread number.".into()
        } else if self.visible.items().len() == 1 {
            "1 conversation".into()
        } else {
            format!("{} conversations", self.visible.items().len())
        };
        column([
            row([
                heading("title", "Conversations"),
                button("reverse", "Reverse", Action::Reverse)
                    .width(96)
                    .enabled(!self.pending),
            ])
            .height(32),
            input(
                "query",
                "Search by topic or number",
                &self.query,
                Action::Edit,
            )
            .navigates("results")
            .on_cancel(Action::Clear),
            list_box(
                "results",
                "Matching conversations",
                self.visible.clone(),
                Action::Open,
            ),
            row([
                label("count", status),
                button("clear", "Clear", Action::Clear)
                    .enabled(!self.query.is_empty())
                    .width(80),
            ])
            .height(32),
        ])
        .padding(18)
        .gap(12)
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Edit(value) if !value.is_empty() => {
                self.query = value;
                self.visible = Rows::default();
                self.pending = true;
                let query = self.query.to_lowercase();
                let all = self.all.clone();
                cx.latest("search", move || {
                    let rows = Rows::new(
                        all.items()
                            .iter()
                            .filter(|row| row.label.to_lowercase().contains(&query))
                            .cloned(),
                    )
                    .expect("subsequence has unique keys");
                    Action::Matches(rows)
                });
            }
            Action::Edit(_) | Action::Clear => {
                cx.cancel("search");
                self.query.clear();
                self.pending = false;
                self.visible = self.all.clone();
                if matches!(action, Action::Clear) {
                    cx.focus("query");
                }
            }
            Action::Matches(rows) => {
                self.pending = false;
                self.visible = rows;
            }
            Action::Open(id) => {
                self.conversations.entry(id).or_insert_with(|| {
                    let mut thread = Conversation::default();
                    thread.transcript.push("Start a reply, select some text, then scroll up while new paragraphs arrive.");
                    thread
                });
                self.opened = Some(id);
                cx.focus("back");
            }
            Action::Reverse => {
                self.visible = Rows::new(self.visible.items().iter().rev().cloned())
                    .expect("permutation has unique keys");
            }
            Action::Draft(draft) => {
                if let Some(thread) = self.opened.and_then(|id| self.conversations.get_mut(&id)) {
                    thread.draft = draft;
                }
            }
            Action::ToggleStream => {
                self.streaming = !self.streaming;
                if self.streaming {
                    schedule(cx);
                } else {
                    cx.cancel("reply");
                }
            }
            Action::Paragraph => {
                if let Some(thread) = self.opened.and_then(|id| self.conversations.get_mut(&id)) {
                    thread.paragraphs += 1;
                    let n = thread.paragraphs;
                    thread.transcript.push(&format!("\n\n{n}   🍊   The quick brown fox jumps over the lazy dog. Café · 你好 · مرحبا"));
                    if n % 100 == 0 {
                        self.streaming = false;
                    } else {
                        schedule(cx);
                    }
                }
            }
            Action::Back => {
                self.streaming = false;
                cx.cancel("reply");
                if let Some(id) = self.opened.take() {
                    cx.select("results", id);
                }
                cx.focus("query");
            }
        }
    }
}
