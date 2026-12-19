use super::*;
use serde_json::json;

#[test]
fn answers_use_provider_labels_and_replace_proposed_answers() {
    let input = json!({
        "questions": [
            {"question":"Format?", "options":[{"label":"Brief"},{"label":"Detailed"}]},
            {"question":"Sections?", "multiSelect":true, "options":[{"label":"Setup"},{"label":"Examples"}]},
        ],
        "response":"Ignore the picker",
        "answers":{"Format?":"Invented"},
    });
    let updated = answered_input(
        &input,
        &[
            QuestionAnswer {
                selected: vec![1],
                text: String::new(),
                ..QuestionAnswer::default()
            },
            QuestionAnswer {
                selected: vec![1, 0],
                text: "Use current examples".into(),
                ..QuestionAnswer::default()
            },
        ],
        |_, _| Ok(Vec::new()),
    )
    .unwrap();
    assert_eq!(updated["questions"], input["questions"]);
    assert_eq!(
        updated["answers"],
        json!({"Format?":"Detailed","Sections?":"Setup, Examples\nUse current examples"})
    );
    assert!(updated.get("response").is_none());
}

#[test]
fn file_only_answer_requires_a_custom_question_and_host_path() {
    let file = Uuid::new_v4();
    let answer = QuestionAnswer {
        attachments: vec![file],
        ..QuestionAnswer::default()
    };
    let custom = json!({"questions":[{"question":"Evidence?"}]});
    let predefined = json!({"questions":[{"question":"Evidence?", "allowCustom":false, "options":[{"label":"Available"}]}]});
    assert!(validate_answers(&predefined, std::slice::from_ref(&answer)).is_err());
    let input = answered_input(&custom, &[answer], |question, ids| {
        assert_eq!(question, 0);
        assert_eq!(ids, &[file]);
        Ok(vec![UploadedFile {
            name: "note.txt".into(),
            path: "/answer/note.txt".into(),
        }])
    })
    .unwrap();
    assert_eq!(
        input["answers"]["Evidence?"],
        "Read these attached files\nnote.txt /answer/note.txt"
    );
}

#[test]
fn rejects_stale_choices_duplicate_questions_and_incomplete_answers() {
    let question = json!({"question":"Pick", "options":[{"label":"A"}], "allowCustom":false});
    assert!(questions(&json!({"questions":[&question, &question]})).is_none());
    let input = json!({"questions":[question]});
    for answer in [
        QuestionAnswer::default(),
        QuestionAnswer {
            selected: vec![1],
            text: String::new(),
            ..QuestionAnswer::default()
        },
        QuestionAnswer {
            selected: Vec::new(),
            text: "Other".into(),
            ..QuestionAnswer::default()
        },
    ] {
        assert!(validate_answers(&input, &[answer]).is_err());
    }
}
