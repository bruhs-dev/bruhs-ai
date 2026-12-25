use super::*;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Fake {
    snapshot: Mutex<Snapshot>,
    writes: Mutex<Vec<String>>,
    access: Option<Result<(), String>>,
}
impl EnvironmentHost for Fake {
    fn environments(&self, command: Option<&Command>) -> Result<Snapshot, String> {
        let mut s = self.snapshot.lock().expect("environment fixture");
        if let Some(command) = command {
            let operation = match command {
                Command::Save { profile } => {
                    s.hosts.retain(|h| h.profile.id != profile.id);
                    s.hosts.push(Host {
                        profile: profile.clone(),
                        state: Status::Disconnected,
                        updated_at_ms: 0,
                        connection_id: None,
                        error: None,
                        local_url: String::new(),
                        forwarding_socket: None,
                    });
                    "save"
                }
                Command::Connect { id } | Command::Disconnect { id } => {
                    let h = s
                        .hosts
                        .iter_mut()
                        .find(|h| h.profile.id == *id)
                        .expect("selected environment");
                    if matches!(command, Command::Connect { .. }) {
                        h.state = Status::Connected;
                        "connect"
                    } else {
                        h.state = Status::Disconnected;
                        "disconnect"
                    }
                }
                Command::Delete { id } => {
                    s.hosts.retain(|h| h.profile.id != *id);
                    "delete"
                }
            };
            self.writes
                .lock()
                .expect("environment fixture")
                .push(operation.into());
        }
        Ok(s.clone())
    }
    fn manages_access(&self) -> bool {
        self.access.is_some()
    }
    fn open_access(&self) -> Result<(), String> {
        self.access.clone().expect("access is offered")
    }
    fn open_forward(&self, port: u16) -> Result<(), String> {
        assert_eq!(port, 45001);
        self.writes
            .lock()
            .expect("environment fixture")
            .push("open".into());
        Ok(())
    }
}

pub(super) fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
pub(super) fn finish(ui: &mut Session<Sidebar>) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|q| q.key() == Some(LOAD))
        .expect("owner request");
    assert!(ui.complete(request.run().expect("environment response")));
}
fn open(width: f64) -> (Session<Sidebar>, Arc<Fake>) {
    open_with(width, Fake::default())
}
fn open_with(width: f64, fake: Fake) -> (Session<Sidebar>, Arc<Fake>) {
    let fake = Arc::new(fake);
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.environments.host = Some(fake.clone());
    let mut ui = Session::new(sidebar, width, 570.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    if ui.node("settings-environments").is_some() {
        press(&mut ui, "settings-environments");
    } else {
        ui.dispatch(edit(Edit::Find));
        assert!(ui.input(SEARCH, Input::Edit("Environments".into())));
        press(&mut ui, SEARCH);
    }
    finish(&mut ui);
    (ui, fake)
}
fn add(ui: &mut Session<Sidebar>, name: &str) {
    press(ui, "environment-add");
    assert!(ui.input("environment-name", Input::Edit(name.into())));
    assert!(ui.input("environment-host", Input::Edit("me@orchard".into())));
    press(ui, "environment-save");
    finish(ui);
}

#[test]
fn settings_environments_validate_edit_connect_and_cancel_deletion() {
    for width in [1100., 650.] {
        let (mut ui, host) = open(width);
        add(&mut ui, "Orchard");
        press(&mut ui, "environment-edit");
        for (key, bad, good) in [
            ("environment-host", "-o", "me@tree"),
            ("environment-local", "22", "45001"),
            ("environment-timeout", "0", "15"),
        ] {
            assert!(ui.input(key, Input::Edit(bad.into())));
            press(&mut ui, "environment-save");
            assert!(ui.node("environment-editor-error").is_some());
            assert_eq!(ui.take_focus(), Some(key));
            assert!(ui.input(key, Input::Edit(good.into())));
        }
        press(&mut ui, "environment-save");
        finish(&mut ui);
        assert_eq!(
            host.snapshot.lock().expect("environment fixture").hosts[0]
                .profile
                .host,
            "me@tree"
        );
        press(&mut ui, "environment-connect");
        finish(&mut ui);
        assert!(ui.node("environment-edit").is_none());
        assert!(ui.node("environment-remove").is_none());
        press(&mut ui, "environment-open");
        finish(&mut ui);
        press(&mut ui, "environment-disconnect");
        finish(&mut ui);
        press(&mut ui, "environment-remove");
        assert_eq!(ui.take_focus(), Some("environment-keep"));
        press(&mut ui, "environment-keep");
        press(&mut ui, "environment-remove");
        press(&mut ui, "environment-confirm");
        finish(&mut ui);
        assert!(ui.node("environment-title").is_some() && ui.node(LIST).is_none());
        assert_eq!(
            *host.writes.lock().expect("environment fixture"),
            ["save", "save", "connect", "open", "disconnect", "delete"]
        );
    }
}

#[test]
fn settings_environments_pin_selection_reject_changed_host_and_recover_after_disconnect() {
    let (mut ui, host) = open(1100.);
    add(&mut ui, "First");
    add(&mut ui, "Second");
    let Control::List { rows, .. } = &ui.node(LIST).expect("selected environment").control else {
        panic!()
    };
    let first = rows.items()[0].id;
    assert!(ui.input(LIST, Input::Open(first)));
    host.snapshot
        .lock()
        .expect("environment fixture")
        .hosts
        .reverse();
    press(&mut ui, REFRESH);
    finish(&mut ui);
    assert_eq!(
        ui.node(LIST).expect("selected environment").selected,
        Some(first)
    );
    press(&mut ui, "environment-remove");
    host.snapshot.lock().expect("environment fixture").hosts[1]
        .profile
        .host = "changed".into();
    press(&mut ui, "environment-confirm");
    finish(&mut ui);
    assert!(ui.node("environment-delete-error").is_some());
    assert_eq!(
        *host.writes.lock().expect("environment fixture"),
        ["save", "save"]
    );
    press(&mut ui, "environment-keep");
    finish(&mut ui);
    host.snapshot.lock().expect("environment fixture").error = Some("Not connected".into());
    press(&mut ui, REFRESH);
    finish(&mut ui);
    assert!(ui.node("environment-connect").is_none());
    host.snapshot.lock().expect("environment fixture").error = None;
    press(&mut ui, REFRESH);
    finish(&mut ui);
    assert!(ui.node("environment-connect").is_some());
}

#[test]
fn settings_environments_ignore_late_loads_and_recheck_on_reopen() {
    let (mut ui, _) = open(1100.);
    press(&mut ui, REFRESH);
    press(&mut ui, "settings-close");
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, "settings-environments");
    finish(&mut ui);
    assert!(ui.node("environment-add").is_none());
    finish(&mut ui);
    assert!(ui.node("environment-add").is_some());
}

