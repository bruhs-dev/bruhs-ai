use super::{
    service_action, settings_from_form, BackgroundService, BackgroundServiceAction,
    ReactiveAutomations,
};
use crate::theme;
use bruhs_models::reactive::{NotificationSettings, QuietHours, ReactiveSnapshot};
use gpui::AppContext as _;

/// PM-48: the web's order (Refresh under the introduction, Updates,
/// Weekly engineering reports, then New automation and the empty line)
/// and Notifications beside Background service from the `lg`
/// breakpoint, stacked below it.
#[gpui::test]
fn agent_workflows_follow_the_web_order(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, _, cx| {
        panel.service.status = Some(BackgroundService {
            supported: true,
            detail: "Automations stop when this server stops.".into(),
            ..BackgroundService::default()
        });
        panel.show_snapshot_for_test(ReactiveSnapshot::default(), cx);
    });
    cx.run_until_parked();
    let bounds = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    };
    let introduction = bounds(cx, "reactive-introduction");
    let refresh = bounds(cx, "reactive-Refresh");
    let updates = bounds(cx, "reactive-updates");
    let weekly = bounds(cx, "reactive-New report preset");
    let new_automation = bounds(cx, "reactive-New automation");
    assert!(
        refresh.top() > introduction.bottom(),
        "Refresh under the introduction"
    );
    assert!(refresh.left() <= introduction.left() + gpui::px(1.0));
    assert!(refresh.bottom() < updates.top(), "then Updates");
    assert!(updates.bottom() < weekly.top(), "then the weekly reports");
    assert!(
        weekly.bottom() < new_automation.top(),
        "then New automation"
    );
    let notifications = bounds(cx, "reactive-notifications");
    let service = bounds(cx, "reactive-background-service");
    assert!(notifications.top() > new_automation.bottom());
    assert_eq!(notifications.top(), service.top(), "side by side");
    assert!(notifications.right() < service.left());
    assert_eq!(notifications.size.width, service.size.width);

    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    cx.run_until_parked();
    let notifications = bounds(cx, "reactive-notifications");
    let service = bounds(cx, "reactive-background-service");
    assert!(
        service.top() > notifications.bottom(),
        "stacked below the web's lg breakpoint"
    );
}

#[test]
fn notification_form_saves_quiet_hours_only_when_enabled() {
    assert_eq!(
        settings_from_form(true, false, false, "22:00", "07:00", "UTC"),
        NotificationSettings {
            system_notify: true,
            system_ask: false,
            quiet_hours: None,
        }
    );
    assert_eq!(
        settings_from_form(false, true, true, " 22:00", "07:30 ", " Europe/Paris "),
        NotificationSettings {
            system_notify: false,
            system_ask: true,
            quiet_hours: Some(QuietHours {
                start: "22:00".into(),
                end: "07:30".into(),
                time_zone: "Europe/Paris".into(),
            }),
        }
    );
}

#[test]
fn service_button_follows_install_state_and_hides_when_unsupported() {
    let mut status = BackgroundService {
        supported: false,
        detail: "Unavailable on this platform.".into(),
        ..BackgroundService::default()
    };
    assert_eq!(service_action(&status), None);
    status.supported = true;
    assert_eq!(
        service_action(&status),
        Some((
            BackgroundServiceAction::Install,
            "Keep agents running after quit"
        ))
    );
    status.installed = true;
    assert_eq!(
        service_action(&status),
        Some((
            BackgroundServiceAction::Uninstall,
            "Stop running after quit"
        ))
    );
}
