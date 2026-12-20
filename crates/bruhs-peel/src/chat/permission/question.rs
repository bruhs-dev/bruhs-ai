pub(super) mod files;
mod phone;
use super::{Action, Command, Delivery, Respond, Review};
use crate::{appearance, chat::QUESTION_ADVANCE, parse_markdown};
use bruhs_models::logic::user_question::{
    questions, validate_answers, QuestionAnswer, QuestionReply, UserQuestion,
    CHOICE_ADVANCE_DELAY_MS, MAX_ANSWER_BYTES,
};
use peel::{
    button, column, document, editor, label, row, ButtonBinding, Context, ControlStyle, Key,
    TextBuffer, TextSnapshot, TextStyle, View,
};
use std::{
    cell::OnceCell,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

#[derive(Clone)]
pub(super) struct Questions {
    files: Option<files::Host>,
    input: Arc<serde_json::Value>,
    items: Arc<[UserQuestion]>,
    deliver: Respond<QuestionReply>,
}

impl Questions {
    pub(super) fn new(input: serde_json::Value, deliver: Respond<QuestionReply>) -> Option<Self> {
        Some(Self {
            files: None,
            items: questions(&input)?.into(),
            input: Arc::new(input),
            deliver,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Button {
    Attach,
    PreviousFile,
    NextFile,
    RemoveFile(bruhs_models::Uuid),
    RetryFile(bruhs_models::Uuid),
    Toggle,
    Option(usize),
    Back,
    Next,
    Advance,
    Skip,
}

pub(super) struct Form {
    files: files::Files,
    request: Questions,
    answers: Vec<QuestionAnswer>,
    position: usize,
    collapsed: bool,
    editor_id: u64,
    description: OnceCell<TextSnapshot>,
    pub(super) delivery_failed: bool,
}

fn editor_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn press(key: u64, binding: &ButtonBinding, button: Button) -> Action {
    Action::Permission(Command::Answer {
        key,
        binding: binding.clone(),
        button,
    })
}

impl Form {
    pub(super) fn new(request: Questions) -> Self {
        Self {
            files: files::Files::default(),
            answers: vec![QuestionAnswer::default(); request.items.len()],
            request,
            position: 0,
            collapsed: false,
            editor_id: editor_id(),
            description: OnceCell::new(),
            delivery_failed: false,
        }
    }

    pub(super) fn text(&mut self, value: String, cx: &mut Context<Action>) {
        if self.request.items[self.position].allow_custom {
            cx.cancel(QUESTION_ADVANCE);
            self.answers[self.position].text = value;
        }
    }

    fn can_advance(&self) -> bool {
        let answer = &self.answers[self.position];
        self.files.ready_through(self.position)
            && answer.is_answered()
            && answer.text.trim().len() <= MAX_ANSWER_BYTES
            && (self.position + 1 < self.answers.len()
                || validate_answers(&self.request.input, &self.answers).is_ok())
    }

    pub(super) fn press(
        &mut self,
        key: u64,
        binding: &mut ButtonBinding,
        button: Button,
        cx: &mut Context<Action>,
    ) -> Option<Delivery> {
        let question = &self.request.items[self.position];
        cx.cancel(QUESTION_ADVANCE);
        if self.files.pending && !matches!(button, Button::Skip) {
            return None;
        }
        let reply = match button {
            Button::Attach
            | Button::PreviousFile
            | Button::NextFile
            | Button::RetryFile(_)
            | Button::RemoveFile(_) => {
                self.file_button(key, button, cx);
                return None;
            }
            Button::Toggle => {
                self.collapsed = !self.collapsed;
                *binding = ButtonBinding::default();
                return None;
            }
            Button::Option(index) if !self.collapsed => {
                if self.answers[self.position].select(question, index) {
                    cx.after_unless_focused(
                        QUESTION_ADVANCE,
                        Duration::from_millis(CHOICE_ADVANCE_DELAY_MS.into()),
                        "question-text",
                        press(key, binding, Button::Advance),
                    );
                }
                return None;
            }
            Button::Back if self.position > 0 => {
                self.go(self.position - 1, binding);
                return None;
            }
            Button::Advance
                if self.collapsed
                    || question.multi_select
                    || !self.answers[self.position].is_choice_only() =>
            {
                return None
            }
            Button::Next | Button::Advance if self.can_advance() => {
                if self.position + 1 < self.answers.len() {
                    self.go(self.position + 1, binding);
                    return None;
                }
                QuestionReply::Answer {
                    answers: self.answers.clone(),
                }
            }
            Button::Skip => {
                cx.cancel_local_for(files::JOB, key);
                self.files.interrupt();
                QuestionReply::Skip
            }
            _ => return None,
        };
        let deliver = self.request.deliver.clone();
        Some(Box::pin(async move { deliver(reply).await }))
    }

    fn go(&mut self, position: usize, binding: &mut ButtonBinding) {
        self.files.current = 0;
        self.files.notice = None;
        self.position = position;
        self.editor_id = editor_id();
        *binding = ButtonBinding::default();
        self.collapsed = false;
        self.description.take();
    }

    fn describe(&self) -> TextSnapshot {
        let q = &self.request.items[self.position];
        let prose = appearance::prose();
        let mut text = TextBuffer::default();
        let strong = TextStyle {
            font: prose.strong,
            ..prose.body
        };
        text.push_styled(&q.question, strong);
        if q.multi_select {
            text.push_styled("\nChoose one or more", appearance::theme().secondary);
        }
        for (i, option) in q.options.iter().enumerate() {
            if !option.description.is_empty()
                || option.preview.is_some()
                || option.label.chars().count() > 12
            {
                text.push_styled(&format!("\n{}. {}", i + 1, option.label), strong);
                if !option.description.is_empty() {
                    text.push_styled(&format!("\n{}", option.description), prose.body);
                }
                if let Some(preview) = &option.preview {
                    text.push("\n");
                    prose.append(&mut text, &parse_markdown(preview));
                }
            }
        }
        text.snapshot().start_at_top(true)
    }

    pub(super) fn view(
        &self,
        key: u64,
        review: &Review,
        compact: bool,
        height: f64,
    ) -> View<Action> {
        const OPTIONS: [Key; 4] = [
            "question-choice-0",
            "question-choice-1",
            "question-choice-2",
            "question-choice-3",
        ];
        if review.busy {
            return label("question-busy", "Sending answer…").height(40);
        }
        let q = &self.request.items[self.position];
        let answer = &self.answers[self.position];
        let total = self.answers.len();
        let theme = appearance::theme();
        let control = |name, title: String, button_kind, selected: bool| {
            button(name, title, press(key, &review.binding, button_kind))
                .button_binding(&review.binding)
                .background(if selected {
                    theme.selection
                } else {
                    peel::Rgb::from_hex(appearance::prose().palette.surface[2])
                })
                .corner_radius(6)
                .control_style(ControlStyle {
                    text: theme.body,
                    radius: 6,
                    fill: selected.then_some(theme.selection),
                    ..Default::default()
                })
        };
        let heading = if q.header.trim().is_empty() {
            "Question from the agent"
        } else {
            q.header.as_str()
        };
        let mut title = if self.collapsed {
            format!("▸ {heading}: {}", q.question)
        } else {
            format!("▾ {heading}")
        };
        if total > 1 {
            title.push_str(&format!("   {} of {total}", self.position + 1));
        }
        let mut pieces = vec![control("question-toggle", title, Button::Toggle, false).height(32)];
        let mut panel = 88;
        if !self.collapsed {
            let short = height < 620.;
            let body_height = if short { 60 } else { 96 };
            pieces.push(
                document(
                    "question-body",
                    "Question from the agent",
                    self.description.get_or_init(|| self.describe()).clone(),
                )
                .height(body_height),
            );
            panel += body_height + 4;
            let row_height = if compact && !short { 44 } else { 32 };
            let buttons = q.options.iter().enumerate().map(|(i, o)| {
                let selected = answer.selected.contains(&i);
                let mark = if selected { "✓ " } else { "" };
                control(
                    OPTIONS[i],
                    format!("{mark}{}. {}", i + 1, o.label),
                    Button::Option(i),
                    selected,
                )
                .digit(['1', '2', '3', '4'][i])
            });
            if short && q.options.len() > 2 {
                let mut buttons = buttons.peekable();
                while buttons.peek().is_some() {
                    pieces.push(row(buttons.by_ref().take(2)).gap(4).height(row_height));
                    panel += row_height + 4;
                }
            } else {
                for option in buttons {
                    pieces.push(option.height(row_height));
                    panel += row_height + 4;
                }
            }
        }
        if q.allow_custom {
            let size = if height < 620. { 40 } else { 60 };
            pieces.push(
                editor(
                    "question-text",
                    "Custom answer",
                    self.editor_id,
                    &answer.text,
                    |value| Action::Permission(Command::Text(value)),
                )
                .control_style(appearance::outline(&theme, theme.surface))
                .height(size),
            );
            panel += size + 4;
            if self.accepts_files() {
                pieces.push(self.file_controls(key, &review.binding));
                panel += 36;
                if let Some(notice) = self.file_notice() {
                    pieces.push(label("question-file-notice", notice).height(20));
                    panel += 24;
                }
            }
            if answer.text.trim().len() > MAX_ANSWER_BYTES {
                pieces.push(
                    label("question-error", "Shorten your answer before sending.").height(20),
                );
                panel += 24;
            }
        }
        if self.delivery_failed {
            pieces.push(
                label(
                    "question-delivery-error",
                    "The answer could not be delivered.",
                )
                .height(20),
            );
            panel += 24;
        }
        let mut actions = vec![control("question-skip", "Skip".into(), Button::Skip, false)];
        if total > 1 {
            actions.push(
                control("question-back", "Back".into(), Button::Back, false)
                    .enabled(self.position > 0 && !self.files.pending),
            );
        }
        let title = if self.position + 1 < total {
            "Next"
        } else {
            "Send answers"
        };
        actions.push(
            control("question-next", title.into(), Button::Next, true).enabled(self.can_advance()),
        );
        pieces.push(row(actions).gap(4).height(32));
        column(pieces)
            .padding(8)
            .gap(4)
            .height(panel)
            .background(theme.surface)
            .corner_radius(8)
    }
}
