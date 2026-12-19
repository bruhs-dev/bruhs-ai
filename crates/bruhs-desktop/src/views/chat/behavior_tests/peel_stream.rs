use super::{chat_window, AgentUiEvent, TestAppContext};
use bruhs_models::logic::transcript::ToolCall;
use bruhs_peel::chat::{desktop, Event};
use bruhs_ui::text::work;
use peel::{Control, Input, Session};
use std::time::Instant;
use std::{cell::RefCell, rc::Rc};

#[path = "../../../../../bruhs-peel/examples/support/long_reply.rs"]
mod fixture;
use fixture::{source, OUTPUT, TOKEN};

fn measure(renderer: &str, count: usize, sample: usize, phase: &str, step: impl FnOnce()) {
    _ = work::take();
    let started = Instant::now();
    step();
    let us = started.elapsed().as_secs_f64() * 1e6;
    let work = work::take();
    println!(
        "REPLY {}",
        serde_json::json!({
            "renderer":renderer,"count":count,"sample":sample,"phase":phase,"us":us,
            "source_bytes":work.source_bytes,"paragraphs":work.paragraphs,"layout_requests":work.layouts
        })
    );
}

fn peel_session(count: usize, sample: usize, initial: &str) {
    let events = Rc::new(RefCell::new(None));
    let producer = events.clone();
    let model = desktop("Fixture".into(), "codex/fixture".into(), move |_| {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        producer.replace(Some(tx));
        Box::new(super::peel::Reply(rx))
    });
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("Explain".into())));
    assert!(ui.input("send", Input::Activate));
    let tx = events.take().unwrap();
    assert!(tx.send(Event::Text(initial.to_owned())).is_ok());
    ui.poll_local(|| {});
    for (phase, event) in [
        ("token", Event::Text(TOKEN.into())),
        (
            "tool",
            Event::Tool(ToolCall {
                id: "local".into(),
                tool: "Bash".into(),
                input: serde_json::json!({"command":"echo fixture"}),
                text_offset: None,
                output: None,
                is_error: false,
            }),
        ),
        (
            "output",
            Event::Output {
                id: "local".into(),
                text: OUTPUT.into(),
                error: false,
            },
        ),
        (
            "result",
            Event::Result {
                answer: String::new(),
                duration_ms: 100,
                usage: None,
            },
        ),
        ("done", Event::Done),
    ] {
        if phase == "result" {
            measure("session", count, sample, "resize", || ui.resize(920., 650.));
        }
        assert!(tx.send(event).is_ok());
        measure("session", count, sample, phase, || ui.poll_local(|| {}));
    }
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    let value = text.text();
    assert!(value.contains(fixture::CODE));
    assert!(value.ends_with(&format!("Tail{TOKEN}")));
    assert_eq!(value.matches("Paragraph ").count(), count);
}

