//! Keep answers separate from composer drafts and bind controls to one review.
pub mod files;
mod previews;
use super::{
    commands::Command,
    conversation::{review_lines, review_notice},
    phone::display,
    transcript::Transcript,
    *,
};
use bruhs_models::{
    logic::user_question::{validate_answers, QuestionAnswer, QuestionReply},
    mobile::{
        MobileAction, MobileQuestion, MobileQuestionAnswer, MobileQuestionReply, MobileScope,
    },
};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn same_request(a: &MobileThreadSnapshot, b: &MobileThreadSnapshot) -> bool {
    match (&a.question, &b.question) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            a.thread.id == b.thread.id
                && x.turn_generation == y.turn_generation
                && x.request_id == y.request_id
                && x.review_hash == y.review_hash
                && x.questions == y.questions
                && x.can_attach == y.can_attach
        }
        _ => false,
    }
}

fn validate(q: &MobileQuestion, answers: &[QuestionAnswer]) -> Result<(), &'static str> {
    if !q.can_attach && answers.iter().any(|a| !a.attachments.is_empty()) {
        return Err("Attach files on your computer.");
    }
    validate_answers(&serde_json::json!({"questions":q.questions}), answers)
}

/// Also applied to the fresh, authorized host read before reserving a command.
pub fn matches_answer(page: &MobileThreadSnapshot, action: &MobileAction) -> bool {
    let MobileAction::AnswerQuestion {
        thread_id,
        turn_generation,
        request_id,
        review_hash,
        reply,
    } = action
    else {
        return false;
    };
    let Some(q) = &page.question else {
        return false;
    };
    if page.thread.id != *thread_id
        || q.responding
        || q.turn_generation != *turn_generation
        || q.request_id != *request_id
        || q.review_hash != *review_hash
    {
        return false;
    }
    match QuestionReply::from(reply.clone()) {
        QuestionReply::Skip => true,
        QuestionReply::Answer { answers } => validate(q, &answers).is_ok(),
    }
}

#[derive(Clone)]
pub struct Edit(Change);

#[derive(Clone)]
enum Change {
    Text(String),
    OpenWeb(u64),
    Press(u64, Button),
}
#[derive(Clone, Copy)]
enum Button {
    Choice(usize),
    Go(usize),
    Submit,
    Skip,
}

pub(super) struct Form {
    text: std::cell::OnceCell<TextSnapshot>,
    answers: Vec<QuestionAnswer>,
    pub(super) index: usize,
    files: Vec<files::Staged>,
    links: std::cell::OnceCell<previews::Links>,
    page_id: u64,
    binding: ButtonBinding,
    error: Option<&'static str>,
}

fn next_page_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Form {
    pub(super) fn new(page: &MobileThreadSnapshot) -> Option<Self> {
        let q = page.question.as_ref()?;
        if q.questions.is_empty() {
            return None;
        }
        Some(Self {
            text: Default::default(),
            answers: vec![QuestionAnswer::default(); q.questions.len()],
            files: Vec::new(),
            links: Default::default(),
            index: 0,
            page_id: next_page_id(),
            binding: ButtonBinding::default(),
            error: None,
        })
    }

    pub(super) fn reset_text(&mut self) {
        self.text.take();
        self.links.take();
    }

    fn action_rows(
        &self,
        theme: &Theme,
        key: Key,
        label: &str,
        rows: Rows,
        activate: fn(u64) -> Action,
        parts: &mut Vec<View<Action>>,
    ) {
        match rows.items() {
            [] => {}
            [item] => {
                parts.push(spacer().height(8));
                parts.push(
                    button(key, item.label.to_string(), activate(item.id))
                        .button_binding(&self.binding)
                        .control_style(crate::appearance::outline(theme, theme.window))
                        .height(44),
                );
            }
            _ => {
                parts.push(list_box(key, label, rows, activate).height(102));
            }
        }
    }

    fn body(&self, q: &MobileQuestion, theme: Theme, choices: bool) -> TextSnapshot {
        let item = &q.questions[self.index];
        let mut text = TextBuffer::default();
        if let Some(error) = &q.error {
            text.push_styled(error, theme.body);
            text.push("\n");
        }
        if q.responding {
            text.push_styled("The computer is processing the answer.\n", theme.body);
        }
        if !item.header.is_empty() {
            text.set_paragraph(Some(Paragraph {
                after: 20,
                ..Default::default()
            }));
            text.push_styled(&item.header, theme.heading);
            text.push("\n");
            text.set_paragraph(None);
        }
        text.push_styled(
            &item.question,
            TextStyle {
                size: 14,
                ..theme.body
            },
        );
        for option in &item.options {
            if !choices
                || !option.description.is_empty()
                || option.preview.is_some()
                || option.label.chars().count() > 24
            {
                text.push("\n");
                text.push_styled(&option.label, theme.heading);
                if !option.description.is_empty() {
                    text.push("\n");
                    text.push_styled(&option.description, theme.body);
                }
                if let Some(preview) = &option.preview {
                    text.push("\n");
                    text.push_styled(preview, theme.body);
                }
            }
        }
        text.snapshot().start_at_top(true)
    }

    pub(super) fn edit(&mut self, q: &MobileQuestion, edit: Edit) -> Option<MobileQuestionReply> {
        if q.responding && !matches!(edit.0, Change::Press(_, Button::Go(_))) {
            return None;
        }
        let item = &q.questions[self.index];
        let answer = &mut self.answers[self.index];
        match edit.0 {
            Change::Text(value) if item.allow_custom => answer.text = value,
            Change::Press(id, button) if self.page_id == id => match button {
                Button::Choice(n) => {
                    answer.select(item, n);
                    answer.selected.sort_unstable();
                }
                Button::Go(index) if index < q.questions.len() => {
                    self.reset_text();
                    self.index = index;
                    self.page_id = next_page_id();
                    self.binding = ButtonBinding::default();
                }
                Button::Go(_) => return None,
                Button::Skip => return Some(MobileQuestionReply::Skip),
                Button::Submit => {
                    if self.files.iter().any(|f| !f.ready) {
                        self.error = Some("Remove unconfirmed files before submitting.");
                        return None;
                    }
                    if let Err(issue) = validate(q, &self.answers) {
                        self.error = Some(issue);
                        return None;
                    }
                    return Some(MobileQuestionReply::Answer {
                        answers: self
                            .answers
                            .iter()
                            .map(|a| MobileQuestionAnswer {
                                selected: a.selected.clone(),
                                text: a.text.trim().into(),
                                attachments: a.attachments.clone(),
                            })
                            .collect(),
                    });
                }
            },
            _ => return None,
        }
        self.error = None;
        None
    }
}

