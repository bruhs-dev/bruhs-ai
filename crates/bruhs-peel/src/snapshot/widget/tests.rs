use super::*;
use crate::EpochMs;
use peel::{Control, Input, Session};
use serde_json::{json, Value};
use std::sync::Mutex;

#[derive(Default)]
struct Storage {
    loads: Mutex<Vec<ExportWidget>>,
    saves: Mutex<Vec<(String, WidgetState)>>,
}

struct Host(Arc<Storage>);

impl WidgetHost for Host {
    fn load(&self, widget: &ExportWidget) -> Result<(String, WidgetState), String> {
        self.0
            .loads
            .lock()
            .expect("record loads")
            .push(widget.clone());
        let html = match &widget.source {
            WidgetSource::Html(html) => html.clone(),
            WidgetSource::Artifact(_) => "<p>Publication</p>".into(),
        };
        Ok((html, WidgetState::default()))
    }

    fn save(&self, key: &str, state: &WidgetState) -> Result<(), String> {
        self.0
            .saves
            .lock()
            .expect("record saves")
            .push((key.into(), state.clone()));
        Ok(())
    }
}

const ID: &str = "00000000-0000-4000-8000-000000000003";
const SOURCE: &str = "<button>Increment</button>\n";

fn session() -> (Session<Sidebar>, Arc<Storage>) {
    let content = format!("Intro\n\n```bruhs-html Counter\n{SOURCE}```\n\n```bruhs-artifact\n{{\"id\":\"{ID}\",\"title\":\"Chart\"}}\n```");
    let data = json!({"threads":[
        {"id":"one", "title":"First","project_name":"","messages":[
            {"role":"assistant","content":content,"started_at_ms":7}]},
        {"id":"two", "title":"Second","project_name":"","messages":[{"role":"assistant","content":"Other"}]}
    ]});
    let mut sidebar = super::super::decode(
        &serde_json::to_vec(&data).expect("fixture data"),
        EpochMs::new(1).expect("epoch"),
    )
    .expect("read threads");
    let storage = Arc::new(Storage::default());
    sidebar.layout.widgets.host = Some(Arc::new(Host(storage.clone())));
    (Session::new(sidebar, 1050., 680.), storage)
}

fn action(ui: &Session<Sidebar>, name: &str) -> u64 {
    let Control::Document { actions, .. } = &ui.node("reply").expect("reply").control else {
        panic!("missing transcript")
    };
    actions
        .iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .id()
}

fn press(ui: &mut Session<Sidebar>, name: &str) {
    let id = action(ui, name);
    assert!(ui.input("reply", Input::Open(id)));
}

