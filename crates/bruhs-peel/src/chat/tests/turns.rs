mod choice;
#[cfg(target_os = "macos")]
mod spacing;
use super::*;
use peel::TextDecoration;

fn status(ui: &Session<impl App>) -> Option<String> {
    Some(ui.node("working-status")?.control.name().to_owned())
}

fn deliver(ui: &mut Session<impl App>, log: &Log, event: Event) {
    log.borrow()[0].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn tool(id: &str, command: &str) -> Event {
    Event::Tool(ToolCall {
        id: id.into(),
        tool: "Bash".into(),
        input: serde_json::json!({ "command": command }),
        text_offset: None,
        output: None,
        is_error: false,
    })
}

fn paragraph_at(text: &TextSnapshot, needle: &str) -> Option<peel::Paragraph> {
    let start = text.text().find(needle)?;
    text.runs()
        .into_iter()
        .find(|run| run.bytes.contains(&start))
        .and_then(|run| run.paragraph)
}

fn foreground_at(text: &TextSnapshot, needle: &str) -> Option<peel::Rgb> {
    let start = text.text().find(needle)?;
    text.runs()
        .into_iter()
        .find(|run| run.bytes.contains(&start))
        .and_then(|run| run.style.foreground)
}

#[test]
fn working_label_counts_whole_seconds_then_the_shared_duration() {
    assert_eq!(working::working_label(-5), "Working for 0s");
    assert_eq!(working::working_label(999), "Working for 0s");
    assert_eq!(working::working_label(12_400), "Working for 12s");
    assert_eq!(working::working_label(59_999), "Working for 59s");
    assert_eq!(working::working_label(222_000), "Working for 3m 42s");
}

#[test]
fn live_turn_shows_thinking_then_working_and_ticks_only_while_running() {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    assert!(status(&ui).is_none());
    send(&mut ui, "Question");
    assert_eq!(status(&ui).as_deref(), Some("Working for 0s"));
    assert_eq!(
        ui.node("working-thinking").map(|n| n.control.name()),
        Some("Thinking")
    );
    let ticks: Vec<_> = ui
        .take_requests()
        .into_iter()
        .filter_map(|request| request.delay())
        .collect();
    assert!(
        ticks
            .iter()
            .any(|delay| *delay <= std::time::Duration::from_secs(1)),
        "{ticks:?}"
    );
    deliver(&mut ui, &log, Event::Text("Partial".into()));
    assert!(ui.node("working-thinking").is_none());
    assert!(status(&ui).is_some_and(|s| s.starts_with("Working for ")));
    deliver(&mut ui, &log, Event::Done);
    assert!(status(&ui).is_none());
    ui.dispatch(Action::WorkingTick);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|request| request.delay().is_none()));
}

#[test]
fn finishing_or_stopping_the_turn_drops_the_pending_tick() {
    for stop in [false, true] {
        let (model, log) = test_model(None);
        let mut ui = Session::new(model, 1280., 740.);
        send(&mut ui, "Question");
        if stop {
            assert!(ui.input("send", Input::Activate));
        } else {
            deliver(&mut ui, &log, Event::Done);
        }
        assert!(status(&ui).is_none());
        assert!(
            ui.take_requests()
                .iter()
                .all(|request| request.delay().is_none()),
            "stop: {stop}"
        );
    }
}

#[test]
fn live_turn_waits_for_approval_and_answers_in_durian() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(
        &mut ui,
        &log,
        Event::Permission(Permission::new(
            "first".into(),
            "Bash",
            &serde_json::json!({"command":"ls"}),
            |_| std::future::ready(true),
        )),
    );
    assert_eq!(status(&ui).as_deref(), Some("Waiting for your approval"));
    deliver(&mut ui, &log, Event::PermissionCancelled("first".into()));
    assert!(status(&ui).is_some_and(|s| s.starts_with("Working for ")));
    deliver(
        &mut ui,
        &log,
        Event::Permission(
            Permission::question(
                "ask".into(),
                serde_json::json!({"questions":[
                    {"question":"Which?","options":[{"label":"A"},{"label":"B"}]}
                ]}),
                |_| std::future::ready(true),
            )
            .unwrap(),
        ),
    );
    assert_eq!(status(&ui).as_deref(), Some("Waiting for your answer"));
}

#[test]
fn live_thinking_and_tool_groups_follow_the_desktop_while_streaming() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, Event::Thinking("Plan".into()));
    let text = reply(&ui).text();
    assert!(text.ends_with("Thinking"), "{text}");
    deliver(&mut ui, &log, tool("one", "ls"));
    deliver(&mut ui, &log, tool("two", "pwd"));
    let text = reply(&ui).text();
    assert!(
        text.ends_with("Ran 2 commands\nRunning ls\nRunning pwd"),
        "{text}"
    );
    deliver(&mut ui, &log, Event::Text("Answer".into()));
    let text = reply(&ui).text();
    assert!(text.contains("Thought process\n"), "{text}");
    deliver(&mut ui, &log, Event::Done);
    let text = shown(&ui);
    assert!(
        text.ends_with("Thought process\nRan 2 commands\nAnswer"),
        "{text}"
    );
}