impl Inbox {
    fn question_access(&self) -> bool {
        self.pages.allowed(MobileScope::Read)
            && self.pages.allowed(MobileScope::Prompt)
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.submit.is_some())
    }

    fn question_ready(&self) -> bool {
        self.foreground
            && !self.commands.busy()
            && !self.commands.review
            && !self.commands.loading
            && !self.capture.active()
            && !self.reading
    }

    pub(super) fn edit_question(&mut self, edit: Edit, cx: &mut Context<Action>) {
        if let Change::OpenWeb(key) = edit.0 {
            self.open_question_web_link(key);
            return;
        }
        let navigation = matches!(edit.0, Change::Press(_, Button::Go(_)));
        let editing_file = matches!(edit.0, Change::Text(_)) && self.commands.file.is_some();
        if !self.foreground
            || (navigation && self.commands.busy())
            || (!navigation
                && (!self.question_access() || !(self.question_ready() || editing_file)))
        {
            return;
        }
        let Some(History::Ready(page)) = &mut self.history else {
            return;
        };
        let Some(reply) = page.edit_answer(edit) else {
            return;
        };
        let Some(q) = &page.source().question else {
            return;
        };
        let action = MobileAction::AnswerQuestion {
            thread_id: page.source().thread.id.clone(),
            request_id: q.request_id.clone(),
            review_hash: q.review_hash.clone(),
            turn_generation: q.turn_generation,
            reply,
        };
        cx.emit(Action::Command(Command::Answer(Arc::new(action))));
    }
}

