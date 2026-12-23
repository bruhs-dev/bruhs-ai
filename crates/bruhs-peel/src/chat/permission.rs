use super::{Action, Conversation, Event, Live, Sidebar, STREAM};
use crate::{appearance, icons, tokens};
use bruhs_models::logic::{transcript::desktop_permission_summary, user_question::QuestionReply};
mod question;
pub use question::files::QuestionFile;
mod remote;
mod tool;
use peel::{
    button, column, document, label, row, spacer, ButtonBinding, Context, ControlStyle, Rgb,
    TextBuffer, TextSnapshot, TextStyle, View,
};
use question::{Form, Questions};
use std::{future::Future, pin::Pin, sync::Arc};

const DELIVERY: &str = "permission-delivery";
type Delivery = Pin<Box<dyn Future<Output = bool>>>;

type Respond<T> = Arc<dyn Fn(T) -> Delivery + Send + Sync>;

#[derive(Clone)]
pub struct Permission {
    id: String,
    prompt: Prompt,
}

#[derive(Clone)]
enum Prompt {
    Tool {
        tool: String,
        summary: String,
        input: String,
        deliver: Respond<bool>,
    },
    Question(Questions),
}

impl Permission {
    /// The callback is invoked only after an explicit choice. A failed
    /// delivery stops the turn, never retries a decision on another request.
    pub fn new<F: Future<Output = bool> + 'static>(
        id: String,
        tool: &str,
        input: &serde_json::Value,
        deliver: impl Fn(bool) -> F + Send + Sync + 'static,
    ) -> Self {
        let summary = desktop_permission_summary(tool, input);
        Self {
            id,
            prompt: Prompt::Tool {
                tool: tool.to_owned(),
                summary: if summary.is_empty() {
                    tool.into()
                } else {
                    format!("{tool}: {summary}")
                },
                input: serde_json::to_string_pretty(input).unwrap_or_else(|_| input.to_string()),
                deliver: Arc::new(move |approved| Box::pin(deliver(approved))),
            },
        }
    }

    /// Only a valid structured question can offer an answer or skip.
    /// Return false to keep the answers for correction and explicit retry.
    pub fn question<F: Future<Output = bool> + 'static>(
        id: String,
        input: serde_json::Value,
        deliver: impl Fn(QuestionReply) -> F + Send + Sync + 'static,
    ) -> Option<Self> {
        let questions = Questions::new(input, Arc::new(move |reply| Box::pin(deliver(reply))))?;
        Some(Self {
            id,
            prompt: Prompt::Question(questions),
        })
    }
}

pub(super) struct Review {
    id: String,
    binding: ButtonBinding,
    busy: bool,
    content: Content,
    remote: std::cell::OnceCell<Option<Box<remote::Offer>>>,
}

enum Content {
    Tool {
        tool: String,
        summary: String,
        input: TextSnapshot,
        review_height: u16,
        deliver: Respond<bool>,
    },
    Question(Box<Form>),
}

#[derive(Clone)]
pub(crate) enum Command {
    Text(String),
    File(u64, u64, question::files::Event),
    Answer {
        key: u64,
        binding: ButtonBinding,
        button: question::Button,
    },
    Choose {
        key: u64,
        binding: ButtonBinding,
        approve: bool,
    },
    Delivered {
        key: u64,
        binding: ButtonBinding,
        success: bool,
    },
}

impl Conversation {
    pub(super) fn attention(&self, request: &Permission) -> Option<crate::alerts::Reason> {
        if self.reviews.iter().any(|review| review.id == request.id) {
            return None;
        }
        Some(match request.prompt {
            Prompt::Question(_) => crate::alerts::Reason::Input,
            Prompt::Tool { .. } => crate::alerts::Reason::Approval,
        })
    }