#[test]
fn failed_turns_and_tools_use_the_desktop_lychee_tones() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(
        &mut ui,
        &log,
        Event::Tool(ToolCall {
            id: "bad".into(),
            tool: "Bash".into(),
            input: serde_json::json!({"command":"false"}),
            text_offset: None,
            output: Some("exit 1".into()),
            is_error: true,
        }),
    );
    deliver(&mut ui, &log, Event::Failed("Provider error 🍊".into()));
    let text = reply(&ui);
    assert!(
        text.text().ends_with("Provider error 🍊"),
        "{}",
        text.text()
    );
    let danger = foreground_at(&text, "(failed)").expect("failed row");
    assert_eq!(danger, crate::appearance::danger_text());
    let error = paragraph_at(&text, "Provider error").expect("error paragraph");
    assert!(matches!(
        error.decoration,
        Some(TextDecoration::Background {
            radius: 8,
            padding_x: 13,
            padding_y: 9,
            border: Some(_),
            ..
        })
    ));
    assert_eq!(ui.node("retry").unwrap().control.name(), "Retry");
    assert!(status(&ui).is_none());
}

#[test]
fn a_turn_bumps_its_thread_when_it_starts_and_when_it_finishes() {
    let (mut model, log) = test_model(None);
    let id = model.current.clone();
    model.threads.get_mut(&id).unwrap().updated_at_ms = 10;
    let mut ui = Session::new(model, 1280., 740.);
    let before = EpochMs::now().as_millis();
    send(&mut ui, "Question");
    let started = ui.model().threads[&id].updated_at_ms;
    assert!(started >= before, "{started} < {before}");
    std::thread::sleep(std::time::Duration::from_millis(5));
    deliver(&mut ui, &log, Event::Done);
    let finished = ui.model().threads[&id].updated_at_ms;
    assert!(finished > started, "{finished} <= {started}");
}

#[test]
fn live_work_follows_the_growing_answer_then_moves_above_it_at_completion() {
    let (mut ui, log) = window();
    send(&mut ui, "Check this");
    deliver(&mut ui, &log, Event::Thinking("Plan".into()));
    deliver(&mut ui, &log, Event::Text("Begin 🍊 **here**".into()));
    deliver(&mut ui, &log, tool("dir", "ls"));
    let first = reply(&ui);
    assert!(
        first
            .text()
            .ends_with("Thought process\nBegin 🍊 here\nRunning ls"),
        "live tools preceded the answer: {}",
        first.text()
    );
    let at = first
        .text()
        .split_once("here")
        .unwrap()
        .0
        .encode_utf16()
        .count();
    deliver(&mut ui, &log, Event::Text(" and continue".into()));
    let grown = reply(&ui);
    assert!(grown.text().ends_with("here and continue\nRunning ls"));
    assert_eq!(grown.remap_utf16(&first, at..at + 4), Some(at..at + 4));
    deliver(
        &mut ui,
        &log,
        Event::Output {
            id: "dir".into(),
            text: "folder".into(),
            error: false,
        },
    );
    let reported = reply(&ui);
    assert!(
        reported.text().ends_with("here and continue\nRan ls"),
        "{}",
        reported.text()
    );
    deliver(&mut ui, &log, Event::Done);
    let done = reply(&ui);
    assert!(shown(&ui).ends_with("Thought process\nRan ls\nBegin 🍊 here and continue"));
    let selected = done
        .remap_utf16(&reported, at..at + 4)
        .expect("keep selected text when activity moves");
    assert_eq!(
        String::from_utf16(&done.text().encode_utf16().collect::<Vec<_>>()[selected]).unwrap(),
        "here"
    );
}

