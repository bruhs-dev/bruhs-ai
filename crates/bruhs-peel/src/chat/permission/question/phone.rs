use super::{validate_answers, Delivery, Form, QuestionReply, UserQuestion, MAX_ANSWER_BYTES};
use bruhs_models::{
    imports::is_hidden_char,
    logic::user_question::QuestionOption,
    mobile::{
        mobile_question_markdown, MobileMarkdown, MobileMarkdownLink, MobileMarkdownNode,
        MobileQuestion, MobileQuestionMarkdown, MobileQuestionReply, RESPONSE_BYTES, TEXT_BYTES,
    },
};

#[cfg(test)]
mod tests;

const BUDGET: usize = RESPONSE_BYTES - TEXT_BYTES;

fn hidden(c: char) -> bool {
    c != '\n' && is_hidden_char(c)
}

fn visible_items(items: &[UserQuestion]) -> Option<Vec<UserQuestion>> {
    let mut room = BUDGET;
    let mut visible = |text: &str| {
        if text.len() > room {
            return None;
        }
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if hidden(c) {
                out.extend(c.escape_default());
            } else {
                out.push(c);
            }
        }
        room = room.checked_sub(out.len())?;
        Some(out)
    };
    let mut result: Vec<UserQuestion> = Vec::with_capacity(items.len());
    for item in items {
        let question = visible(&item.question)?;
        if question.len() > MAX_ANSWER_BYTES
            || result.iter().any(|prior| prior.question == question)
        {
            return None;
        }
        let mut options = Vec::with_capacity(item.options.len());
        for option in &item.options {
            options.push(QuestionOption {
                label: visible(&option.label)?,
                description: visible(&option.description)?,
                preview: match &option.preview {
                    Some(text) => Some(visible(text)?),
                    None => None,
                },
            });
        }
        result.push(UserQuestion {
            question,
            header: visible(&item.header)?,
            options,
            multi_select: item.multi_select,
            allow_custom: item.allow_custom,
        });
    }
    Some(result)
}

fn markdown(text: &str) -> Option<MobileMarkdown> {
    fn visible(nodes: &[MobileMarkdownNode]) -> bool {
        nodes.iter().all(|node| match node {
            MobileMarkdownNode::Text(text) => !text.chars().any(hidden),
            MobileMarkdownNode::Element { children, target, .. } => {
                !matches!(target, Some(MobileMarkdownLink::Web { url }) if url.chars().any(is_hidden_char)) && visible(children)
            }
        })
    }
    mobile_question_markdown(text).filter(|nodes| visible(nodes))
}

impl Form {
    fn has_local_answer(&self) -> bool {
        self.files.edited()
            || self.answers.iter().any(|answer| {
                !answer.text.is_empty()
                    || !answer.selected.is_empty()
                    || !answer.attachments.is_empty()
            })
    }

    pub(in crate::chat::permission) fn phone_question(
        &self,
        id: &str,
        generation: u64,
        hash: &str,
    ) -> Option<MobileQuestion> {
        if self.has_local_answer()
            || id.trim().is_empty()
            || id.len() > 128
            || id.chars().any(is_hidden_char)
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let mut q = MobileQuestion {
            request_id: id.to_owned(),
            turn_generation: generation,
            review_hash: hash.to_owned(),
            questions: visible_items(&self.request.items)?,
            responding: false,
            error: self
                .delivery_failed
                .then(|| "The answer could not be delivered. Try again.".to_owned()),
            can_attach: false,
            markdown: Vec::new(),
        };
        if serde_json::to_vec(&q).ok()?.len() > BUDGET {
            return None;
        }
        q.markdown = q
            .questions
            .iter()
            .map(|item| MobileQuestionMarkdown {
                question: markdown(&item.question),
                previews: item
                    .options
                    .iter()
                    .map(|option| option.preview.as_deref().and_then(markdown))
                    .collect(),
            })
            .collect();
        if q.markdown
            .iter()
            .all(|item| item.question.is_none() && item.previews.iter().all(Option::is_none))
            || serde_json::to_vec(&q).ok()?.len() > BUDGET
        {
            q.markdown.clear();
        }
        Some(q)
    }

    pub(in crate::chat::permission) fn phone_answer(
        &self,
        reply: &MobileQuestionReply,
    ) -> Option<Delivery> {
        if self.has_local_answer() {
            return None;
        }
        if let MobileQuestionReply::Answer { answers } = reply {
            if answers.len() != self.request.items.len()
                || answers
                    .iter()
                    .zip(self.request.items.iter())
                    .any(|(answer, item)| {
                        !answer.attachments.is_empty()
                            || answer.selected.len() > item.options.len()
                            || answer.text.len() > MAX_ANSWER_BYTES
                            || answer.text.chars().any(hidden)
                    })
            {
                return None;
            }
        }
        let reply = QuestionReply::from(reply.clone());
        if let QuestionReply::Answer { answers } = &reply {
            validate_answers(&self.request.input, answers).ok()?;
        }
        let deliver = self.request.deliver.clone();
        Some(Box::pin(async move { deliver(reply).await }))
    }
}
