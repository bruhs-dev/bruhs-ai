use super::*;
use crate::panel::{Backend, Page, Read, Server, Snapshot};
use peel::{Completion, Control, Input, Session, Shortcut};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Browser(Mutex<Vec<String>>);

impl Backend for Browser {
    fn preview_servers(&self) -> Vec<Server> {
        [
            (0, "invalid"),
            (3000, "example"),
            (5173, "Vite\n"),
            (5173, "duplicate"),
        ]
        .into_iter()
        .map(|(port, command)| Server {
            port,
            command: command.into(),
            pid: 1,
        })
        .collect()
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(url.into());
        if url.ends_with(":3000") {
            return Err("private details".into());
        }
        Ok(())
    }

    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        unreachable!()
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn window() -> (Session<Sidebar>, Arc<Browser>) {
    let service = Arc::new(Browser::default());
    let mut app = Sidebar::fixture();
    app.panel.service = Some(service.clone());
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
    (ui, service)
}

fn choose(ui: &mut Session<Sidebar>, query: &str, focus: Key) {
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some(focus)));
    assert!(ui.input("command-query", Input::Edit(query.into())));
    assert!(ui.input("command-query", Input::Activate));
}

fn ready(ui: &mut Session<Sidebar>) -> Completion<Action> {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    requests.pop().unwrap().run().unwrap()
}

fn results(ui: &Session<Sidebar>) -> &[Item] {
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    rows.items()
}

#[test]
fn palette_preview_toggles_panel_and_cancels_pending_scan() {
    let (mut ui, service) = window();
    choose(&mut ui, "toggle preview", "draft");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    let scan = ready(&mut ui);
    choose(&mut ui, "toggle preview", "preview-url");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("preview-url").is_none());
    assert!(!ui.complete(scan));
    assert!(service.0.lock().unwrap().is_empty());
}

#[test]
fn palette_servers_filter_during_scan_and_require_explicit_keyboard_open() {
    let (mut ui, service) = window();
    choose(&mut ui, "local server", "filter");
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(ui.node("command-empty").is_some());
    assert!(ui.input("command-query", Input::Edit("vitE 517".into())));
    let scan = ready(&mut ui);
    assert!(ui.complete(scan));
    assert_eq!(results(&ui).len(), 1);
    assert_eq!(results(&ui)[0].label.as_ref(), "localhost:5173");
    assert_eq!(results(&ui)[0].detail.as_deref(), Some("Vite"));
    let id = results(&ui)[0].id;
    assert!(ui.input("command-query", Input::Edit("vite 3000".into())));
    assert!(ui.node("command-empty").is_some());
    ui.dispatch(Action::Navigate(Event::Pick(id, false)));
    assert!(ui.input("command-query", Input::Edit(String::new())));
    assert_eq!(results(&ui).len(), 2);
    assert_eq!(results(&ui)[1].id, id);
    assert!(ui.input("command-query", Input::Down));
    assert!(ui.take_requests().is_empty());
    assert!(service.0.lock().unwrap().is_empty());
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.input("command-query", Input::Activate));
    let opened = ready(&mut ui);
    assert!(ui.complete(opened));
    assert_eq!(
        service.0.lock().unwrap().as_slice(),
        ["http://localhost:5173"]
    );
    assert_eq!(ui.take_focus(), Some("filter"));
    assert!(ui.node("command-query").is_none());
    assert!(ui.node("preview-url").is_none());
}

#[test]
fn palette_servers_escape_restores_search_and_discards_stale_scan_and_open() {
    let (mut ui, service) = window();
    choose(&mut ui, "servers", "draft");
    let scan = ready(&mut ui);
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(
        matches!(&ui.node("command-query").unwrap().control, Control::Field { value, .. } if value == "servers")
    );
    assert!(ui.input("command-query", Input::Activate));
    assert!(!ui.complete(scan));
    let fresh = ready(&mut ui);
    assert!(ui.complete(fresh));
    let key = results(&ui)[0].id;
    assert!(ui.input("command-results", Input::Open(key)));
    let failed = ready(&mut ui);
    assert!(ui.input("command-back", Input::Activate));
    assert!(ui.input("command-query", Input::Activate));
    let scan = ready(&mut ui);
    assert!(ui.complete(scan));
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(ui.complete(failed));
    assert!(ui.take_focus().is_none());
    ui.dispatch(Action::Navigate(Event::Pick(key, false)));
    assert!(ui.take_requests().is_empty());
    assert_ne!(results(&ui)[0].id, key);
    assert!(ui.input("command-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        service.0.lock().unwrap().as_slice(),
        ["http://localhost:3000"]
    );
}

#[test]
fn palette_servers_failed_browser_never_retries_automatically() {
    let (mut ui, _) = window();
    choose(&mut ui, "servers", "draft");
    let scan = ready(&mut ui);
    assert!(ui.complete(scan));
    assert!(ui.input("command-query", Input::Activate));
    let failed = ready(&mut ui);
    assert!(ui.complete(failed));
    assert_eq!(
        ui.model()
            .menu
            .as_ref()
            .unwrap()
            .servers
            .as_ref()
            .unwrap()
            .hint(),
        "Could not open your browser."
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("command-query", Input::Cancel));
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn apple_palette_workspace_focus_skips_a_closed_panel_and_reuses_its_selected_field() {
    let (mut ui, service) = window();
    choose(&mut ui, "toggle preview", "draft");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    choose(&mut ui, "Focus next workspace area", "preview-url");
    assert_eq!(ui.take_focus(), Some("filter"));
    choose(&mut ui, "Focus previous workspace area", "filter");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    choose(&mut ui, "toggle preview", "preview-url");
    choose(&mut ui, "Focus previous workspace area", "filter");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(service.0.lock().unwrap().is_empty());
}
