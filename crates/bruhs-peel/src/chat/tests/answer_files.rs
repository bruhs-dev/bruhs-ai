use super::*;
use bruhs_models::{api::QuestionUpload, ids::ThreadId, logic::user_question::QuestionReply};
use peel::{ImageFormat, PastedImage, Transfer};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Files {
    calls: Arc<Mutex<Vec<(QuestionUpload, QuestionFile)>>>,
    replies: Arc<Mutex<Vec<QuestionReply>>>,
}

fn question(files: &Files, retry: bool) -> Event {
    let calls = files.calls.clone();
    let replies = files.replies.clone();
    let permission = Permission::question("ask".into(), serde_json::json!({
        "questions":[
            {"question":"Example?","options":[{"label":"A"},{"label":"B"}]},
            {"question":"When?","allowCustom":false,"options":[{"label":"Today"},{"label":"Later"}]}
        ]
    }), move |reply| {
        replies.lock().unwrap().push(reply);
        std::future::ready(true)
    }).unwrap().with_question_files(
        ThreadId::try_from("00000000-0000-4000-8000-000000000001").unwrap(),move |upload,source| {
            let mut log = calls.lock().unwrap();
            log.push((upload,source));
            std::future::ready(if retry && log.len()==1 {Err("Retry upload".into())} else {Ok(())})
        }
    );
    Event::Permission(permission)
}

fn session(retry: bool) -> (Session<Sidebar>, Files, Log) {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    let files = Files::default();
    send(&mut ui, "start");
    log.borrow()[0].borrow_mut().send(question(&files, retry));
    ui.poll_local(|| {});
    assert!(ui.node("question-attach").is_some());
    (ui, files, log)
}

