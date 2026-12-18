use super::{
    auto_update_allowed, installed_protocol, service_update, ReactiveAutomations, ServiceUpdate,
};
use crate::theme;
use bruhs_models::api::BackgroundService;
use bruhs_models::crew::{BruhAccess, BruhLook, BruhState, BruhStatus, ServiceNotice};
use bruhs_models::reactive::{OutboxSignal, ReactiveSnapshot};

fn service(installed: bool, protocol: Option<u32>) -> BackgroundService {
    BackgroundService {
        supported: true,
        installed,
        loaded: installed,
        binary: None,
        detail: String::new(),
        serving: false,
        service_pid: None,
        responder_pid: None,
        log_path: None,
        reactive_protocol: protocol,
        debug_build: false,
    }
}

#[test]
fn an_installed_service_that_cannot_say_counts_as_old() {
    assert_eq!(installed_protocol(&service(false, None)), None);
    assert_eq!(installed_protocol(&service(true, None)), Some(0));
    assert_eq!(installed_protocol(&service(true, Some(1))), Some(1));
}

/// An old installed service is reinstalled by the current server; an old
/// answering server only by this bundle's own binary.
#[test]
fn each_older_service_has_its_own_update() {
    assert_eq!(
        service_update(ServiceNotice::InstalledOld, false),
        Some(ServiceUpdate::InstallFromServer)
    );
    assert_eq!(
        service_update(ServiceNotice::ServingOld, true),
        Some(ServiceUpdate::Bundled)
    );
    assert_eq!(service_update(ServiceNotice::ServingOld, false), None);
}

/// A debug server or app never installs itself as the service unasked.
#[test]
fn only_a_release_build_updates_the_service_without_a_click() {
    let from_server = ServiceUpdate::InstallFromServer;
    assert!(auto_update_allowed(from_server, false, true));
    assert!(!auto_update_allowed(from_server, true, false));
    assert!(auto_update_allowed(ServiceUpdate::Bundled, true, false));
    assert!(!auto_update_allowed(ServiceUpdate::Bundled, false, true));
}

#[gpui::test]
fn live_frames_and_snapshots_keep_the_crew_current(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let (panel, cx) = cx.add_window_view(|_, cx| ReactiveAutomations::new(cx));
    let ann = BruhState {
        agent_id: "ann".into(),
        name: "Ann".into(),
        look: BruhLook::default(),
        access: BruhAccess::default(),
        effort: None,
        status: BruhStatus::Working,
        next_wake_ms: None,
        unread: 2,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    };
    panel.update(cx, |panel, cx| {
        assert_eq!(panel.crew_protocol(), None);
        assert!(!panel.crew_ready(), "unknown is not ready");
        assert_eq!(panel.crew_notice(), None, "no notice before the protocol");
        panel.apply_crew_signal(
            OutboxSignal {
                bruhs: vec![ann.clone()],
                protocol: 1,
                ..OutboxSignal::default()
            },
            cx,
        );
        assert_eq!(panel.crew(), std::slice::from_ref(&ann));
        assert!(panel.crew_ready());
        // Protocol 1 keeps the crew commands but has no rooms.
        assert!(!panel.rooms_ready());
        assert_eq!(
            panel.rooms_reason(),
            Some(ServiceNotice::ServingOld.message())
        );
        // An older service's snapshot has no crew and protocol 0.
        panel.set_snapshot(ReactiveSnapshot::default(), cx);
        assert!(panel.crew().is_empty());
        assert_eq!(panel.crew_protocol(), Some(0));
        assert_eq!(panel.crew_notice(), Some(ServiceNotice::ServingOld));
        assert!(!panel.crew_ready());
    });
}