#[test]
fn settings_environments_keep_buttons_beside_their_titles_or_below_when_narrow() {
    for (width, beside) in [(1100., true), (650., false)] {
        let (ui, _) = open(width);
        for (title, button) in [
            ("environment-local-title-row", "environment-sharing"),
            ("environment-title", "environment-add"),
        ] {
            let Some(control) = ui.node(button).map(|node| node.bounds) else {
                assert_eq!(button, "environment-sharing");
                continue;
            };
            let title = ui.node(title).unwrap().bounds;
            assert_eq!(control.y < title.y + title.height, beside, "{button}");
            assert!(control.width < 180., "{button} is stretched");
            assert!(control.x + control.width <= width);
        }
    }
}

#[test]
fn settings_environments_offer_manage_access_only_when_this_app_can_open_it() {
    let (ui, _) = open(1100.);
    assert!(ui.node("manage-environment-access").is_none());
    assert!(ui.node("environment-sharing-title").is_none());
    for (result, error) in [
        (Ok(()), None),
        (
            Err("Access is unavailable.".to_owned()),
            Some("Access is unavailable."),
        ),
    ] {
        let fake = Fake {
            access: Some(result),
            ..Default::default()
        };
        let (mut ui, _) = open_with(1100., fake);
        assert!(ui.node("environment-sharing-detail").is_some());
        let peel::Control::Button {
            style: Some(style), ..
        } = &ui.node("manage-environment-access").unwrap().control
        else {
            panic!("manage access is a styled button")
        };
        assert!(style.leading && style.svg.is_none() && style.accessory.is_some());
        press(&mut ui, "manage-environment-access");
        let request = ui
            .take_requests()
            .into_iter()
            .find(|job| job.key() == Some(ACCESS))
            .expect("the access request");
        assert!(ui.complete(request.run().expect("an access response")));
        assert_eq!(
            ui.node("environment-access-error")
                .map(|node| node.control.name()),
            error
        );
    }
}

#[test]
fn settings_environments_size_heading_buttons_like_the_desktop() {
    use bruhs_ui::controls::Controls;
    for width in [1100., 650.] {
        let fake = Fake {
            access: Some(Ok(())),
            ..Default::default()
        };
        let (ui, _) = open_with(width, fake);
        for (key, title) in [
            ("environment-add", "Add SSH remote"),
            ("manage-environment-access", "Manage access"),
        ] {
            let node = ui.node(key).expect(key);
            let Control::Button {
                style: Some(style), ..
            } = &node.control
            else {
                panic!("{key} is a styled button")
            };
            let text = f64::from(Controls::small_width(title, false));
            assert_eq!(node.control.name(), title);
            assert_eq!(node.bounds.width, text + 20., "heading button width: {key}");
            assert_eq!(node.bounds.height, 28., "{key}");
            assert!(node.bounds.x + node.bounds.width <= width, "{key}");
            match style.accessory {
                Some((_, size)) => assert_eq!(size, 12, "{key}"),
                None => assert_eq!(style.svg_size, Some(14), "{key}"),
            }
        }
    }
}

#[test]
fn settings_sharing_heading_starts_on_the_same_pixel_as_the_desktop() {
    for width in [1100., 650.] {
        let fake = Fake {
            access: Some(Ok(())),
            ..Default::default()
        };
        let (ui, _) = open_with(width, fake);
        let heading = ui.node("environment-sharing-title").unwrap().bounds;
        let button = ui.node("manage-environment-access").unwrap().bounds;
        assert_eq!(heading.y - button.y, 4., "Sharing is low at {width}");
    }
}