fn pick(ui: &mut Session<Sidebar>) {
    assert!(ui.input("question-attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.complete(
        prompt
            .finish(Ok(vec!["/fixtures/example.png".into()]))
            .unwrap()
    ));
    assert!(!ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
}

#[test]
fn answer_upload_is_bound_to_its_question_and_does_not_touch_the_draft() {
    let (mut ui, files, _) = session(false);
    ui.resize(340., 600.);
    pick(&mut ui);
    for key in [
        "question-attach",
        "question-file-name",
        "question-file-remove",
        "question-next",
    ] {
        let bounds = ui.node(key).unwrap().bounds;
        assert!(
            bounds.width > 0.
                && bounds.x >= 0.
                && bounds.x + bounds.width <= 340.
                && bounds.y + bounds.height <= 600.,
            "{key} {bounds:?}"
        );
    }
    assert!(ui.input("question-next", Input::Activate));
    assert!(ui.node("question-attach").is_none());
    assert!(ui.node("question-file-name").is_none());
    assert!(ui.input("question-back", Input::Activate));
    assert_eq!(
        ui.node("question-file-name").unwrap().control.name(),
        "example.png"
    );
    assert!(ui.input("question-next", Input::Activate));
    assert!(ui.input("question-choice-0", Input::Activate));
    assert!(ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
    let calls = files.calls.lock().unwrap().clone();
    let [(file, QuestionFile::Path(path))] = calls.as_slice() else {
        panic!("expected one staged file")
    };
    assert_eq!(path.to_str(), Some("/fixtures/example.png"));
    assert_eq!(file.request_id, "ask");
    assert_eq!(file.question, 0);
    let replies = files.replies.lock().unwrap().clone();
    let [QuestionReply::Answer { answers }] = replies.as_slice() else {
        panic!("expected one answer")
    };
    assert_eq!(answers[0].attachments, [file.upload_id]);
    assert!(answers[1].attachments.is_empty());
    assert!(ui.node("file-name").is_none());
}

#[test]
fn failed_answers_retry_the_same_upload_and_remove_it_before_sending() {
    let (mut ui, files, _) = session(true);
    pick(&mut ui);
    assert_eq!(
        ui.node("question-file-notice").unwrap().control.name(),
        "Retry upload"
    );
    assert!(!ui.input("question-next", Input::Activate));
    assert!(ui.input("question-file-retry", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("question-file-retry").is_none());
    assert!(ui.input("question-file-remove", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("question-file-name").is_none());
    assert!(!ui.input("question-next", Input::Activate));
    let calls = files.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].0, calls[2].0);
    assert!(matches!(calls[2].1, QuestionFile::Remove));
}

#[test]
fn paste_in_the_custom_answer_stages_an_image_and_preserves_text_edits() {
    let (mut ui, files, _) = session(false);
    ui.set_transfer_reader(|| Transfer {
        files: vec![],
        image: Some(PastedImage {
            bytes: vec![1, 2, 3],
            format: ImageFormat::Png,
        }),
    });
    assert!(ui.paste_command(Some("question-text"), |_| Some((String::new(), 0..0))));
    ui.poll_local(|| {});
    let log = files.calls.lock().unwrap();
    let [(upload, QuestionFile::Clipboard(bytes))] = log.as_slice() else {
        panic!("expected pasted image")
    };
    assert_eq!(upload.name, "paste.png");
    assert_eq!(bytes.as_ref(), &[1, 2, 3]);
    drop(log);
    ui.set_transfer_reader(Transfer::default);
    ui.set_clipboard_reader(|| Some("🍊".into()));
    assert!(ui.paste_command(Some("question-text"), |_| Some((String::new(), 0..0))));
    assert!(
        matches!(&ui.node("question-text").unwrap().control,Control::Editor{value,..} if value=="🍊")
    );
    assert!(ui.node("file-name").is_none());
}

#[test]
fn late_question_file_pickers_cannot_upload_into_replacement_requests() {
    let (mut ui, files, log) = session(false);
    assert!(ui.input("question-attach", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    log.borrow()[0]
        .borrow_mut()
        .send(Event::PermissionCancelled("ask".into()));
    ui.poll_local(|| {});
    log.borrow()[0].borrow_mut().send(question(&files, false));
    ui.poll_local(|| {});
    if let Some(done) = picker.finish(Ok(vec!["/fixtures/old.png".into()])) {
        ui.complete(done);
    }
    ui.poll_local(|| {});
    assert!(files.calls.lock().unwrap().is_empty());
    assert!(ui.node("question-file-name").is_none());
}

#[test]
fn going_back_after_a_failed_upload_keeps_the_retry_reachable() {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 840., 680.);
    let files = Files::default();
    let replies = files.replies.clone();
    let calls = files.calls.clone();
    let permission = Permission::question(
        "ask".into(),
        serde_json::json!({
            "questions": [
                {"question":"When?", "allowCustom":false, "options":[{"label":"Today"},{"label":"Later"}]},
                {"question":"Example?", "options":[{"label":"A"},{"label":"B"}]}
            ]
        }),
        move |reply| {
            replies.lock().unwrap().push(reply);
            std::future::ready(true)
        },
    )
    .unwrap()
    .with_question_files(
        ThreadId::try_from("00000000-0000-4000-8000-000000000001").unwrap(),
        move |upload, source| {
            let mut calls = calls.lock().unwrap();
            calls.push((upload, source));
            std::future::ready(if calls.len() == 1 { Err("Retry upload".into()) } else { Ok(()) })
        },
    );
    send(&mut ui, "start");
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Permission(permission));
    ui.poll_local(|| {});
    assert!(ui.input("question-choice-0", Input::Activate));
    assert!(ui.input("question-next", Input::Activate));
    pick(&mut ui);
    assert!(ui.node("question-file-retry").is_some());
    assert!(ui.input("question-back", Input::Activate));
    assert!(ui.node("question-file-retry").is_none());
    assert!(
        ui.input("question-next", Input::Activate),
        "a later failed upload trapped the user on the earlier question"
    );
    assert!(!ui.input("question-next", Input::Activate));
    assert!(ui.input("question-file-retry", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
    let calls = files.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].0.question, 1);
    let replies = files.replies.lock().unwrap().clone();
    let [QuestionReply::Answer { answers }] = replies.as_slice() else {
        panic!("expected one answer")
    };
    assert!(answers[0].attachments.is_empty());
    assert_eq!(answers[1].attachments, [calls[0].0.upload_id]);
}
