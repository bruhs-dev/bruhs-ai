use super::{model, settle, summary, Host};
use crate::dock::settings::trusted::{path_key, revoke_key};
use crate::Sidebar;
use peel::{Control, Input, Session};
use std::sync::Arc;

const WORK: &str = "settings-trusted-folders-work";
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
    assert!(ui.input("settings-sharing", Input::Activate));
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
    (0..)
        .map_while(|n| ui.node(path_key(n)))
        .map(|node| node.control.name().to_owned())
        .collect()
}

fn revoke(ui: &mut Session<Sidebar>, n: usize) -> bool {
    ui.input(revoke_key(n), Input::Activate)
}

#[test]
fn trusted_folders_load_when_the_page_opens_and_refresh_waits_for_the_read() {
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    assert_eq!(
        ui.node("dock-title").unwrap().control.name(),
        "Sharing & access"
    );
    assert_eq!(
        ui.node("settings-folder-permissions")
            .unwrap()
            .control
            .name(),
        "Folder permissions"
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
    assert!(revoke(&mut ui, 0));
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
    assert!(revoke(&mut ui, 1));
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
    assert!(revoke(&mut ui, 0));
    run_work(&mut ui);
    assert_eq!(
        notice(&ui).as_deref(),
        Some("Could not revoke trust. Try again.")
    );
    assert_eq!(rows(&ui), ["/repo"]);
    assert_eq!(settle(&mut ui), 0, "a failed revoke changes no chat");
}

#[test]
fn a_long_folder_list_scrolls_without_phone_sharing() {
    let paths: Vec<String> = (0..30).map(|n| format!("/work/project-{n}")).collect();
    let host = trusted(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let mut model = model("Repo", "/repo", &host);
    model.dock.trusted.host = Some(Arc::new(host));
    let mut ui = Session::with_scroll_areas(model, 1280., 760.);
    settle(&mut ui);
    assert!(!ui.model().dock.phone.available);
    open(&mut ui);
    run_work(&mut ui);
    assert_eq!(rows(&ui).len(), 30);
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "settings-sharing-scroll")
        .expect("the folder card scrolls");
    assert_eq!(area.label, "Sharing & access");
    assert!(area.content_height > area.viewport.height);
    let last = ui.node(revoke_key(29)).expect("the last folder is drawn");
    assert_eq!(last.scroll, Some("settings-sharing-scroll"));
}

#[test]
fn an_empty_list_says_no_trusted_folders() {
    let host = trusted(&[]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    assert_eq!(title(&ui), "No trusted folders");
    assert!(ui.node(path_key(0)).is_none());
    assert!(ui.node(revoke_key(0)).is_none());
}

#[test]
fn without_a_trust_service_or_phone_settings_offers_no_sharing_page() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 760.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.node("settings-sharing").is_none());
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
fn trusted_paths_start_at_the_header_text_and_each_has_a_named_revoke_button() {
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    let title = ui.node("settings-trusted-folders-title").unwrap().bounds;
    let first = ui.node(path_key(0)).unwrap().bounds;
    let second = ui.node(path_key(1)).unwrap().bounds;
    assert_eq!(first.x, title.x);
    assert!(second.y > first.y + first.height);
    for (n, path) in ["/repo", "/work/site"].into_iter().enumerate() {
        let node = ui.node(revoke_key(n)).unwrap();
        assert_eq!(node.control.name(), "Revoke trust");
        assert_eq!(
            node.control.accessibility_label(),
            Some(format!("Revoke trust for {path}").as_str())
        );
    }
    assert!(!ui.input("settings-trusted-folders", Input::Activate));
}

#[test]
fn a_revoke_keeps_keyboard_focus_on_the_card_and_busy_rows_wait() {
    let host = trusted(&["/repo", "/work/site"]);
    let mut ui = session(&host);
    open(&mut ui);
    run_work(&mut ui);
    assert!(revoke(&mut ui, 1));
    let Control::Button { enabled, .. } = &ui.node(revoke_key(0)).unwrap().control else {
        panic!("revoke is a button");
    };
    assert!(!enabled, "rows wait while a revoke runs");
    assert!(!revoke(&mut ui, 0));
    run_work(&mut ui);
    assert_eq!(rows(&ui), ["/repo"]);
    assert_eq!(ui.take_focus(), Some("settings-refresh-trusted-folders"));
}

#[test]
fn search_finds_trusted_folders_under_sharing_and_access() {
    let host = trusted(&["/repo"]);
    let mut ui = session(&host);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-search", Input::Edit("trusted folders".into())));
    let Control::List { rows: hits, .. } = &ui.node("settings-results").unwrap().control else {
        panic!("results are a list");
    };
    let hit = hits
        .items()
        .iter()
        .find(|item| item.label.as_ref() == "Trusted folders")
        .expect("a trusted folders result")
        .id;
    assert!(ui.input("settings-results", Input::Open(hit)));
    assert_eq!(
        ui.node("dock-title").unwrap().control.name(),
        "Sharing & access"
    );
    assert_eq!(run_work(&mut ui), 1);
    assert_eq!(rows(&ui), ["/repo"]);
}

#[test]
fn phone_access_and_folder_permissions_share_one_page_in_gpui_order() {
    let host = trusted(&["/repo"]);
    let mut model = model("Repo", "/repo", &host);
    model.dock.trusted.host = Some(Arc::new(host));
    model.dock.phone = crate::phone::Status {
        available: true,
        ..Default::default()
    };
    let mut ui = Session::new(model, 1280., 760.);
    settle(&mut ui);
    open(&mut ui);
    run_work(&mut ui);
    let start = ui.node("sharing-start").expect("phone access").bounds;
    let card = ui.node("settings-folder-permissions").unwrap().bounds;
    assert!(card.y > start.y + start.height, "{start:?} {card:?}");
    assert_eq!(rows(&ui), ["/repo"]);
}