fn request(ui: &mut Session<Sidebar>, key: &str) -> peel::Request<Action> {
    ui.take_requests()
        .into_iter()
        .find(|request| request.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn finish(ui: &mut Session<Sidebar>, key: &str) {
    let done = request(ui, key).run().expect("run request");
    assert!(ui.complete(done));
}

fn opened(ui: &Session<Sidebar>) -> &Open {
    ui.model().threads["one"]
        .reply
        .widget
        .open
        .as_ref()
        .expect("open widget")
}

fn packet(ui: &mut Session<Sidebar>, mut json: Value) {
    let id = opened(ui).id;
    json["bruhs"] = json!(1);
    json["nonce"] = json!(opened(ui).nonce);
    assert!(ui.input("reply", Input::Widget(id, json.to_string())));
}

#[test]
fn opening_another_card_or_leaving_expires_callbacks_and_uses_the_export_scopes() {
    let (mut ui, storage) = session();
    assert!(storage.loads.lock().expect("read loads").is_empty());
    press(&mut ui, "Open widget · Counter");
    let stale = request(&mut ui, LOAD).run().expect("stale load");
    press(&mut ui, "Open widget · Chart");
    assert!(!ui.complete(stale));
    finish(&mut ui, LOAD);
    let id = opened(&ui).id;
    let (_, exported) = ui.model().threads["one"]
        .reply
        .export(0, "one")
        .expect("export widgets");
    assert_eq!(*storage.loads.lock().expect("read loads"), exported);
    assert!(ui.input("threads", Input::Open(1)));
    assert!(!ui.input("reply", Input::Widget(id, "{}".into())));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui.model().threads["one"].reply.widget.open.is_none());
    assert!(storage.saves.lock().expect("read saves").is_empty());
}

#[test]
fn only_the_latest_proposal_can_append_to_the_existing_draft() {
    let (mut ui, _) = session();
    ui.dispatch(Action::Draft("Keep".into()));
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    let id = opened(&ui).id;
    let proposal = json!({"type":"action","action":{"label":"Use","message":"Old"}});
    let wrong = json!({"type":"action","action":{"label":"Use","message":"Ignore"},"nonce":"wrong","bruhs":1});
    assert!(ui.input("reply", Input::Widget(id, wrong.to_string())));
    assert!(opened(&ui).proposal.is_none());
    packet(&mut ui, proposal);
    let stale = opened(&ui).proposal.clone().expect("proposal");
    packet(
        &mut ui,
        json!({"type":"action","action":{"label":"Use","message":"New"}}),
    );
    ui.dispatch(Action::Widget(Command::Review(id, stale, true)));
    assert_eq!(ui.model().threads["one"].draft, "Keep");
    press(&mut ui, "Add to draft · Counter");
    assert_eq!(ui.model().threads["one"].draft, "Keep\n\nNew");
    press(&mut ui, "Close widget · Counter");
    assert!(!ui.input("reply", Input::Widget(id, "{}".into())));
}

#[test]
fn the_latest_state_is_saved_in_order_even_after_the_widget_closes() {
    let (mut ui, storage) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    for i in 1..=3 {
        packet(&mut ui, json!({"type":"state","state":{"custom":i}}));
    }
    press(&mut ui, "Close widget · Counter");
    press(&mut ui, "Open widget · Chart");
    finish(&mut ui, SAVE);
    finish(&mut ui, SAVE);
    finish(&mut ui, LOAD);
    let values = storage.saves.lock().expect("saved values");
    let key = widget_state_key("one/7/0/1", SOURCE);
    assert_eq!(values.len(), 2);
    assert_eq!(values[0].0, key);
    assert_eq!(values[1].0, key);
    assert_eq!(values[0].1.custom, json!(1));
    assert_eq!(values[1].1.custom, json!(3));
}

#[test]
fn opened_widget_has_one_selectable_heading_and_one_close_action() {
    let (mut ui, _) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    let Control::Document { text, actions, .. } = &ui.node("reply").expect("reply").control else {
        panic!("missing transcript")
    };
    assert_eq!(
        text.text().matches("Counter").count(),
        1,
        "widget heading appeared twice"
    );
    assert_eq!(
        actions
            .iter()
            .filter(|a| a.name == "Close widget · Counter")
            .count(),
        1
    );
}

fn page(ui: &Session<Sidebar>) -> &Page {
    opened(ui).page.as_ref().expect("page prepared")
}

#[test]
fn reload_keeps_the_latest_local_values_and_reset_follows_the_pending_save() {
    let (mut ui, storage) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    let old = opened(&ui).id;
    let nonce = opened(&ui).nonce.clone();
    packet(
        &mut ui,
        json!({"type":"state","state":{"custom":"private"}}),
    );
    let writing = request(&mut ui, SAVE);
    press(&mut ui, "Reload · Counter");
    finish(&mut ui, LOAD);
    assert_ne!(nonce, opened(&ui).nonce);
    assert!(!ui.input("reply", Input::Widget(old, "{}".into())));
    assert_eq!(page(&ui).state.custom, json!("private"));
    assert_eq!(storage.loads.lock().expect("loads").len(), 1);
    let before_reset = opened(&ui).id;
    press(&mut ui, "Reset saved values · Counter");
    finish(&mut ui, LOAD);
    assert_eq!(page(&ui).state, WidgetState::default());
    assert!(!ui.input("reply", Input::Widget(before_reset, "{}".into())));
    assert!(ui.complete(writing.run().expect("previous write")));
    finish(&mut ui, SAVE);
    let saves = storage.saves.lock().expect("saved values");
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[0].0, saves[1].0);
    assert_eq!(saves[0].1.custom, json!("private"));
    assert_eq!(saves[1].1, WidgetState::default());
}

