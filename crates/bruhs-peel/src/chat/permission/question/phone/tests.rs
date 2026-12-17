use super::*;
use crate::chat::permission::question::Questions;
use bruhs_models::{mobile::MobileQuestionAnswer, Uuid};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

type Sent = Arc<Mutex<Vec<QuestionReply>>>;

fn fixture(questions: Value) -> (Form, Sent) {
    let sent = Sent::default();
    let record = sent.clone();
    let request = Questions::new(
        json!({"questions":questions, "answers":{"private":"hidden proposal"}}),
        Arc::new(move |reply| {
            record.lock().unwrap().push(reply);
            Box::pin(std::future::ready(true))
        }),
    )
    .unwrap();
    (Form::new(request), sent)
}

fn project(form: &Form) -> Option<MobileQuestion> {
    form.phone_question("request", 9, &"a".repeat(64))
}

fn answer(indices: &[usize], text: &str) -> MobileQuestionAnswer {
    MobileQuestionAnswer {
        selected: indices.to_vec(),
        text: text.into(),
        attachments: Vec::new(),
    }
}

#[test]
fn phone_projection_keeps_complete_questions_escapes_controls_and_omits_proposed_answers() {
    let (mut form, _) = fixture(json!([
        {"question":"Choose **one**\nNext\u{202e}", "header":"Test\tcase", "allowCustom":false,
         "options":[{"label":"A\u{200b}","description":"Line\rhere","preview":"**Bold**\u{180e}"},{"label":"B"}]},
        {"question":"Any notes?", "multiSelect":true}
    ]));
    form.delivery_failed = true;
    let q = project(&form).unwrap();
    assert_eq!(q.request_id, "request");
    assert_eq!(q.turn_generation, 9);
    assert_eq!(q.review_hash, "a".repeat(64));
    assert!(!q.can_attach && !q.responding && q.error.is_some());
    assert_eq!(q.questions.len(), 2);
    let first = &q.questions[0];
    assert_eq!(first.question, "Choose **one**\nNext\\u{202e}");
    assert_eq!(first.header, "Test\\tcase");
    assert!(!first.allow_custom);
    assert_eq!(first.options.len(), 2);
    assert_eq!(first.options[0].label, "A\\u{200b}");
    assert_eq!(first.options[0].description, "Line\\rhere");
    assert_eq!(
        first.options[0].preview.as_deref(),
        Some("**Bold**\\u{180e}")
    );
    assert!(q.questions[1].multi_select);
    assert_eq!(q.markdown.len(), 2);
    assert!(q.markdown[0].question.is_some());
    assert_eq!(q.markdown[0].previews.len(), 2);
    assert!(q.markdown[0].previews[0].is_some());
    assert!(q.markdown[0].previews[1].is_none());
    assert!(!serde_json::to_string(&q)
        .unwrap()
        .contains("hidden proposal"));
}

#[test]
fn phone_projection_drops_optional_markdown_before_withholding_any_question_or_choice() {
    let preview = format!("**{}**", "🍊".repeat(4500));
    let (form, _) = fixture(
        json!([{"question":"Proceed?", "options":[{"label":"A","preview":preview},{"label":"B"}]}]),
    );
    let q = project(&form).unwrap();
    assert!(q.markdown.is_empty());
    assert_eq!(
        q.questions[0].options[0].preview.as_deref(),
        Some(preview.as_str())
    );
    assert_eq!(q.questions[0].options[1].label, "B");
    assert!(serde_json::to_vec(&q).unwrap().len() <= RESPONSE_BYTES - TEXT_BYTES);
    for large in ["x".repeat(RESPONSE_BYTES), "\"".repeat(RESPONSE_BYTES / 2)] {
        let (form, _) = fixture(
            json!([{"question":"Proceed?", "options":[{"label":"A"},{"label":"B","description":large}]}]),
        );
        assert!(project(&form).is_none());
    }
    let (form, _) = fixture(json!([{"question":"Proceed?"}]));
    for id in ["", "bad\u{200b}", &"x".repeat(129)] {
        assert!(form.phone_question(id, 1, &"a".repeat(64)).is_none());
    }
}

#[test]
fn phone_question_keeps_encoded_controls_as_plain_text_and_rejects_ambiguous_prompts() {
    let (form, _) = fixture(json!([{"question":"**Review &#x202e; before continuing**"}]));
    let q = project(&form).unwrap();
    assert!(q.markdown.is_empty());
    assert_eq!(
        q.questions[0].question,
        "**Review &#x202e; before continuing**"
    );

    let (form, _) = fixture(json!([{"question":"A\tB"},{"question":"A\\tB"}]));
    assert!(project(&form).is_none());
}

#[test]
fn phone_cannot_view_replace_or_skip_local_drafts_even_on_another_page() {
    let (mut form, sent) =
        fixture(json!([{"question":"First?"},{"question":"Next?", "options":[{"label":"A"}]}]));
    let reply = MobileQuestionReply::Answer {
        answers: vec![answer(&[], "Phone"), answer(&[0], "")],
    };
    assert!(project(&form).is_some());
    assert!(form.phone_answer(&reply).is_some());
    for draft in [answer(&[], " "), answer(&[], "Private"), answer(&[0], "")] {
        form.answers[1].text.clone_from(&draft.text);
        form.answers[1].selected.clone_from(&draft.selected);
        assert!(project(&form).is_none());
        assert!(form.phone_answer(&reply).is_none());
        assert!(form.phone_answer(&MobileQuestionReply::Skip).is_none());
        assert_eq!(form.answers[1].text, draft.text);
        assert_eq!(form.answers[1].selected, draft.selected);
    }
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn phone_rejects_invalid_choices_hidden_text_attachment_ids_and_oversize_before_trimming() {
    let (form, sent) = fixture(json!([
        {"question":"Pick", "allowCustom":false,"options":[{"label":"A"},{"label":"B"}]},
        {"question":"Notes?"}
    ]));
    let valid = answer(&[0], "");
    let notes = answer(&[], "One\nTwo");
    let mut file = notes.clone();
    file.attachments.push(Uuid::new_v4());
    for answers in [
        vec![valid.clone()],
        vec![answer(&[0, 1], ""), notes.clone()],
        vec![answer(&[2], ""), notes.clone()],
        vec![answer(&[1], "Other"), notes],
        vec![valid.clone(), answer(&[], "")],
        vec![valid.clone(), answer(&[], "Ok\u{202e}bad")],
        vec![valid.clone(), answer(&[], "Ok\0bad")],
        vec![
            valid.clone(),
            answer(&[], &format!("x{}", " ".repeat(MAX_ANSWER_BYTES))),
        ],
        vec![valid, file],
    ] {
        assert!(form
            .phone_answer(&MobileQuestionReply::Answer { answers })
            .is_none());
    }
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn phone_answers_and_skip_are_deferred_until_polled() {
    for reply in [
        MobileQuestionReply::Skip,
        MobileQuestionReply::Answer {
            answers: vec![answer(&[1, 0], "One\nTwo")],
        },
    ] {
        let (form, sent) = fixture(
            json!([{"question":"Which?", "multiSelect":true, "options":[{"label":"A"},{"label":"B"}]}]),
        );
        let mut delivery = form.phone_answer(&reply).unwrap();
        assert!(sent.lock().unwrap().is_empty());
        assert_eq!(
            delivery
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(true)
        );
        assert_eq!(*sent.lock().unwrap(), vec![QuestionReply::from(reply)]);
    }
}
