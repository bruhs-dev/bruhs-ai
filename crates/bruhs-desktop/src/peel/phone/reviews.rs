use super::*;
use bruhs_models::{
    logic::user_question::QuestionReply,
    mobile::{MobileDecision, MobilePermission, MobileQuestionAnswer, MobileQuestionReply},
};
use std::sync::{Arc, Mutex};

pub(super) struct Events(pub(super) mpsc::UnboundedReceiver<chat::Event>);

impl chat::Turn for Events {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<chat::Event> {
        self.0
            .poll_recv(cx)
            .map(|event| event.unwrap_or(chat::Event::Done))
    }
}

pub(super) fn question(
    deliver: impl Fn(QuestionReply) -> bool + Send + Sync + 'static,
) -> chat::Event {
    chat::Event::Permission(chat::Permission::question("choice".into(),serde_json::json!({
        "questions":[{"question":"Which tree should we inspect?","options":[{"label":"Apple"},{"label":"Pear"}]}]
    }),move |reply|std::future::ready(deliver(reply))).unwrap())
}

async fn pair(
    ui: &mut Session<impl App>,
    prompts: bool,
    approvals: bool,
) -> HostClient<HttpsTransport> {
    let clipboard = Rc::new(RefCell::new(String::new()));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            value.clone_into(&mut clipboard.borrow_mut());
            true
        }
    });
    wait(ui, |ui| ui.node("sharing-pair").is_some()).await;
    let mut expected = bruhs_models::mobile::MobileScopes::from([MobileScope::Read]);
    if prompts {
        expected.insert(MobileScope::Prompt);
    }
    if approvals {
        expected.insert(MobileScope::Approve);
        assert!(ui.input("sharing-pair-approvals", Input::Activate));
        if prompts {
            assert!(ui.input("sharing-approvals-prompts", Input::Activate));
        }
        assert!(ui.input("sharing-approvals-confirm", Input::Activate));
    } else if prompts {
        assert!(ui.input("sharing-pair-prompts", Input::Activate));
        assert!(ui.input("sharing-prompts-confirm", Input::Activate));
    } else {
        assert!(ui.input("sharing-pair", Input::Activate));
    }
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = parse_pairing(&clipboard.borrow(), false).unwrap();
    let client = HttpsTransport::new().unwrap();
    let issued = pair_desktop(&client, &pairing, "Test", false)
        .await
        .unwrap();
    assert_eq!(issued.device.scopes, expected);
    wait(ui, |ui| ui.node("sharing-copy").is_none()).await;
    HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap()
}

async fn accepted(
    ui: &mut Session<impl App>,
    phone: &HostClient<HttpsTransport>,
    action: MobileAction,
) -> bool {
    let cmd = command(phone.session().await.unwrap().next_sequence, action);
    let receipt = request(ui, phone.command(&cmd)).await.unwrap();
    assert_eq!(request(ui, phone.command(&cmd)).await.unwrap(), receipt);
    matches!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { queued: false }
    )
}

