use crate::views::chat::{behavior_tests::chat_window, AgentUiEvent, DesktopPermissionRequest};
use bruhs_models::logic::user_question::CHOICE_ADVANCE_DELAY_MS;
use bruhs_ui::zoom::px;
use gpui::{size, Modifiers, TestAppContext, VisualTestContext};
use serde_json::json;
use std::time::Duration;

#[gpui::test]
fn question_draft_survives_navigation_and_stays_out_of_composer(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    chat.update_in(cx, |chat, window, cx| {
            chat.input_state.update(cx, |input, cx| {
                input.set_value("Keep this draft", window, cx);
            });
            chat.apply_agent_event(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
                ticket: None,
                id: "question-fixture".into(),
                tool: bruhs_models::logic::user_question::TOOL_NAME.into(),
                input: json!({"questions": [
                    {"question": "Format?", "options": [{"label": "Concise"}, {"label": "Detailed"}]},
                    {"question": "Sections?", "multiSelect": true, "options": [{"label": "Setup"}, {"label": "Examples"}]},
                ]}),
                can_answer: true,
            }));
            cx.notify();
        });
    cx.run_until_parked();

    let click = |cx: &mut VisualTestContext, selector: &'static str| {
        let button = cx.debug_bounds(selector).expect(selector);
        assert!(button.left() >= px(0.0));
        assert!(button.right() <= px(640.0));
        assert!(button.top() >= px(0.0));
        assert!(button.bottom() <= px(480.0));
        cx.simulate_click(button.center(), Modifiers::default());
        cx.run_until_parked();
    };
    click(cx, "agent-question-option-0");
    click(cx, "agent-question-option-1");
    click(cx, "agent-question-next");
    click(cx, "agent-question-option-0");
    click(cx, "agent-question-option-1");
    let prompt = chat.read_with(cx, |chat, _| chat.question_prompt.clone().unwrap());
    prompt.update_in(cx, |prompt, window, cx| {
        assert_eq!(prompt.position, 1);
        prompt.fields[1]
            .as_ref()
            .unwrap()
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("Include current examples");
    cx.run_until_parked();
    click(cx, "agent-question-back");
    click(cx, "agent-question-next");

    prompt.read_with(cx, |prompt, _| {
        assert_eq!(prompt.answers[0].selected, vec![1]);
        assert_eq!(prompt.answers[1].selected, vec![0, 1]);
        assert_eq!(prompt.answers[1].text, "Include current examples");
    });
    chat.read_with(cx, |chat, cx| {
        assert_eq!(
            chat.input_state.read(cx).value().as_str(),
            "Keep this draft"
        );
    });
    chat.update(cx, |chat, cx| {
        chat.apply_agent_event(AgentUiEvent::PermissionCancelled("question-fixture".into()));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(chat.read_with(cx, |chat, _| chat.question_prompt.is_none()));
}

#[gpui::test]
fn question_shortcuts_preserve_text_and_collapsed_answers(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    chat.update(cx, |chat, cx| {
        chat.apply_agent_event(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
            ticket: None,
            id: "shortcut-question-fixture".into(),
            tool: bruhs_models::logic::user_question::TOOL_NAME.into(),
            input: json!({"questions": [{
                "header": "Sections",
                "question": "Which sections should I include?",
                "multiSelect": true,
                "options": [{"label": "Setup"}, {"label": "Examples"}]
            }]}),
            can_answer: true,
        }));
        cx.notify();
    });
    cx.run_until_parked();
    let prompt = chat.read_with(cx, |chat, _| chat.question_prompt.clone().unwrap());

    chat.update_in(cx, |chat, window, cx| chat.chat_focus.focus(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("2 9 shift-1");
    cx.run_until_parked();
    assert_eq!(
        prompt.read_with(cx, |prompt, _| prompt.answers[0].selected.clone()),
        vec![1]
    );

    let toggle = cx.debug_bounds("agent-question-toggle").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-question-option-0").is_none());
    cx.simulate_keystrokes("1");
    prompt.update_in(cx, |prompt, window, cx| {
        assert_eq!(prompt.answers[0].selected, vec![1]);
        prompt.fields[0]
            .as_ref()
            .unwrap()
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("1");
    cx.run_until_parked();

    let toggle = cx.debug_bounds("agent-question-toggle").unwrap();
    cx.simulate_click(toggle.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-question-option-0").is_some());
    prompt.update_in(cx, |prompt, window, cx| {
        prompt.fields[0]
            .as_ref()
            .unwrap()
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("2");
    cx.run_until_parked();
    prompt.read_with(cx, |prompt, _| {
        assert_eq!(prompt.answers[0].selected, vec![1]);
        assert_eq!(prompt.answers[0].text, "12");
    });

    chat.update_in(cx, |chat, window, cx| chat.focus_composer(window, cx));
    cx.simulate_input("2");
    cx.run_until_parked();
    assert_eq!(
        prompt.read_with(cx, |prompt, _| prompt.answers[0].selected.clone()),
        vec![1]
    );
    chat.read_with(cx, |chat, cx| {
        assert_eq!(chat.input_state.read(cx).value().as_str(), "2")
    });
}

#[gpui::test]
fn single_choices_advance_after_the_last_selection_and_preserve_mixed_answers(
    cx: &mut TestAppContext,
) {
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    chat.update(cx, |chat, cx| {
        chat.apply_agent_event(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
            ticket: None,
            id: "single-choice-fixture".into(),
            tool: bruhs_models::logic::user_question::TOOL_NAME.into(),
            input: json!({"questions": [
                {"question":"Format?", "options":[
                    {"label":"Brief", "preview":"**One paragraph**"},
                    {"label":"Detailed"}
                ]},
                {"question":"Sections?", "multiSelect":true, "options":[{"label":"Examples"}]}
            ]}),
            can_answer: true,
        }));
        cx.notify();
    });
    cx.run_until_parked();
    let prompt = chat.read_with(cx, |chat, _| chat.question_prompt.clone().unwrap());
    let click = |cx: &mut VisualTestContext, selector| {
        let bounds = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(bounds.center(), Modifiers::default());
        cx.run_until_parked();
    };

    click(cx, "agent-question-preview-0");
    click(cx, "agent-question-next");
    assert!(prompt.read_with(cx, |prompt, _| prompt.answers[0].selected.is_empty()));
    assert_eq!(prompt.read_with(cx, |prompt, _| prompt.position), 0);

    let half_delay = Duration::from_millis(u64::from(CHOICE_ADVANCE_DELAY_MS / 2));
    click(cx, "agent-question-option-0");
    cx.executor().advance_clock(half_delay);
    click(cx, "agent-question-option-1");
    cx.executor().advance_clock(half_delay);
    cx.run_until_parked();
    assert_eq!(prompt.read_with(cx, |prompt, _| prompt.position), 0);
    cx.executor().advance_clock(half_delay);
    cx.run_until_parked();
    prompt.read_with(cx, |prompt, _| {
        assert_eq!(prompt.position, 1);
        assert_eq!(prompt.answers[0].selected, vec![1]);
    });

    click(cx, "agent-question-back");
    prompt.update_in(cx, |prompt, window, cx| {
        prompt.fields[0]
            .as_ref()
            .unwrap()
            .update(cx, |field, cx| field.focus(window, cx));
    });
    cx.simulate_input("Mention the fixes");
    cx.run_until_parked();
    click(cx, "agent-question-option-0");
    cx.executor().advance_clock(half_delay * 2);
    cx.run_until_parked();
    prompt.read_with(cx, |prompt, _| {
        assert_eq!(prompt.position, 0);
        assert_eq!(prompt.answers[0].selected, vec![0]);
        assert_eq!(prompt.answers[0].text, "Mention the fixes");
    });
    click(cx, "agent-question-next");
    assert_eq!(prompt.read_with(cx, |prompt, _| prompt.position), 1);
}

#[gpui::test]
fn native_files_stay_on_their_question_in_a_compact_window(cx: &mut TestAppContext) {
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(640.0), px(480.0)));
    chat.update(cx, |chat, cx| {
        chat.apply_agent_event(AgentUiEvent::PermissionRequest(DesktopPermissionRequest {
            ticket: None,
            id: "file-question-fixture".into(),
            tool: bruhs_models::logic::user_question::TOOL_NAME.into(),
            input: json!({"questions": [
                {"question":"Share release notes?"},
                {"question":"Format?", "allowCustom":false, "options":[{"label":"Concise"}]}
            ]}),
            can_answer: true,
        }));
        cx.notify();
    });
    cx.run_until_parked();
    let prompt = chat.read_with(cx, |chat, _| chat.question_prompt.clone().unwrap());
    prompt.update(cx, |prompt, cx| {
        prompt.record_fixture_upload(0);
        cx.notify();
    });
    cx.run_until_parked();
    let attach = cx
        .debug_bounds("agent-question-attach")
        .expect("attach files");
    assert!(attach.bottom() < px(480.0));
    assert!(cx.debug_bounds("agent-question-file-0").is_some());
    let next = cx.debug_bounds("agent-question-next").unwrap();
    cx.simulate_click(next.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-question-attach").is_none());
    assert!(cx.debug_bounds("agent-question-file-0").is_none());
    let back = cx.debug_bounds("agent-question-back").unwrap();
    cx.simulate_click(back.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-question-file-0").is_some());
    prompt.read_with(cx, |prompt, _| {
        assert_eq!(prompt.answers[0].attachments.len(), 1);
        assert!(prompt.answers[1].attachments.is_empty());
    });
}
