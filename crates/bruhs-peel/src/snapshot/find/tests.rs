use super::*;
use crate::{snapshot::decode, EpochMs};
use peel::{Control, Input, Session, Shortcut};
use serde_json::json;

fn thread() -> Session<Sidebar> {
    let bytes = serde_json::to_vec(&json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
        {"role":"user","content":"Where is the cargo config?"},
        {"role":"assistant","content":"The cargo config is in `.cargo`.","tool_calls":[
            {"tool":"Bash","id":"ls","input":{"command":"ls hidden-cargo"},"output":"config.toml"}
        ]},
        {"role":"user","content":"Thanks"}
    ]}]}))
    .unwrap();
    Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.)
}

fn selected(ui: &Session<Sidebar>) -> Option<String> {
    let node = ui.node("reply")?;
    let Control::Document { text, style, .. } = &node.control else {
        return None;
    };
    let range = style.as_ref()?.search_match.clone()?;
    Some(
        text.text()
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect(),
    )
}

fn count(ui: &Session<Sidebar>) -> String {
    ui.node("thread-find-count")
        .map(|n| n.control.name().to_owned())
        .unwrap_or_default()
}

#[test]
fn find_text_includes_the_message_thinking_error_and_tool_strings() {
    let message: Message = serde_json::from_value(json!({
        "role":"assistant","content":"hello rust","thinking":"ponder","error":"boom",
        "tool_calls":[{"tool":"Bash","id":"1","input":{"command":"cargo test"},"output":"ok"}]
    }))
    .unwrap();
    let text = searchable_text(&message);
    for part in ["hello rust", "ponder", "boom", "Bash", "cargo test", "ok"] {
        assert!(text.contains(part), "{text}");
    }
    let legacy: Message = serde_json::from_value(json!({
        "role":"assistant","content":"Agent error: boom","error":"boom"
    }))
    .unwrap();
    assert_eq!(searchable_text(&legacy).matches("boom").count(), 1);
}

#[test]
fn cmd_f_finds_in_the_thread_steps_through_matches_and_closes_back_to_the_draft() {
    let mut ui = thread();
    assert!(ui.node("thread-find").is_none());
    assert!(ui.shortcut(Shortcut::character('f', false, false), Some("draft")));
    assert_eq!(ui.take_focus(), Some(FIND_FIELD));
    assert_eq!(
        ui.node(FIND_FIELD).map(|n| n.control.name()),
        Some("Find in thread")
    );
    assert_eq!(count(&ui), "");
    assert!(ui.input(FIND_FIELD, Input::Edit("CARGO".into())));
    assert_eq!(count(&ui), "1 of 4");
    assert_eq!(selected(&ui).as_deref(), Some("cargo"));
    assert!(ui.input(FIND_FIELD, Input::Activate));
    assert_eq!(count(&ui), "2 of 4");
    assert_eq!(selected(&ui).as_deref(), Some("cargo"));
    assert!(ui.input("thread-find-next", Input::Activate));
    assert_eq!(count(&ui), "3 of 4");
    assert_eq!(selected(&ui).as_deref(), Some("cargo"));
    assert!(ui.input("thread-find-next", Input::Activate));
    assert_eq!(count(&ui), "4 of 4");
    let hidden = selected(&ui).expect("the tool call's message");
    assert!(hidden.contains("The cargo config"), "{hidden}");
    assert!(!hidden.contains("Thanks"), "{hidden}");
    assert!(ui.input("thread-find-next", Input::Activate));
    assert_eq!(count(&ui), "1 of 4");
    assert!(ui.input(FIND_FIELD, Input::Edit("nothing here".into())));
    assert_eq!(count(&ui), "No matches");
    assert_eq!(selected(&ui), None);
    assert!(ui.input(FIND_FIELD, Input::Cancel));
    assert!(ui.node(FIND_FIELD).is_none());
    assert_eq!(selected(&ui), None);
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn find_bar_buttons_are_named_for_assistive_technology() {
    let mut ui = thread();
    ui.dispatch(crate::Action::Find(FindEvent::Open(Some("reply"))));
    for (key, name) in [
        ("thread-find-prev", "Previous match"),
        ("thread-find-next", "Next match"),
        ("thread-find-close", "Close find"),
    ] {
        let node = ui.node(key).expect(key);
        assert_eq!(node.control.accessibility_label(), Some(name));
    }
    assert!(ui.input("thread-find-close", Input::Activate));
    assert!(ui.node("thread-find-close").is_none());
    let _ = ui.take_focus();
}

#[test]
fn a_match_in_the_answer_is_selected_there_even_when_a_tool_row_above_holds_the_query() {
    let bytes = serde_json::to_vec(
        &json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"Build it"},
            {"role":"assistant","content":"Use cargo to build.","tool_calls":[
                {"tool":"Bash","id":"b","input":{"command":"cargo build"},"output":"ok"}
            ]}
        ]}]}),
    )
    .unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1024., 650.);
    ui.dispatch(crate::Action::Find(FindEvent::Open(Some("reply"))));
    assert!(ui.input(FIND_FIELD, Input::Edit("cargo".into())));
    assert_eq!(count(&ui), "1 of 2");
    let Some(Control::Document { text, style, .. }) = ui.node("reply").map(|n| &n.control) else {
        panic!("expected transcript")
    };
    let all = text.text();
    assert!(all.contains("Ran cargo\n"), "{all}");
    let range = style
        .as_ref()
        .and_then(|s| s.search_match.clone())
        .expect("a match");
    let around: String = all
        .chars()
        .skip(range.start - 4)
        .take(range.len() + 4)
        .collect();
    assert_eq!(around, "Use cargo");
    let _ = ui.take_focus();
}