    pub(super) fn request(&mut self, key: u64, request: Permission, cx: &mut Context<Action>) {
        self.withdraw(key, &request.id, cx);
        let content = match request.prompt {
            Prompt::Tool {
                tool,
                summary,
                input,
                deliver,
            } => {
                let mut text = TextBuffer::default();
                let prose = appearance::prose();
                let plain = TextStyle {
                    font: prose.code,
                    size: 12,
                    ..prose.body
                };
                let layout = cfg!(target_os = "macos")
                    .then(|| appearance::transcript().layout)
                    .flatten();
                if let Some(layout) = layout.filter(|_| input.len() <= 64 * 1024) {
                    layout
                        .code
                        .append_highlighted(&mut text, "json", &input, plain);
                } else {
                    text.push_styled(&input, plain);
                }
                Content::Tool {
                    tool,
                    summary,
                    review_height: match input.lines().take(6).count() {
                        0..=3 => 78,
                        4 => 92,
                        5 => 110,
                        _ => 120,
                    },
                    input: text.snapshot().start_at_top(true),
                    deliver,
                }
            }
            Prompt::Question(questions) => Content::Question(Box::new(Form::new(questions))),
        };
        self.reviews.push_back(Review {
            id: request.id,
            binding: ButtonBinding::default(),
            content,
            busy: false,
            remote: Default::default(),
        });
    }

    pub(super) fn withdraw(&mut self, key: u64, id: &str, cx: &mut Context<Action>) {
        if self.reviews.front().is_some_and(|r| r.id == id) {
            cx.cancel_local_for(DELIVERY, key);
            cx.cancel_local_for(question::files::JOB, key);
        }
        self.reviews.retain(|r| r.id != id);
    }

    pub(super) fn clear_reviews(&mut self, key: u64, cx: &mut Context<Action>) {
        cx.cancel_local_for(DELIVERY, key);
        cx.cancel_local_for(question::files::JOB, key);
        self.reviews.clear();
        self.clear_secret(key, cx);
    }
}

impl Live {
    pub(crate) fn waiting(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .is_some_and(|c| !c.reviews.is_empty() || c.secret.open())
    }

    pub(crate) fn needs_answer(&self, key: u64) -> bool {
        self.conversations
            .get(&key)
            .and_then(|c| c.reviews.front())
            .is_some_and(|r| matches!(r.content, Content::Question(_)))
    }

    pub(crate) fn permission(&self, key: u64, compact: bool, height: f64) -> Option<View<Action>> {
        let review = self.conversations.get(&key)?.reviews.front()?;
        let (summary, input, review_height) = match &review.content {
            Content::Question(form) => return Some(form.view(key, review, compact, height)),
            Content::Tool {
                summary,
                input,
                review_height,
                ..
            } => (summary, input, *review_height),
        };
        let theme = crate::appearance::theme();
        let prose = crate::appearance::prose();
        let title_ink = Rgb::from_hex(tokens::DURIAN_300_DARK);
        let accent = Rgb::from_hex(tokens::DURIAN_400_DARK);
        let fill = appearance::overlay(theme.window, accent, 5);
        let border = appearance::overlay(theme.window, accent, 30);
        let divider = appearance::overlay(fill, accent, 20);
        let choice = |name, title, approve| {
            button(
                name,
                title,
                Action::Permission(Command::Choose {
                    key,
                    binding: review.binding.clone(),
                    approve,
                }),
            )
            .button_binding(&review.binding)
            .enabled(!review.busy)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: if approve {
                        Some(Rgb::from_hex(tokens::PANDAN_400_DARK))
                    } else {
                        theme.secondary.foreground
                    },
                    ..theme.secondary
                },
                svg: Some(
                    appearance::icon(if approve { icons::CHECK } else { icons::CLOSE }, "").bytes,
                ),
                centered: cfg!(target_os = "macos"),
                accessibility_label: Some(format!("{title} permission")),
                ..Default::default()
            })
        };
        let title = label(
            "permission-title",
            if !review.busy {
                "Permission needed"
            } else {
                "Sending decision…"
            },
        )
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(title_ink),
                size: 12,
                font: prose.strong,
                ..theme.body
            },
            ..Default::default()
        })
        .height(20);
        #[cfg(target_os = "macos")]
        let title = row([
            label("permission-icon", "")
                .width(14)
                .height(14)
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::ALERT_TRIANGLE, "").bytes),
                    text: TextStyle {
                        foreground: Some(title_ink),
                        ..theme.body
                    },
                    ..Default::default()
                }),
            title,
        ])
        .height(20)
        .center_items()
        .gap(8);
        let summary = label("permission-summary", summary)
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 12,
                    ..theme.body
                },
                ..Default::default()
            })
            .height(20);
        let json = document("permission-input", "Tool input", input.clone());
        let controls = row([
            choice("permission-deny", "Deny", false),
            spacer().width(1).background(divider),
            choice("permission-approve", "Approve", true),
        ])
        .height(if compact { 44 } else { 32 });
        let (body, card_height) = if cfg!(target_os = "macos") && !compact && height >= 540. {
            let divider = || spacer().height(1).background(divider);
            let body = column([
                column([title]).padding_xy(12, 7).height(34),
                divider(),
                column([summary, spacer()]).padding_xy(12, 8).height(50),
                column([json.background(theme.surface).corner_radius(12)]).padding_xy(12, 0),
                spacer().height(8),
                divider(),
                controls.height(34),
            ])
            .gap(0);
            (body, 130 + review_height)
        } else {
            let body = column([
                title,
                spacer().height(1).background(divider),
                summary,
                json,
                spacer().height(1).background(divider),
                controls,
            ])
            .padding(8)
            .gap(4);
            (body, if compact { 202 } else { 190 })
        };
        let body = body.background(fill).corner_radius(7);
        Some(
            column([body])
                .padding(1)
                .background(border)
                .corner_radius(8)
                .height(card_height),
        )
    }
}

