use super::{model, settle, summary, Host};
use crate::Sidebar;
use peel::{Control, Input, Session};
use std::sync::Arc;

const WORK: &str = "settings-trusted-folders-work";
const LIST: &str = "settings-trusted-folder-list";
const NOTICE: &str = "settings-trusted-folders-notice";

fn trusted(paths: &[&str]) -> Host {
    let host = Host::default();
    host.0.lock().unwrap().trusted_paths = paths.iter().map(|&p| p.into()).collect();
    host
}

fn session(host: &Host) -> Session<Sidebar> {
    let mut model = model("Repo", "/repo", host);
    model.dock.trusted.host = Some(Arc::new(host.clone()));
    let mut ui = Session::new(model, 1280., 760.);
    settle(&mut ui);
    ui
}

fn run_work(ui: &mut Session<Sidebar>) -> usize {
    let mut ran = 0;
    for request in ui.take_requests() {
        if request.key() == Some(WORK) {
            ran += 1;
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    ran
}

fn open(ui: &mut Session<Sidebar>) {
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-trusted-folders", Input::Activate));
}

fn notice(ui: &Session<Sidebar>) -> Option<String> {
    Some(ui.node(NOTICE)?.control.name().to_owned())
}

fn title(ui: &Session<Sidebar>) -> String {
    ui.node("settings-trusted-folders-title")
        .expect("trusted folders title")
        .control
        .name()
        .to_owned()
}

fn refresh_enabled(ui: &Session<Sidebar>) -> bool {
    let node = ui
        .node("settings-refresh-trusted-folders")
        .expect("refresh");
    let Control::Button { enabled, .. } = &node.control else {
        panic!("refresh is a button");
    };
    *enabled
}

fn rows(ui: &Session<Sidebar>) -> Vec<String> {
    let Some(node) = ui.node(LIST) else {
        return Vec::new();
    };
    let Control::List { rows, .. } = &node.control else {
        panic!("trusted folders are a list");
    };
    rows.items()
        .iter()
        .map(|item| item.label.to_string())
        .collect()
}

#[test]
fn trusted_folders_load_when_the_page_opens_and_refresh_waits_for_the_read() {
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    assert_eq!(
        ui.node("dock-title").unwrap().control.name(),
        "Trusted folders"
    );
    assert_eq!(notice(&ui).as_deref(), Some("Loading trusted folders…"));
    assert!(!refresh_enabled(&ui), "Refresh waits for the running read");
    assert!(!ui.input("settings-refresh-trusted-folders", Input::Activate));
    assert_eq!(run_work(&mut ui), 1, "one read while busy");
    assert_eq!(rows(&ui), ["/repo", "/work/site"]);
    assert_eq!(title(&ui), "Trusted folders");
    assert_eq!(notice(&ui), None);
    assert!(refresh_enabled(&ui));
    host.0.lock().unwrap().trusted_paths.pop();
    assert!(ui.input("settings-refresh-trusted-folders", Input::Activate));
    assert_eq!(run_work(&mut ui), 1);
    assert_eq!(rows(&ui), ["/repo"]);
}

#[test]
fn revoking_a_folder_updates_the_list_and_warns_in_its_chat_again() {
    let host = trusted(&["/repo"]);
    let mut ui = session(&host);
    assert!(summary(&ui).is_none(), "a trusted folder has no banner");
    open(&mut ui);
    run_work(&mut ui);
    ui.take_announcements();
    assert!(ui.input(LIST, Input::ContextMenu(0, "revoke-trust")));
    assert_eq!(notice(&ui).as_deref(), Some("Revoking trust…"));
    assert_eq!(run_work(&mut ui), 1);
    assert!(host.0.lock().unwrap().trusted_paths.is_empty());
    assert_eq!(rows(&ui), Vec::<String>::new());
    assert_eq!(
        notice(&ui).as_deref(),
        Some("Trust revoked. No trusted folders.")
    );
    assert_eq!(
        ui.take_announcements(),
        ["Trust revoked. No trusted folders."]
    );
    assert_eq!(settle(&mut ui), 1, "the open chat reads its trust again");
    assert!(ui.dismiss_dialog());
    assert!(summary(&ui).is_some());
    assert_eq!(host.0.lock().unwrap().inspected, ["/repo", "/repo"]);
}

#[test]
fn revoking_another_folder_keeps_the_rest_listed() {
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    assert!(ui.input(LIST, Input::ContextMenu(1, "revoke-trust")));
    run_work(&mut ui);
    assert_eq!(rows(&ui), ["/repo"]);
    assert_eq!(notice(&ui).as_deref(), Some("Trust revoked."));
    settle(&mut ui);
    assert!(ui.dismiss_dialog());
    assert!(
        summary(&ui).is_none(),
        "the chat's own folder stays trusted"
    );
}

#[test]
fn failed_reads_and_revokes_say_so_and_keep_the_list() {
    let host = trusted(&["/repo"]);
    let mut ui = session(&host);
    host.0.lock().unwrap().fail = Some("disk full".into());
    open(&mut ui);
    run_work(&mut ui);
    assert_eq!(
        notice(&ui).as_deref(),
        Some("Could not load trusted folders. Refresh to try again.")
    );
    assert_eq!(title(&ui), "Trusted folders");
    host.0.lock().unwrap().fail = None;
    assert!(ui.input("settings-refresh-trusted-folders", Input::Activate));
    run_work(&mut ui);
    assert_eq!(rows(&ui), ["/repo"]);
    host.0.lock().unwrap().fail = Some("disk full".into());
    assert!(ui.input(LIST, Input::ContextMenu(0, "revoke-trust")));
    run_work(&mut ui);
    assert_eq!(
        notice(&ui).as_deref(),
        Some("Could not revoke trust. Try again.")
    );
    assert_eq!(rows(&ui), ["/repo"]);
    assert_eq!(settle(&mut ui), 0, "a failed revoke changes no chat");
}

#[test]
fn an_empty_list_says_no_trusted_folders() {
    let host = trusted(&[]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    assert_eq!(title(&ui), "No trusted folders");
    assert!(ui.node(LIST).is_none());
}

#[test]
fn without_a_trust_service_settings_offers_no_trusted_folders_page() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 760.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.node("settings-trusted-folders").is_none());
}

#[test]
fn refresh_keeps_the_small_outline_button_style_and_its_name() {
    let host = trusted(&["/repo"]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    let node = ui
        .node("settings-refresh-trusted-folders")
        .expect("refresh");
    let Control::Button { style, .. } = &node.control else {
        panic!("refresh is a button");
    };
    let style = style.as_deref().expect("small button style");
    assert_eq!(
        style.accessibility_label.as_deref(),
        Some("Refresh trusted folders")
    );
    assert!(style.border.is_some(), "the outline ring stays");
    assert!(style.radius > 0, "the small button radius stays");
    assert!(
        style.text != peel::TextStyle::default(),
        "the mono small text stays"
    );
}

#[test]
fn trusted_paths_start_at_the_header_text_and_centre_in_their_row() {
    const ROW_LEADING: f64 = 9.;
    const ROW_PITCH: f64 = 30.;
    const ROW_BAND: f64 = 44.;
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    let title = ui.node("settings-trusted-folders-title").unwrap().bounds;
    let detail = ui.node("settings-trusted-folders-detail").unwrap().bounds;
    let list = ui.node(LIST).unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!("trusted folders are a list");
    };
    let indent = rows.items()[0].indent;
    assert_eq!(list.bounds.x + ROW_LEADING + f64::from(indent), title.x);
    assert_eq!(list.bounds.height, 2. * ROW_PITCH);
    let band = detail.y + detail.height + 12. + 1.;
    assert_eq!(list.bounds.y - band, (ROW_BAND - ROW_PITCH) / 2.);
}