impl Inbox {
    pub(super) fn question(&self, page: &Transcript, bounds: Rect) -> Option<View<Action>> {
        let q = page.source().question.as_ref()?;
        let form = page.form.as_ref()?;
        let item = &q.questions[form.index];
        let answer = &form.answers[form.index];
        let theme = crate::appearance::theme_for(self.mode);
        let mut outline = crate::appearance::outline(&theme, theme.window);
        outline.text.size = display(14);
        outline.wrap_label = true;
        let keys = ["option-0", "option-1", "option-2", "option-3"];
        let can_answer =
            self.question_access() && q.questions.iter().all(|i| i.options.len() <= keys.len());
        let choices = can_answer || (self.phone_layout() && item.options.len() <= keys.len());
        let ready = can_answer && self.question_ready() && !q.responding;
        let mut controls = Vec::new();
        let press = |key, title: String, button_action| {
            button(
                key,
                title,
                Action::Question(Edit(Change::Press(form.page_id, button_action))),
            )
            .button_binding(&form.binding)
            .enabled(ready)
            .height(display(28).max(44))
        };
        let padding: u16 = if bounds.width < 360. { 8 } else { 16 };
        let width = (bounds.width.min(760.) - f64::from(padding * 2)).max(1.);
        let lines = review_lines(&item.question, width, display(14), 8);
        let header = review_lines(&item.header, width, display(theme.heading.size), 3);
        let mut prompt_height = 20 + header * display(26) + lines * display(24);
        if q.error.is_some()
            || q.responding
            || item.options.iter().any(|o| {
                !choices
                    || !o.description.is_empty()
                    || o.preview.is_some()
                    || o.label.chars().count() > 24
            })
        {
            prompt_height += display(80);
        }
        for (i, option) in item.options.iter().enumerate() {
            if choices {
                let selected = answer.selected.contains(&i);
                let mark = match (item.multi_select, selected) {
                    (true, true) => "☑",
                    (true, false) => "☐",
                    (false, true) => "◉",
                    (false, false) => "◯",
                };
                let status = if selected { "selected" } else { "not selected" };
                let role = if item.multi_select {
                    "checkbox"
                } else {
                    "radio button"
                };
                let title = format!(" {mark} {}", option.label);
                let lines = review_lines(&title, width - 16., display(14), 12);
                let choice = press(keys[i], title, Button::Choice(i));
                let choice = if item.multi_select {
                    choice.checked(selected)
                } else {
                    choice.toggled(selected)
                };
                controls.push(
                    choice
                        .height((lines * display(20) + 10).max(44))
                        .control_style(ControlStyle {
                            accessibility_label: Some(format!(
                                "{}, {role}, {status}",
                                option.label
                            )),
                            leading: true,
                            wrap_label: true,
                            fill: selected.then_some(theme.selection),
                            text: outline.text,
                            radius: 8,
                            ..Default::default()
                        }),
                );
            }
        }
        let text = form.text.get_or_init(|| form.body(q, theme, choices));
        let mut parts = vec![document("question", "Question", text.clone())
            .height(prompt_height)
            .control_style(ControlStyle {
                text_padding: Some((0, 0)),
                ..Default::default()
            })];
        parts.extend(controls);
        if can_answer && item.allow_custom && !q.responding {
            parts.push(spacer().height(8));
            let ink = if theme.dark {
                Rgb(255, 255, 255)
            } else {
                Rgb(0, 0, 0)
            };
            let surface = crate::appearance::overlay(theme.window, ink, 5);
            parts.push(
                editor("answer", "Your answer", form.page_id, &answer.text, |s| {
                    Action::Question(Edit(Change::Text(s)))
                })
                .height((display(22) + 22).max(44))
                .control_style(ControlStyle {
                    text: outline.text,
                    fill: Some(surface),
                    text_padding: Some((11, 11)),
                    border: Some(crate::appearance::overlay(surface, ink, 10)),
                    ..crate::appearance::outline(&theme, surface)
                }),
            );
        }
        if can_answer
            && q.can_attach
            && !q.responding
            && item.allow_custom
            && self
                .pages
                .connection
                .as_ref()
                .is_some_and(|c| c.answer_files.is_some())
        {
            form.file_controls(&theme, ready, &mut parts);
        }
        if let Some(connection) = &self.pages.connection {
            form.previews(q, &theme, connection, &mut parts);
        }
        if let Some(issue) = form.error {
            parts.push(review_notice("answer-error", issue, width, theme));
        }
        if q.questions.len() > 1 {
            let step = |key, title: &str, index| {
                button(
                    key,
                    title,
                    Action::Question(Edit(Change::Press(form.page_id, Button::Go(index)))),
                )
                .button_binding(&form.binding)
                .height(44)
                .enabled(index < q.questions.len() && !self.commands.busy())
            };
            parts.push(
                row([
                    step("previous-question", "Previous", form.index.wrapping_sub(1)),
                    label(
                        "question-number",
                        format!("{} of {}", form.index + 1, q.questions.len()),
                    )
                    .width(64)
                    .height(44),
                    step("next-question", "Next", form.index + 1),
                ])
                .height(44),
            );
        }
        if can_answer {
            let accent = Rgb::from_hex(crate::appearance::prose_for(self.mode).palette.accent[4]);
            parts.push(spacer().height(8));
            parts.push(
                press("submit-answers", "Submit answers".into(), Button::Submit).control_style(
                    ControlStyle {
                        fill: Some(accent),
                        wrap_label: true,
                        text: TextStyle {
                            foreground: Some(theme.window),
                            ..outline.text
                        },
                        radius: 8,
                        ..Default::default()
                    },
                ),
            );
            parts.push(spacer().height(8));
            parts.push(
                press("skip-question", "Skip question".into(), Button::Skip).control_style(outline),
            );
            parts.push(spacer().height(16));
        } else {
            parts.push(spacer().height(8));
            parts.push(review_notice(
                "answer-on-computer",
                "Answer this question on your computer.",
                width,
                theme,
            ));
        }
        use bruhs_models::num::ToIntSaturating;
        let content = column(parts).gap(4);
        let height = content.natural_height().to_u16_saturating();
        Some(
            row([spacer().width(padding), content, spacer().width(padding)])
                .gap(0)
                .height(height),
        )
    }
}