impl Sidebar {
    pub(crate) fn permission_command(&mut self, command: Command, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let current = self.threads[&self.current].key;
        let Some(state) = live.conversations.get_mut(&match &command {
            Command::Delivered { key, .. } | Command::File(key, ..) => *key,
            _ => current,
        }) else {
            return;
        };
        let Some(review) = state.reviews.front_mut() else {
            return;
        };
        let delivery = match command {
            Command::File(key, editor, event) => {
                if review.busy || (key != current && !event.completion()) {
                    return;
                }
                if let Content::Question(form) = &mut review.content {
                    review.remote.take();
                    form.file_event(key, editor, event, cx);
                }
                return;
            }
            Command::Text(value) => {
                if let Content::Question(form) = &mut review.content {
                    if !review.busy {
                        review.remote.take();
                        form.text(value, cx);
                    }
                }
                return;
            }
            Command::Answer {
                key,
                binding,
                button,
            } if key == current && review.binding == binding && !review.busy => {
                let Content::Question(form) = &mut review.content else {
                    return;
                };
                if self.models.is_open()
                    || self.menu.is_some()
                    || self.prompts.is_open()
                    || self.picker.is_some()
                {
                    return;
                }
                review.remote.take();
                let Some(delivery) = form.press(key, &mut review.binding, button, cx) else {
                    return;
                };
                delivery
            }
            Command::Choose {
                key,
                binding,
                approve,
            } if key == current && review.binding == binding && !review.busy => {
                let Content::Tool { deliver, .. } = &review.content else {
                    return;
                };
                let deliver = deliver.clone();
                Box::pin(async move { deliver(approve).await }) as Delivery
            }
            Command::Delivered {
                key,
                binding,
                success,
            } => {
                if review.binding != binding || !review.busy {
                    return;
                }
                if !success {
                    if let Content::Question(form) = &mut review.content {
                        review.binding = ButtonBinding::default();
                        review.busy = false;
                        form.delivery_failed = true;
                        return;
                    }
                }
                state.reviews.pop_front();
                if !success {
                    let generation = state.generation;
                    cx.cancel_local_for(STREAM, key);
                    self.receive(
                        key,
                        generation,
                        Event::Blocked(
                            "The agent did not get your answer. The turn was stopped.".into(),
                        ),
                        cx,
                    );
                    return;
                }
                self.refresh_shelves();
                return;
            }
            _ => return,
        };
        review.begin(current, delivery, cx);
    }
}

impl Review {
    fn begin(&mut self, key: u64, delivery: Delivery, cx: &mut Context<Action>) {
        self.remote.take();
        self.busy = true;
        let binding = self.binding.clone();
        cx.local_for(DELIVERY, key, async move {
            Action::Permission(Command::Delivered {
                key,
                binding,
                success: delivery.await,
            })
        });
    }
}