#[test]
fn artifact_source_toggles_without_replacing_the_sandbox_or_exposing_saved_values() {
    let (mut ui, _) = session();
    press(&mut ui, "Open widget · Chart");
    finish(&mut ui, LOAD);
    let id = opened(&ui).id;
    let bytes = page(&ui).document.clone();
    packet(
        &mut ui,
        json!({"type":"state","state":{"custom":"private-value"}}),
    );
    for (label, shown) in [
        ("Show source · Chart", true),
        ("Hide source · Chart", false),
    ] {
        press(&mut ui, label);
        let Control::Document { text, .. } = &ui.node("reply").expect("reply").control else {
            panic!("missing transcript")
        };
        assert_eq!(text.text().contains("<p>Publication</p>"), shown);
        assert!(!text.text().contains("private-value"));
        assert!(Arc::ptr_eq(&bytes, &page(&ui).document));
        assert_eq!(opened(&ui).id, id);
    }
}

#[test]
fn html_export_uses_clean_source_and_ignores_a_dialog_from_a_previous_page() {
    let (mut ui, _) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    packet(
        &mut ui,
        json!({"type":"state","state":{"custom":"private-value"}}),
    );
    finish(&mut ui, SAVE);
    let dir = bruhs_os::temp::tempdir().expect("scratch");
    let path = dir.path().join("chosen.html");
    press(&mut ui, "Save HTML · Counter");
    let dialog = ui.take_file_prompt().expect("save dialog");
    assert_eq!(dialog.suggested_name.as_deref(), Some("widget.html"));
    assert!(ui.complete(dialog.finish(Ok(vec![path.clone()])).expect("destination")));
    finish(&mut ui, EXPORT);
    let html = std::fs::read_to_string(path).expect("HTML file");
    assert!(html.contains("Increment"));
    assert!(html.contains("frame.setAttribute('sandbox', 'allow-scripts')"));
    assert!(!html.contains("private-value"));
    assert!(!html.contains(&opened(&ui).nonce));
    assert!(!html.contains("window.webkit.messageHandlers.peel"));
    press(&mut ui, "Save HTML · Counter");
    let stale = ui.take_file_prompt().expect("second dialog");
    press(&mut ui, "Close widget · Counter");
    let path = dir.path().join("stale.html");
    if let Some(done) = stale.finish(Ok(vec![path.clone()])) {
        ui.complete(done);
    }
    assert!(!ui.take_requests().iter().any(|r| r.key() == Some(EXPORT)));
    assert!(!path.exists());
}

#[test]
fn expansion_reuses_the_document_and_escape_restores_the_reading_view() {
    let (mut ui, storage) = session();
    ui.dispatch(Action::Draft("Keep".into()));
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    let bytes = page(&ui).document.clone();
    let id = opened(&ui).id;
    press(&mut ui, "Expand · Counter");
    assert_eq!(ui.take_focus(), Some("widget-collapse"));
    assert!(ui.dialog_bounds().is_some());
    assert!(ui.node("draft").is_none());
    let Control::Document { text, .. } = &ui.node("reply").expect("expanded").control else {
        panic!("dialog transcript")
    };
    assert_eq!(text.media().len(), 1);
    assert!(text.media()[0].media.height > 360);
    assert!(Arc::ptr_eq(&bytes, &text.media()[0].media.bytes));
    packet(&mut ui, json!({"type":"state","state":{"custom":2}}));
    finish(&mut ui, SAVE);
    assert!(ui.dismiss_dialog());
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("reply"));
    assert_eq!(opened(&ui).id, id);
    assert!(Arc::ptr_eq(&bytes, &page(&ui).document));
    assert_eq!(page(&ui).state.custom, json!(2));
    assert_eq!(storage.loads.lock().expect("loads").len(), 1);
    assert_eq!(ui.model().threads["one"].draft, "Keep");
}

#[test]
fn accepting_an_expanded_proposal_closes_the_dialog_and_focuses_the_composer() {
    let (mut ui, _) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    press(&mut ui, "Expand · Counter");
    packet(
        &mut ui,
        json!({"type":"action","action":{"message":"Text","label":"Propose"}}),
    );
    press(&mut ui, "Add to draft · Counter");
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads["one"].draft, "Text");
}