#[tokio::test]
async fn peel_phone_reviews_recheck_the_grant_front_request_and_desktop_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    let mut rx = Some(rx);
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        local_services(),
        move |_| Box::new(Events(rx.take().unwrap())),
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    let prompts = pair(&mut ui, true, false).await;
    let tools = pair(&mut ui, false, true).await;
    let both = pair(&mut ui, true, true).await;
    assert!(ui.dismiss_dialog());
    assert!(ui.input("draft", Input::Edit("Start".into())));
    assert!(ui.input("send", Input::Activate));
    let decisions = Arc::new(Mutex::new(vec![]));
    let send_tool = |file: &str| {
        let log = decisions.clone();
        tx.send(chat::Event::Permission(chat::Permission::new(
            "same".into(),
            "Read",
            &serde_json::json!({"file_path":file}),
            move |value| {
                log.lock().unwrap().push(value);
                std::future::ready(true)
            },
        )))
        .unwrap();
    };
    send_tool("notes.txt");
    wait(&mut ui, |ui| ui.node("permission-approve").is_some()).await;
    let id = request(&mut ui, both.thread_catalog()).await.unwrap()[0]
        .id
        .clone();
    let hidden = request(&mut ui, prompts.thread(&id, None)).await.unwrap();
    assert!(hidden.permission.is_none() && hidden.laptop_action_required);
    let old = request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .permission
        .unwrap();
    let decide = |p: &MobilePermission, decision| MobileAction::Permission {
        thread_id: id.clone(),
        request_id: p.request_id.clone(),
        turn_generation: p.turn_generation,
        review_hash: p.review_hash.clone(),
        decision,
    };
    send_tool("notes.txt");
    ui.poll_local(|| {});
    let new = request(&mut ui, tools.thread(&id, None))
        .await
        .unwrap()
        .permission
        .unwrap();
    assert_ne!(old.review_hash, new.review_hash);
    assert!(!accepted(&mut ui, &both, decide(&old, MobileDecision::Allow)).await);
    let mut stale = new.clone();
    stale.turn_generation += 1;
    assert!(!accepted(&mut ui, &tools, decide(&stale, MobileDecision::Allow)).await);
    assert!(decisions.lock().unwrap().is_empty());
    assert!(accepted(&mut ui, &tools, decide(&new, MobileDecision::Allow)).await);
    assert!(!accepted(&mut ui, &both, decide(&new, MobileDecision::Deny)).await);
    assert!(!ui.input("permission-deny", Input::Activate));
    send_tool(&"z".repeat(5000));
    ui.poll_local(|| {});
    let large = request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .permission
        .unwrap();
    assert!(!large.can_allow);
    assert!(!accepted(&mut ui, &both, decide(&large, MobileDecision::Allow)).await);
    assert!(ui.input("permission-deny", Input::Activate));
    assert!(!accepted(&mut ui, &both, decide(&large, MobileDecision::Deny)).await);
    assert_eq!(*decisions.lock().unwrap(), [true, false]);
    let answers = Arc::new(Mutex::new(Vec::new()));
    let log = answers.clone();
    tx.send(question(move |reply| {
        let mut replies = log.lock().unwrap();
        replies.push(reply);
        replies.len() > 1
    }))
    .unwrap();
    wait(&mut ui, |ui| ui.node("question-text").is_some()).await;
    for phone in [&tools, &prompts] {
        let page = request(&mut ui, phone.thread(&id, None)).await.unwrap();
        assert!(page.question.is_none() && page.laptop_action_required);
    }
    let q = request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .question
        .unwrap();
    let answer = |hash: &str| MobileAction::AnswerQuestion {
        thread_id: id.clone(),
        request_id: q.request_id.clone(),
        turn_generation: q.turn_generation,
        review_hash: hash.into(),
        reply: MobileQuestionReply::Answer {
            answers: vec![MobileQuestionAnswer {
                selected: vec![1],
                text: String::new(),
                attachments: vec![],
            }],
        },
    };
    assert!(!accepted(&mut ui, &prompts, answer(&q.review_hash)).await);
    assert!(ui.input("question-text", Input::Edit("Private draft".into())));
    assert!(!accepted(&mut ui, &both, answer(&q.review_hash)).await);
    assert!(request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .question
        .is_none());
    assert!(ui.input("question-text", Input::Edit(String::new())));
    let current = request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .question
        .unwrap();
    assert_ne!(current.review_hash, q.review_hash);
    assert!(answers.lock().unwrap().is_empty());
    assert!(accepted(&mut ui, &both, answer(&current.review_hash)).await);
    let retry = request(&mut ui, both.thread(&id, None))
        .await
        .unwrap()
        .question
        .unwrap();
    assert!(retry.error.is_some());
    assert!(!accepted(&mut ui, &both, answer(&current.review_hash)).await);
    assert!(accepted(&mut ui, &both, answer(&retry.review_hash)).await);
    wait(&mut ui, |ui| ui.node("question-text").is_none()).await;
    let replies = std::mem::take(&mut *answers.lock().unwrap());
    assert_eq!(replies.len(), 2);
    assert!(replies
        .iter()
        .all(|reply| matches!(reply,QuestionReply::Answer{answers} if answers[0].selected==[1])));
}
