use crate::{Alert, Delivery};
use gtk::{gdk, gio, glib, prelude::*};
use std::{cell::RefCell, collections::HashMap};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

thread_local! {
    static BUS: RefCell<Option<gio::DBusConnection>> = const { RefCell::new(None) };
    static TARGETS: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
}

fn subscribe(bus: &gio::DBusConnection, signal: &str, handle: impl Fn(&glib::Variant) + 'static) {
    bus.signal_subscribe(
        None,
        Some(NAME),
        Some(signal),
        Some(PATH),
        None,
        gio::DBusSignalFlags::NONE,
        move |_, _, _, _, _, args| handle(args),
    );
}

pub(super) fn listen(activate: impl Fn(String) + 'static) {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return;
    };
    subscribe(&bus, "ActionInvoked", move |args| {
        let Some((id, action)) = args.get::<(u32, String)>() else {
            return;
        };
        let target = TARGETS.with_borrow_mut(|targets| targets.remove(&id));
        if let Some(target) = target.filter(|_| action == "default") {
            activate(target);
        }
    });
    subscribe(&bus, "NotificationClosed", |args| {
        if let Some((id, _)) = args.get::<(u32, u32)>() {
            TARGETS.with_borrow_mut(|targets| targets.remove(&id));
        }
    });
    BUS.replace(Some(bus));
}

fn beep(alert: &Alert) -> bool {
    let display = gdk::Display::default().filter(|_| alert.sound);
    if let Some(display) = &display {
        display.beep();
    }
    display.is_some()
}

pub(super) fn post(app: &str, alert: &Alert) -> Delivery {
    let bus = BUS.with_borrow(Clone::clone).filter(|_| alert.banner);
    let sounded = beep(alert);
    let Some(bus) = bus else {
        return if sounded {
            Delivery::Sound
        } else {
            Delivery::Unsupported
        };
    };
    let hints = HashMap::from([("suppress-sound".to_owned(), true.to_variant())]);
    let args = (
        app,
        0u32,
        "",
        alert.title.as_str(),
        alert.body.as_str(),
        vec!["default", "Open"],
        hints,
        -1i32,
    )
        .to_variant();
    let target = alert.target.clone();
    bus.call(
        Some(NAME),
        PATH,
        NAME,
        "Notify",
        Some(&args),
        glib::VariantTy::new("(u)").ok(),
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        move |reply| {
            let id = reply.ok().and_then(|reply| reply.get::<(u32,)>());
            if let (Some((id,)), Some(target)) = (id, target) {
                TARGETS.with_borrow_mut(|targets| targets.insert(id, target));
            }
        },
    );
    Delivery::Banner
}
