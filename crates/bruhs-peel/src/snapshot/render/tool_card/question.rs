use super::{lines, Frame, Part, HEADING_END_INSET, MARGIN, PADDING_Y};
use crate::appearance;
use bruhs_models::logic::{
    transcript::{
        desktop_tool_options, desktop_tool_pick_str, truncate_tool_output, ToolCall,
        TOOL_OUTPUT_MAX_CHARS,
    },
    user_question::{self, TOOL_NAME},
};
use peel::{Paragraph, Rgb, TextStyle};

const TITLE_HALVES: u16 = 46;
const TEXT_HALVES: u16 = 41;
const LABEL_HALVES: u16 = 35;
const OPTIONS_GAP: u16 = 8;
const OPTION_GAP: u16 = 4;
const NEXT_GAP: u16 = 16;
const ANSWER_GAP: u16 = 16;
const LABEL_GAP: u16 = 4;

pub(in crate::snapshot::render) struct Question {
    asked: Vec<(String, Vec<String>)>,
    answer: String,
}

impl Question {
    pub(super) fn of(call: &ToolCall) -> Option<Self> {
        if call.tool != TOOL_NAME {
            return None;
        }
        let asked = match user_question::questions(&call.input) {
            Some(questions) => questions
                .into_iter()
                .map(|asked| {
                    let options = asked.options.into_iter().map(|option| option.label);
                    (asked.question, options.collect())
                })
                .collect(),
            None => {
                let question = desktop_tool_pick_str(&call.input, "question")?;
                vec![(question.to_owned(), desktop_tool_options(&call.input))]
            }
        };
        let answer = call.output.as_deref().unwrap_or_default();
        Some(Self {
            asked,
            answer: truncate_tool_output(answer.trim_end_matches('\n'), TOOL_OUTPUT_MAX_CHARS),
        })
    }

    pub(super) fn answered(&self) -> bool {
        !self.answer.is_empty()
    }

    pub(super) fn parts(&self, frame: &Frame) -> Vec<Part<'_>> {
        let ink = |step: usize, size| TextStyle {
            size,
            foreground: Some(Rgb::from_hex(frame.palette.text[step])),
            ..frame.prose
        };
        let open = |halves: u16, before| Paragraph {
            inset: frame.row.inset + MARGIN,
            end_inset: HEADING_END_INSET + MARGIN,
            line_height: halves.div_ceil(2),
            line_halves: halves,
            before,
            decoration: None,
            ..frame.line
        };
        let mut parts = Vec::new();
        for (question, options) in &self.asked {
            let before = if parts.is_empty() {
                1 + MARGIN
            } else {
                NEXT_GAP
            };
            let first = open(TITLE_HALVES, before);
            let first = if parts.is_empty() {
                frame.ruled(first)
            } else {
                first
            };
            parts.extend(lines(question, ink(0, 16), first, open(TITLE_HALVES, 0)));
            for (at, option) in options.iter().enumerate() {
                let before = if at == 0 { OPTIONS_GAP } else { OPTION_GAP };
                let first = open(TEXT_HALVES, before);
                parts.extend(lines(option, ink(2, 14), first, open(TEXT_HALVES, 0)));
            }
        }
        if self.answered() {
            let label = TextStyle {
                foreground: Some(Rgb::from_hex(frame.palette.text[4])),
                ..appearance::small_label()
            };
            let boxed = Paragraph {
                line_height: LABEL_HALVES.div_ceil(2),
                line_halves: LABEL_HALVES,
                before: ANSWER_GAP + PADDING_Y,
                after: LABEL_GAP,
                ..frame.line
            };
            let answer = Paragraph {
                line_height: TEXT_HALVES.div_ceil(2),
                line_halves: TEXT_HALVES,
                ..frame.line
            };
            parts.push(Part::new("Answer", label, boxed));
            parts.extend(lines(&self.answer, ink(1, 14), answer, answer));
        }
        parts
    }
}
