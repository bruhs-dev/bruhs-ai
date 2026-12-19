use super::{App, Context, Session};

const RECORDED: usize = 32;

/// A notice for someone who is not looking at the window: a banner in the
/// system notification center, the system alert sound, or both. macOS and
/// iOS post through `UNUserNotificationCenter`, Windows through a
/// notification area icon (a toast on Windows 10 and later), and Linux
/// through `org.freedesktop.Notifications` on the session bus. Each host
/// reports a click on the banner through [`Session::activate_alert`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// Ask the system notification center for a banner.
    pub banner: bool,
    /// Play the system alert sound with the banner, or alone.
    pub sound: bool,
    /// An app-chosen value the host hands back to [`App::alert_activated`]
    /// when the user clicks the delivered banner.
    pub target: Option<String>,
}

/// What a host did with an [`Alert`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// The notification center accepted the request. The system still
    /// holds it back until the user allows notifications for the app.
    Banner,
    /// Only the alert sound played, or the host asked the system for it.
    /// Banners need a bundled app with a bundle identifier on Apple
    /// platforms, so unbundled builds fall back to sound. macOS plays
    /// `NSBeep`; iOS, which has no public alert-sound call, asks the
    /// notification center for a sound with no banner; Windows plays
    /// `MessageBeep` and Linux the display bell.
    Sound,
    /// The host cannot deliver this alert.
    Unsupported,
}

type Sink = Box<dyn Fn(&Alert) -> Delivery>;
type Announcer = Box<dyn Fn(&str)>;

#[derive(Default)]
pub(super) struct Alerts {
    sink: Option<Sink>,
    announcer: Option<Announcer>,
    alerts: Vec<Alert>,
    announcements: Vec<String>,
}

fn record<T>(list: &mut Vec<T>, value: T) {
    if list.len() == RECORDED {
        list.remove(0);
    }
    list.push(value);
}

impl<A> Context<A> {
    /// Deliver an alert outside the window. Hosts without a notification
    /// service report [`Delivery::Unsupported`]. A headless session records
    /// the alert for [`Session::take_alerts`] and delivers nothing.
    pub fn post_alert(&mut self, alert: Alert) -> Delivery {
        if !alert.banner && !alert.sound {
            return Delivery::Unsupported;
        }
        let alerts = &mut self.alerts;
        if let Some(sink) = &alerts.sink {
            return sink(&alert);
        }
        record(&mut alerts.alerts, alert);
        Delivery::Unsupported
    }

    /// Ask the screen reader to speak a short status that appeared inside
    /// the window. Headless sessions record it for [`Session::take_announcements`].
    pub fn announce(&mut self, text: &str) {
        let alerts = &mut self.alerts;
        if let Some(speak) = &alerts.announcer {
            speak(text);
        } else if !text.is_empty() {
            record(&mut alerts.announcements, text.to_owned());
        }
    }
}

impl<M: App> Session<M> {
    /// Install the host's notification service.
    pub fn set_alert_sink(&mut self, post: impl Fn(&Alert) -> Delivery + 'static) {
        self.context.alerts.sink = Some(Box::new(post));
    }

    /// Install the host's screen reader announcements.
    pub fn set_announcer(&mut self, speak: impl Fn(&str) + 'static) {
        self.context.alerts.announcer = Some(Box::new(speak));
    }

    /// Report that the user clicked a delivered banner. Hosts call this
    /// with the alert's [`Alert::target`]; tests call it to simulate the
    /// click. Returns false when the app ignores the target.
    pub fn activate_alert(&mut self, target: &str) -> bool {
        let Some(action) = self.model.alert_activated(target) else {
            return false;
        };
        self.dispatch(action);
        true
    }

    /// Alerts a headless session recorded, oldest first.
    pub fn take_alerts(&mut self) -> Vec<Alert> {
        std::mem::take(&mut self.context.alerts.alerts)
    }

    /// Announcements a headless session recorded, oldest first.
    pub fn take_announcements(&mut self) -> Vec<String> {
        std::mem::take(&mut self.context.alerts.announcements)
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    struct Ping;
    impl App for Ping {
        type Action = bool;
        fn view(&self) -> View<bool> {
            column([
                button("ping", "Ping", true),
                button("quiet", "Quiet", false),
            ])
        }
        fn update(&mut self, banner: bool, cx: &mut Context<bool>) {
            let delivery = cx.post_alert(Alert {
                title: "Done".into(),
                body: "Thread".into(),
                banner,
                sound: false,
                target: Some("thread".into()),
            });
            assert_eq!(delivery, Delivery::Unsupported);
            cx.announce("Done: Thread");
        }
    }

    #[test]
    fn headless_sessions_record_alerts_and_skip_empty_ones() {
        let mut ui = Session::new(Ping, 200., 100.);
        assert!(ui.input("ping", Input::Activate));
        assert!(ui.input("quiet", Input::Activate));
        let alerts = ui.take_alerts();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].title, "Done");
        assert_eq!(ui.take_announcements(), ["Done: Thread"; 2]);
        for _ in 0..40 {
            assert!(ui.input("ping", Input::Activate));
        }
        assert_eq!(ui.take_alerts().len(), super::RECORDED);
    }

    struct Opener(Vec<String>);
    impl App for Opener {
        type Action = String;
        fn view(&self) -> View<String> {
            column([label("opened", self.0.join(","))])
        }
        fn update(&mut self, target: String, cx: &mut Context<String>) {
            self.0.push(target);
            cx.focus("opened");
        }
        fn alert_activated(&self, target: &str) -> Option<String> {
            target.starts_with("thread-").then(|| target.to_owned())
        }
    }

    #[test]
    fn activating_a_banner_dispatches_the_apps_action_for_its_target() {
        let mut ui = Session::new(Opener(Vec::new()), 200., 100.);
        assert!(!ui.activate_alert("unknown"));
        assert!(ui.model().0.is_empty());
        assert!(ui.activate_alert("thread-2"));
        assert_eq!(ui.model().0, ["thread-2"]);
        assert_eq!(ui.node("opened").unwrap().control.name(), "thread-2");
        assert_eq!(ui.take_focus(), Some("opened"));
        let mut plain = Session::new(Ping, 200., 100.);
        assert!(!plain.activate_alert("thread-2"));
    }

    #[test]
    fn an_installed_sink_receives_alerts_instead_of_the_record() {
        use std::{cell::RefCell, rc::Rc};
        let seen = Rc::new(RefCell::new(Vec::new()));
        let mut ui = Session::new(Ping, 200., 100.);
        let log = seen.clone();
        ui.set_alert_sink(move |alert| {
            log.borrow_mut().push(alert.clone());
            Delivery::Unsupported
        });
        ui.set_announcer(|_| {});
        assert!(ui.input("ping", Input::Activate));
        assert_eq!(seen.borrow().len(), 1);
        assert!(ui.take_alerts().is_empty());
        assert!(ui.take_announcements().is_empty());
    }
}