#[cfg(target_os = "macos")]
#[test]
fn find_keeps_the_query_and_active_match_in_the_owning_chat() {
    let bytes=serde_json::to_vec(&json!({"active_thread_id":"a","threads":[
        {"id":"a","updated_at_ms":4102444800000_i64,"title":"Apples","project_name":"","messages":[{"role":"assistant","content":"🧑‍🌾 Apple, apple and orange"}]},
        {"id":"b","updated_at_ms":4102444799000_i64,"title":"Oranges","project_name":"","messages":[{"role":"assistant","content":"🍊 Apple, apple and orange"}]}
    ]})).unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1120., 760.);
    let first = ui.model().threads["a"].key;
    let second = ui.model().threads["b"].key;
    assert_eq!(ui.model().current, "a");
    let open = Shortcut::character('f', false, false);
    assert!(ui.shortcut(open, Some("draft")));
    assert!(ui.input(FIND_FIELD, Input::Edit("apple".into())));
    assert!(ui.input(FIND_FIELD, Input::Activate));
    assert_eq!(count(&ui), "2 of 2");
    assert_eq!(selected(&ui).as_deref(), Some("apple"));
    assert!(ui.input("threads", Input::Open(second)));
    assert_eq!(ui.model().current, "b");
    assert!(
        ui.node(FIND_FIELD).is_none(),
        "Find followed a different conversation"
    );
    assert!(selected(&ui).is_none());
    assert!(ui.shortcut(open, Some("reply")));
    assert_eq!(count(&ui), "");
    assert!(ui.input(FIND_FIELD, Input::Edit("orange".into())));
    assert_eq!(count(&ui), "1 of 1");
    assert!(ui.input("threads", Input::Open(first)));
    assert_eq!(ui.model().current, "a");
    assert_eq!(count(&ui), "2 of 2");
    assert_eq!(selected(&ui).as_deref(), Some("apple"));
    assert!(ui.input("thread-find-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("threads", Input::Open(second)));
    assert_eq!(selected(&ui).as_deref(), Some("orange"));
    assert!(ui.input("thread-find-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("reply"));
}

#[cfg(target_os = "macos")]
#[test]
fn find_bar_fills_the_chat_pane_independently_of_reading_width() {
    let mut ui = thread();
    ui.dispatch(crate::Action::Find(FindEvent::Open(Some("reply"))));
    for width in [1280., 880., 1600.] {
        ui.resize(width, 820.);
        let field = ui.node(FIND_FIELD).unwrap().bounds;
        let close = ui.node("thread-find-close").unwrap().bounds;
        let pad = f64::from(BAR_PADDING);
        assert_eq!(
            field.x,
            f64::from(crate::tokens::SIDEBAR_WIDTH) + pad,
            "Find is inset into the reading column"
        );
        assert_eq!(width - close.x - close.width, pad);
        assert!(close.y < ui.node("reply").unwrap().bounds.y);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn find_frames_the_whole_unicode_message_without_neighboring_turns() {
    let bytes = serde_json::to_vec(
        &json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[
            {"role":"user","content":"🍏 Start"},
            {"role":"assistant","content":"🍊 Slice the orange. Peel the orange."},
            {"role":"user","content":"Done"}
        ]}]}),
    )
    .unwrap();
    let mut ui = Session::new(decode(&bytes, EpochMs::now()).unwrap(), 1280., 820.);
    ui.dispatch(crate::Action::Find(FindEvent::Open(Some("reply"))));
    let outline = |ui: &Session<Sidebar>| {
        let Control::Document { text, style, .. } = &ui.node("reply")?.control else {
            return None;
        };
        let outline = style.as_ref()?.search_outline.as_ref()?;
        let range = &outline.range;
        let units = text.text().encode_utf16().collect::<Vec<_>>();
        Some(String::from_utf16(&units[range.clone()]).unwrap())
    };
    assert!(ui.input(FIND_FIELD, Input::Edit("orange".into())));
    let first = outline(&ui).expect("active message");
    assert!(
        first.contains("🍊 Slice the orange. Peel the orange."),
        "{first}"
    );
    assert!(
        !first.contains("Start") && !first.contains("Done"),
        "{first}"
    );
    assert!(ui.input(FIND_FIELD, Input::Activate));
    assert_eq!(outline(&ui), Some(first));
    assert!(ui.input(FIND_FIELD, Input::Edit("missing".into())));
    assert_eq!(outline(&ui), None);
    assert!(ui.input(FIND_FIELD, Input::Edit("Start".into())));
    assert!(outline(&ui).unwrap().contains("🍏 Start"));
    assert!(ui.input(FIND_FIELD, Input::Cancel));
    assert_eq!(outline(&ui), None);
}
