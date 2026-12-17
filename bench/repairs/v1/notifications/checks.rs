use candidate::{
    notifications::NotificationForm, reactive_automations::ReactiveAutomations,
    NotificationSettings, QuietHours,
};

fn form() -> NotificationForm {
    NotificationForm::open(NotificationSettings {
        system_notify: true,
        system_ask: false,
        quiet_hours: Some(QuietHours {
            start: "20:00".into(),
            end: "06:00".into(),
            time_zone: "UTC".into(),
        }),
    })
}

fn refresh(form: NotificationForm) -> Option<NotificationForm> {
    let mut app = ReactiveAutomations {
        notify_form: Some(form),
    };
    app.refresh(Some(&NotificationSettings::default()));
    app.notify_form
}

#[no_mangle]
pub extern "C" fn pending_text() -> bool {
    let mut f = form();
    f.end = "08:45".into();
    f.can_save(false) && refresh(f).is_some_and(|saved| saved.end == "08:45")
}

#[no_mangle]
pub extern "C" fn reverted_toggle() -> bool {
    let mut f = form();
    f.toggle_updates();
    f.toggle_updates();
    !f.can_save(false) && refresh(f).is_none()
}

#[no_mangle]
pub extern "C" fn normalized_changes() -> bool {
    let mut f = form();
    f.start = " 20:00 ".into();
    let mut disabled = NotificationForm::open(NotificationSettings::default());
    disabled.time_zone = "Europe/Paris".into();
    !f.can_save(false) && !disabled.can_save(false) && refresh(f).is_none()
}

#[no_mangle]
pub extern "C" fn busy_guard() -> bool {
    let mut f = form();
    f.system_ask = true;
    f.can_save(false) && !f.can_save(true) && f.settings().system_ask
}

#[no_mangle]
pub extern "C" fn retain_toggle() -> bool {
    let mut f = form();
    f.toggle_updates();
    refresh(f).is_some_and(|saved| !saved.system_notify && saved.can_save(false))
}

#[no_mangle]
pub extern "C" fn refresh_clean() -> bool {
    let f = form();
    let base = f.base.clone();
    let mut app = ReactiveAutomations {
        notify_form: Some(f),
    };
    app.refresh(Some(&base));
    if app.notify_form.is_none() {
        return false;
    }
    app.refresh(None);
    app.notify_form.is_none()
}
