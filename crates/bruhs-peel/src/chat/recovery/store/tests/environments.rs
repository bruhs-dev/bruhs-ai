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