fn desktop_events() -> [(&'static str, AgentUiEvent); 5] {
    [
        ("token", AgentUiEvent::Text(TOKEN.into())),
        (
            "tool",
            AgentUiEvent::ToolCall {
                id: "local".into(),
                tool: "Bash".into(),
                input: serde_json::json!({"command":"echo fixture"}),
            },
        ),
        (
            "output",
            AgentUiEvent::ToolResult {
                tool_use_id: "local".into(),
                content: OUTPUT.into(),
                is_error: false,
            },
        ),
        (
            "result",
            AgentUiEvent::Result {
                result: String::new(),
                duration_ms: 100,
                usage: Default::default(),
            },
        ),
        ("done", AgentUiEvent::Done),
    ]
}

#[gpui::test]
#[ignore = "manual matched live reply costs, run alone with --ignored --nocapture"]
fn paired_reply_cost(cx: &mut TestAppContext) {
    use gpui::{px, size};
    let (chat, cx) = chat_window(cx);
    let samples = std::env::var("BRUHS_REPLY_SAMPLES").map_or(21, |s| s.parse::<usize>().unwrap());
    for count in [100, 1_000, 10_000] {
        let initial = source(count);
        for sample in 0..=samples {
            if sample % 2 == 0 {
                peel_session(count, sample, &initial);
            }
            cx.simulate_resize(size(px(1280.), px(740.)));
            chat.update(cx, |chat, cx| {
                chat.content_blocks.clear();
                let mut message = super::super::Message::assistant_streaming(1, None);
                message.content = initial.clone().into();
                chat.messages = vec![message];
                chat.is_streaming = true;
                chat.scroll_messages_to_bottom();
                cx.notify();
            });
            cx.run_until_parked();
            for (phase, event) in desktop_events() {
                if phase == "result" {
                    measure("gpui", count, sample, "resize", || {
                        cx.simulate_resize(size(px(920.), px(650.)));
                        cx.run_until_parked();
                    });
                }
                measure("gpui", count, sample, phase, || {
                    chat.update(cx, |chat, cx| {
                        chat.apply_agent_event(event);
                        cx.notify();
                    });
                    cx.run_until_parked();
                });
            }
            chat.read_with(cx, |chat, _| {
                assert_eq!(
                    chat.messages[0].content.as_str(),
                    format!("{initial}{TOKEN}")
                );
                assert_eq!(
                    chat.messages[0].tool_calls[0].output.as_deref(),
                    Some(OUTPUT)
                );
                assert!(!chat.is_streaming);
            });
            if sample % 2 == 1 {
                peel_session(count, sample, &initial);
            }
        }
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
#[ignore = "manual GPUI reading position reference, run with --ignored --nocapture"]
fn paired_reply_reader(cx: &mut TestAppContext) {
    reference(cx, false);
}

#[cfg(debug_assertions)]
#[gpui::test]
#[ignore = "manual GPUI following reference, run with --ignored --nocapture"]
fn paired_reply_follow(cx: &mut TestAppContext) {
    reference(cx, true);
}

#[cfg(debug_assertions)]
fn reference(cx: &mut TestAppContext, follow_end: bool) {
    use gpui::{point, px, size, Modifiers, MouseButton};
    let count = std::env::var("BRUHS_REPLY_PARAGRAPHS")
        .map_or(100, |s| s.parse::<usize>().expect("paragraph count"));
    let selector = match count {
        100 => "rich-code-50",
        1_000 => "rich-code-500",
        10_000 => "rich-code-5000",
        _ => panic!("expected 100, 1000 or 10000 paragraphs"),
    };
    let (chat, cx) = chat_window(cx);
    cx.simulate_resize(size(px(1280.), px(740.)));
    let initial = source(count);
    chat.update_in(cx, |chat, window, cx| {
        let mut message = super::super::Message::assistant_streaming(1, None);
        message.content = initial.clone().into();
        chat.messages = vec![message];
        chat.is_streaming = true;
        chat.scroll_messages_to_bottom();
        chat.messages_focus.focus(window, cx);
        cx.notify();
    });
    cx.run_until_parked();
    if !follow_end {
        let area = cx
            .debug_bounds("desktop-chat-transcript")
            .expect("transcript");
        let line = cx.debug_bounds(selector).expect("middle code block");
        let distance = line.center().y - area.origin.y - px(60.);
        chat.update(cx, |chat, cx| {
            chat.messages_viewport.scroll_by(distance);
            cx.notify();
        });
        cx.run_until_parked();
        let line = cx.debug_bounds(selector).expect("scrolled code");
        let from = point(line.origin.x + px(14.), line.center().y);
        let to = point(from.x + px(145.), from.y);
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    }
    let selection = cx.update(bruhs_ui::text::TextSelection::selected_text);
    assert_eq!(selection, if follow_end { "" } else { fixture::CODE });
    let inspect = |phase: &str, cx: &mut gpui::VisualTestContext| {
        let area = cx.debug_bounds("desktop-chat-transcript").unwrap();
        let offset = cx
            .debug_bounds(selector)
            .map(|code| f32::from(code.center().y - area.origin.y));
        if !follow_end {
            assert!(offset.is_some(), "missing reader anchor at {phase}");
        }
        let selected = cx.update(bruhs_ui::text::TextSelection::selected_text);
        let (focused, follow) = chat.update_in(cx, |chat, window, _| {
            (
                chat.messages_focus.is_focused(window),
                chat.messages_viewport.is_following_tail(),
            )
        });
        println!(
            "REFERENCE {}",
            serde_json::json!({"count":count,"phase":phase,"selection":selected,"same":selection==selected,"focus":focused,"following":follow,"y":offset})
        );
        assert_eq!(selected, selection, "selection at {phase}");
        assert!(focused, "focus at {phase}");
        assert_eq!(follow, follow_end, "follow at {phase}");
    };
    inspect("start", cx);
    for (phase, event) in desktop_events() {
        if phase == "result" {
            cx.simulate_resize(size(px(920.), px(650.)));
            cx.run_until_parked();
            inspect("resize", cx);
        }
        chat.update(cx, |chat, cx| {
            chat.apply_agent_event(event);
            cx.notify();
        });
        cx.run_until_parked();
        inspect(phase, cx);
    }
    chat.read_with(cx, |chat, _| {
        assert_eq!(
            chat.messages[0].content.as_str(),
            format!("{initial}{TOKEN}")
        );
        assert_eq!(
            chat.messages[0].tool_calls[0].output.as_deref(),
            Some(OUTPUT)
        );
        assert!(!chat.is_streaming);
    });
}
