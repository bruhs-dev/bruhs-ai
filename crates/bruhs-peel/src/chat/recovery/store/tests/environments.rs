use super::*;

#[test]
fn settings_environment_icon_changes_only_the_saved_icon() {
    use crate::dock::settings::environments::EnvironmentHost;
    use bruhs_models::remote_hosts::{RemoteHostCommand, RemoteHostSnapshot};
    struct Local;
    impl EnvironmentHost for Local {
        fn environments(
            &self,
            _: Option<&RemoteHostCommand>,
        ) -> Result<RemoteHostSnapshot, String> {
            Ok(RemoteHostSnapshot::default())
        }
        fn open_forward(&self, _: u16) -> Result<(), String> {
            unreachable!()
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["access_preferences"] = json!({"environment_icon":"server","future":{"kept":true}});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let open = || {
        let sent = Sent::default();
        let mut ui = launch_with(dir.path(), &path, None, &sent, |sidebar| {
            sidebar.dock.environments.host = Some(std::sync::Arc::new(Local));
        })
        .unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-environments", Input::Activate));
        let load = ui
            .take_requests()
            .into_iter()
            .find(|job| job.key() == Some("environment-load"))
            .expect("the environments request");
        assert!(ui.complete(load.run().unwrap()));
        ui
    };
    let icon = "settings-environment-icon";
    let mut ui = open();
    assert_eq!(ui.node(icon).unwrap().control.name(), "Server");
    assert!(ui.input(icon, Input::Activate));
    assert_eq!(ui.take_focus(), Some("environment-icon-choices"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(icon));
    assert!(ui.input(icon, Input::Activate));
    assert!(ui.input("environment-icon-choices", Input::Open(5)));
    assert_eq!(ui.take_focus(), Some(icon));
    assert_eq!(ui.node(icon).unwrap().control.name(), "Cloud / VM");
    for _ in 0..2 {
        let write = ui
            .take_requests()
            .into_iter()
            .find(|job| job.key() == Some("save-live-chat"))
            .expect("the settings write");
        assert!(ui.complete(write.run().unwrap()));
    }
    drop(ui);
    assert!(
        bruhs_models::logic::desktop_store::keys::PEEL_ROOT_WRITES.contains(&"access_preferences"),
        "the shared-store contract omits a key Peel writes"
    );
    data["access_preferences"]["environment_icon"] = json!("cloud");
    assert_eq!(
        read(&path)["access_preferences"],
        data["access_preferences"]
    );
    assert_eq!(open().node(icon).unwrap().control.name(), "Cloud / VM");
    data["access_preferences"] = json!({"environment_icon": 7});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(
        open().node(icon).is_none(),
        "an unreadable icon is not replaced"
    );
}

#[test]
fn settings_sharing_changes_only_the_chosen_records() {
    use crate::dock::settings::environments::{
        linking::tests::{Computers, SECRET},
        tests::Fake,
    };
    const FAVORITES: &str = "environment-share-favorites";
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let open = || {
        let sent = Sent::default();
        let mut ui = launch_with(dir.path(), &path, None, &sent, |sidebar| {
            sidebar.dock.environments.host = Some(std::sync::Arc::new(Fake::default()));
            sidebar.dock.devices = Some(std::sync::Arc::new(Computers::default()));
        })
        .unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-environments", Input::Activate));
        complete(&mut ui, "environment-load");
        ui
    };
    let change = || {
        let mut ui = open();
        assert!(ui.input(FAVORITES, Input::Activate));
        assert!(ui.input("environment-link", Input::Activate));
        assert!(ui.input("environment-link-token", Input::Secret(SECRET.into())));
        assert!(ui.input("environment-link-connect", Input::Activate));
        let mut finished = Vec::new();
        loop {
            let jobs = ui.take_requests();
            if jobs.is_empty() {
                break;
            }
            for job in jobs {
                if let Some(key @ ("environment-link-work" | "save-live-chat")) = job.key() {
                    finished.push(key);
                    assert!(ui.complete(job.run().unwrap()));
                }
            }
        }
        assert!(finished.contains(&"environment-link-work"));
    };
    let start = read(&path);
    let host = json!({"credential": bruhs_models::Uuid::from_u128(1), "name": "Orchard 1"});
    for key in ["environment_sharing", "project_links"] {
        assert!(start.get(key).is_none());
        assert!(
            bruhs_models::logic::desktop_store::keys::PEEL_ROOT_WRITES.contains(&key),
            "the shared-store contract omits {key}"
        );
    }
    change();
    let mut data = read(&path);
    assert_eq!(
        data["environment_sharing"],
        json!({"share_favorite_models": true}),
        "sharing is off until chosen"
    );
    assert_eq!(data["project_links"], json!({"hosts": [host]}));
    assert!(!data.to_string().contains(SECRET), "the token was saved");

    let runs = json!([{"host": "orchard", "run": 7}]);
    data["environment_sharing"]["future"] = json!(1);
    data["project_links"] = json!({"hosts": [], "pending_runs": runs, "future": 2});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    change();
    let after = read(&path);
    assert_eq!(
        after["environment_sharing"],
        json!({"share_favorite_models": false, "future": 1})
    );
    assert_eq!(
        after["project_links"],
        json!({"hosts": [host], "pending_runs": runs, "future": 2})
    );

    data["environment_sharing"] = json!({"share_favorite_models": "yes"});
    data["project_links"] = json!({"hosts": 7});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let ui = open();
    assert!(ui.node(FAVORITES).is_none() && ui.node("environment-link").is_none());
}

#[test]
fn linked_shortcuts_change_only_their_own_record() {
    use crate::dock::{
        keyboard::linked::tests::{Shared, SECRET},
        settings::environments::tests::Fake,
    };
    const KEY: &str = "shortcut_links";
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let open = || {
        let sent = Sent::default();
        let mut ui = launch_with(dir.path(), &path, None, &sent, |sidebar| {
            sidebar.dock.environments.host = Some(std::sync::Arc::new(Fake::default()));
            sidebar.dock.devices = Some(std::sync::Arc::new(Shared::default()));
        })
        .unwrap();
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-environments", Input::Activate));
        complete(&mut ui, "environment-load");
        ui
    };
    let mut data = read(&path);
    assert!(data.get(KEY).is_none(), "nothing is linked at first");
    assert!(bruhs_models::logic::desktop_store::keys::PEEL_ROOT_WRITES.contains(&KEY));
    data[KEY] = json!({"hosts": [], "selected": null, "future": 2});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = open();
    assert!(ui.input("environment-shortcuts-link", Input::Activate));
    assert!(ui.input("environment-link-token", Input::Secret(SECRET.into())));
    assert!(ui.input("environment-link-connect", Input::Activate));
    loop {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            break;
        }
        for job in jobs {
            if let Some("environment-link-work" | "save-live-chat") = job.key() {
                assert!(ui.complete(job.run().unwrap()));
            }
        }
    }
    drop(ui);
    let id = bruhs_models::Uuid::from_u128(1);
    let after = read(&path);
    assert_eq!(
        after[KEY],
        json!({
            "hosts": [{"credential": id, "name": "Orchard 1"}],
            "selected": id,
            "future": 2,
        })
    );
    assert_eq!(after["project_links"], data["project_links"]);
    assert!(!after.to_string().contains(SECRET), "the token was saved");

    data[KEY] = json!({"hosts": 7});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(open().node("environment-shortcuts-link").is_none());
    assert_eq!(read(&path)[KEY], data[KEY]);
}

fn complete(ui: &mut Session<Sidebar>, key: &str) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(key))
        .unwrap_or_else(|| panic!("no {key} request"));
    assert!(ui.complete(job.run().unwrap()));
}
