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