#[test]
fn streamed_tool_result_without_a_call_remains_expandable_when_the_turn_finishes() {
    let (mut ui, log) = window();
    send(&mut ui, "Check the counter");
    deliver(&mut ui, &log, Event::Text("Found 🍊.".into()));
    deliver(
        &mut ui,
        &log,
        Event::Output {
            id: "detached".into(),
            text: "A follow-up check failed.".into(),
            error: true,
        },
    );
    let title = "Used Tool result (failed)";
    let text = reply(&ui).text();
    assert!(
        text.ends_with(&format!("Found 🍊.\n{title}")),
        "missing failed tool result in the live transcript"
    );
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected transcript")
    };
    let id = actions
        .iter()
        .find(|a| a.name == format!("{title}, expand activity"))
        .expect("accessible result disclosure")
        .id();
    assert!(ui.input("reply", Input::Open(id)));
    assert!(reply(&ui).text().contains("A follow-up check failed."));
    deliver(
        &mut ui,
        &log,
        Event::Output {
            id: "detached".into(),
            text: "Updated error.".into(),
            error: true,
        },
    );
    deliver(&mut ui, &log, Event::Done);
    let done = reply(&ui).text();
    assert_eq!(done.matches(title).count(), 1);
    assert!(!done.contains("A follow-up check failed."));
    assert!(
        done.contains("Used Tool result (failed)\nUpdated error.\nFound 🍊."),
        "{done}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn streaming_reply_offers_scroll_to_end_and_exposes_activity_disclosure_state() {
    let (mut ui, log) = window();
    send(&mut ui, "Review");
    deliver(&mut ui, &log, Event::Thinking("Plan 🍊".into()));
    deliver(&mut ui, &log, tool("run", "pwd"));
    let Control::Document { style, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected document")
    };
    let jump = style
        .as_ref()
        .and_then(|s| s.scroll_to_end)
        .expect("the Mac reply should offer Scroll to end");
    assert_eq!((jump.name, jump.distance), ("Scroll to end", 100));
    for open in [false, true] {
        let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
            panic!("expected document")
        };
        let action = actions
            .iter()
            .find(|a| a.name.starts_with("Thinking, "))
            .unwrap();
        assert_eq!(action.expanded, Some(open));
        let id = action.id();
        assert!(ui.input("reply", Input::Open(id)));
        assert_eq!(reply(&ui).text().contains("Plan 🍊"), !open);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn live_rows_clear_the_answer_and_status_by_the_same_gaps_as_the_reference() {
    let (mut ui, log) = window();
    let row = |ui: &Session<_>, label: &str| {
        paragraph_at(&reply(ui), label).unwrap_or_else(|| panic!("missing {label}"))
    };
    let footer = |ui: &Session<_>| {
        let Control::Document { footer_height, .. } = &ui.node("reply").unwrap().control else {
            panic!("missing transcript")
        };
        *footer_height
    };
    send(&mut ui, "Question");
    assert_eq!(footer(&ui), 66, "pending");
    deliver(&mut ui, &log, Event::Thinking("First.\nSecond.".into()));
    assert_eq!(row(&ui, "Thinking").after, 7);
    deliver(&mut ui, &log, Event::Text("Beginning 🍊".into()));
    assert_eq!(row(&ui, "Thought process").after, 9, "answer padding");
    assert_eq!(footer(&ui), 50, "status after prose");
    deliver(&mut ui, &log, tool("one", "ls"));
    assert_eq!(row(&ui, "Running ls").before, 11, "tool after prose");
    assert_eq!(footer(&ui), 53, "status after a tool");
    deliver(
        &mut ui,
        &log,
        Event::Text("\n\n```rust\nlet fruit = 7;".into()),
    );
    assert_eq!(row(&ui, "Running ls").before, 22, "tool after a code panel");
    deliver(&mut ui, &log, tool("two", "pwd"));
    assert_eq!(footer(&ui), 53, "status after grouped tools");
    assert_eq!(row(&ui, "Ran 2 commands").before, 22);
    assert_eq!(row(&ui, "Ran 2 commands").after, 5);
    let pitch = |label: &str| {
        let row = row(&ui, label);
        (row.before, row.line_height, row.after)
    };
    assert_eq!(pitch("Running ls"), (3, 24, 4));
    assert_eq!(pitch("Running pwd"), (3, 24, 11));
    deliver(&mut ui, &log, Event::Text("\n```\n\nDone.".into()));
    assert_eq!(row(&ui, "Ran 2 commands").before, 11);
    assert!(reply(&ui)
        .text()
        .ends_with("\nDone.\nRan 2 commands\nRunning ls\nRunning pwd"));
    deliver(&mut ui, &log, Event::Done);
    assert_eq!(footer(&ui), 8, "space above the composer");
    assert_eq!(
        row(&ui, "Ran 2 commands").after,
        13,
        "answer after closed work"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn scrolled_messages_reach_the_composer_and_what_sits_above_it() {
    let (mut ui, log) = window();
    let check = |ui: &Session<_>, label: &str| {
        let reply = ui.node("reply").expect("transcript").bounds;
        let composer = ui
            .backgrounds()
            .iter()
            .find(|b| b.radius == bruhs_ui::tokens::CHAT_COMPOSER_RADIUS)
            .expect("composer")
            .bounds;
        let top = ui
            .node("notice")
            .map_or(composer.y, |notice| notice.bounds.y);
        let gap = top - reply.y - reply.height;
        assert!(
            (0. ..=1.).contains(&gap),
            "{label}: messages are cut off {gap} points early"
        );
    };
    send(&mut ui, "Question");
    check(&ui, "pending");
    deliver(&mut ui, &log, Event::Text("Answer 🍊".into()));
    for width in [560., 680., 900., 1280.] {
        ui.resize(width, 720.);
        check(&ui, &format!("streaming at {width}"));
    }
    deliver(&mut ui, &log, Event::Done);
    for width in [560., 680., 900., 1280.] {
        ui.resize(width, 720.);
        check(&ui, &format!("finished at {width}"));
    }
}
