use crate::views::chat::{behavior_tests::chat_window, AgentUiEvent, DesktopPermissionRequest};
use bruhs_models::logic::user_question::{QuestionReply, CHOICE_ADVANCE_DELAY_MS, TOOL_NAME};
use bruhs_peel::chat::{desktop, Event, Permission, Turn};
use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext};
use peel::{Control, Input, Session};
use std::{
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

struct Pending(Option<Event>);
impl Turn for Pending {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        self.0.take().map_or(Poll::Pending, Poll::Ready)
    }
}

#[gpui::test]
fn peel_question_matches_desktop_choices_focus_and_navigation(cx: &mut TestAppContext) {
    let input = serde_json::json!({"questions":[
        {"header":"Release","question":"Which build?", "options":[
            {"label":"Stable","preview":"**Current release**"},{"label":"Preview"}]},
        {"header":"Review","question":"Which areas?","multiSelect":true,"options":[
            {"label":"Selection"},{"label":"Drafts"}]}
    ]});
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.), px(480.)));
    chat.update_in(cx, |chat, window, cx| {
        chat.input_state
            .update(cx, |input, cx| input.set_value("Later 🍊", window, cx));
        chat.apply_agent_event(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
            ticket: None,
            id: "questions".into(),
            tool: TOOL_NAME.into(),
            input: input.clone(),
            can_answer: true,
        }));
        chat.chat_focus.focus(window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    let prompt = chat.read_with(cx, |chat, _| chat.question_prompt.clone().unwrap());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let log = sent.clone();
    let mut event = Some(Event::Permission(
        Permission::question("questions".into(), input, move |reply| {
            log.lock().unwrap().push(reply);
            std::future::ready(true)
        })
        .unwrap(),
    ));
    let model = desktop("Fixture".into(), "claude/fixture".into(), move |_| {
        Box::new(Pending(event.take()))
    });
    let mut ui = Session::new(model, 640., 480.);
    assert!(ui.input("draft", Input::Edit("Review".into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit("Later 🍊".into())));
    let Control::Document { text, .. } = &ui.node("question-body").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Current release"));
    assert!(cx.debug_bounds("agent-question-preview-0").is_some());
    cx.simulate_keystrokes("2");
    cx.run_until_parked();
    assert!(ui.digit('2', Some("question-body")));
    let timer = ui.take_requests().pop().unwrap();
    let delay = Duration::from_millis(CHOICE_ADVANCE_DELAY_MS.into());
    assert_eq!(timer.delay(), Some(delay));
    cx.executor().advance_clock(delay);
    cx.run_until_parked();
    assert!(ui.complete(timer.run().unwrap()));
    assert_eq!(prompt.read_with(cx, |state, _| state.position), 1);
    assert_eq!(
        ui.node("question-next").unwrap().control.name(),
        "Send answers"
    );
    for digit in ['1', '2'] {
        cx.simulate_keystrokes(&digit.to_string());
        cx.run_until_parked();
        assert!(ui.digit(digit, Some("question-body")));
    }
    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(480.));
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "agent-question-toggle");
    assert!(ui.input("question-toggle", Input::Activate));
    assert!(cx.debug_bounds("agent-question-option-0").is_none());
    assert!(ui.node("question-choice-0").is_none());
    prompt.update_in(cx, |prompt, window, cx| {
        prompt.fields[1]
            .as_ref()
            .unwrap()
            .update(cx, |field, cx| field.focus(window, cx));
    });
    cx.simulate_input("1 extra");
    cx.run_until_parked();
    assert!(!ui.digit('1', Some("question-text")));
    assert!(ui.input("question-text", Input::Edit("1 extra".into())));
    for (selector, key) in [
        ("agent-question-toggle", "question-toggle"),
        ("agent-question-back", "question-back"),
        ("agent-question-next", "question-next"),
    ] {
        click(cx, selector);
        assert!(ui.input(key, Input::Activate));
    }
    let answers = prompt.read_with(cx, |state, _| state.answers.clone());
    assert_eq!(answers[0].selected, [1]);
    assert_eq!(answers[1].selected, [0, 1]);
    assert_eq!(answers[1].text, "1 extra");
    assert!(sent.lock().unwrap().is_empty());
    assert!(ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(*sent.lock().unwrap(), [QuestionReply::Answer { answers }]);
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!()
    };
    chat.read_with(cx, |chat, cx| {
        assert_eq!(chat.input_state.read(cx).value().as_str(), value.as_str())
    });
}