#[test]
fn widget_reload_keeps_the_live_frame_until_its_last_edit_arrives() {
    let (mut ui, storage) = session();
    press(&mut ui, "Open widget · Counter");
    finish(&mut ui, LOAD);
    let old = opened(&ui).id;
    packet(&mut ui, json!({"type":"ready"}));
    press(&mut ui, "Reload · Counter");
    assert_eq!(
        opened(&ui).id,
        old,
        "reload dropped the live frame before capturing its edits"
    );
    assert!(ui.take_requests().is_empty());
    let _ = action(&ui, "Reload now · Counter");
    packet(&mut ui, json!({"type":"resize","height":480}));
    assert_eq!(opened(&ui).id, old);
    packet(
        &mut ui,
        json!({"type":"state","state":{"custom":"last edit"}}),
    );
    let mut work = ui.take_requests();
    for key in [LOAD, SAVE] {
        let i = work
            .iter()
            .position(|task| task.key() == Some(key))
            .expect("save and reload");
        assert!(ui.complete(work.remove(i).run().expect("complete task")));
    }
    assert_ne!(opened(&ui).id, old);
    assert_eq!(page(&ui).state.custom, json!("last edit"));
    assert_eq!(storage.saves.lock().expect("saves").len(), 1);
    assert!(!ui.input("reply", Input::Widget(old, "{}".into())));
    packet(&mut ui, json!({"type":"ready"}));
    press(&mut ui, "Reload · Counter");
    packet(
        &mut ui,
        json!({"type":"state","state":{"custom":"last edit"}}),
    );
    finish(&mut ui, LOAD);
    assert_eq!(page(&ui).state.custom, json!("last edit"));
    packet(&mut ui, json!({"type":"ready"}));
    press(&mut ui, "Reload · Counter");
    press(&mut ui, "Reload now · Counter");
    finish(&mut ui, LOAD);
    assert_eq!(page(&ui).state.custom, json!("last edit"));
    packet(&mut ui, json!({"type":"ready"}));
    press(&mut ui, "Reload · Counter");
    let before_reset = opened(&ui).id;
    press(&mut ui, "Reset saved values · Counter");
    finish(&mut ui, LOAD);
    assert_eq!(page(&ui).state, WidgetState::default());
    assert!(!ui.input("reply", Input::Widget(before_reset, "{}".into())));
}

#[test]
fn choice_and_widget_availability_during_the_same_stream() {
    use crate::chat::Event;
    use std::time::Instant;
    for (format, body, streaming, finished) in [
        (
            "Markdown",
            "**Before** 2 failed\n\n**After** All passed",
            None,
            None,
        ),
        (
            "Choice",
            "```bruhs-choice\nTests\n## Before\n2 failed\n## After\nAll passed\n```",
            Some("Tests, After"),
            Some("Tests, After"),
        ),
        (
            "HTML",
            "```bruhs-html Tests\n<details><summary>2 failed</summary>All passed</details>\n```",
            None,
            Some("Open widget · Tests"),
        ),
    ] {
        let mut timings = Vec::new();
        for _ in 0..21 {
            let mut history = History::default();
            history.widget.enabled = true;
            history.begin("Compare".into(), vec![]);
            let start = Instant::now();
            history.apply(Event::Text("The tests improved.".into()));
            assert!(history
                .snapshot(None)
                .text()
                .contains("The tests improved."));
            let first = start.elapsed();
            history.apply(Event::Text(format!("\n\n{body}\n")));
            history.snapshot(None);
            let block = start.elapsed();
            let available = |history: &History| {
                history
                    .actions()
                    .iter()
                    .find(|a| {
                        matches!(
                            a.action,
                            Action::Widget(_)
                                | Action::Meta(crate::snapshot::MetaEvent::Choice(_, _, 1))
                        )
                    })
                    .map(|a| a.name.clone())
            };
            assert_eq!(available(&history).as_deref(), streaming);
            history.apply(Event::Text("\nAll checks passed.".into()));
            history.snapshot(None);
            history.finish(false, None);
            history.snapshot(None);
            timings.push([first, block, start.elapsed()]);
            assert_eq!(available(&history).as_deref(), finished);
        }
        let medians = [0, 1, 2].map(|i| {
            timings.sort_unstable_by_key(|t| t[i]);
            timings[10][i]
        });
        eprintln!("{format} median to first text, closed block and finish {medians:?}");
    }
}
