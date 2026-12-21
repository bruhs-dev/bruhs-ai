use super::*;
use crate::AutomationHost;
use bruhs_models::reactive::{
    parse_hhmm, NotificationSettings as Preferences, QuietHours, NOTIFICATIONS_NOTE,
};
#[cfg(test)]
mod tests;
mod view;

const REQUEST: Key = "settings-agent-notifications-request";
const STATUS: Key = "settings-agent-notifications-status";
const RETRY: Key = "settings-agent-notifications-retry";
const SAVE: Key = "settings-agent-notifications-save";
const RESET: Key = "settings-agent-notifications-discard";
const UPDATES: Key = "settings-agent-notifications-updates";
const QUESTIONS: Key = "settings-agent-notifications-questions";
const QUIET: Key = "settings-agent-notifications-quiet-hours";
const START: Key = "settings-agent-notifications-start";
const END: Key = "settings-agent-notifications-end";
const ZONE: Key = "settings-agent-notifications-zone";
const SHORTCUT: Key = "automation-notifications";
const OFFLINE: &str = "Connect the local automation server to manage agent notifications.";
const FAILED: &str =
    "Couldn’t confirm the change. Check the time zone and local service, then try again.";
const CHANGED: &str =
    "Quiet hours changed elsewhere. Discard your edits to load the current settings.";
type Outcome = Result<(Preferences, String), &'static str>;
#[derive(Clone)]
pub(crate) enum Event {
    Open,
    Retry,
    Discard,
    Toggle(Key),
    Text(Key, String),
    Save,
    Done(u64, Arc<Outcome>),
}
fn dispatch(event: Event) -> Action {
    change(Change::Agents(event))
}

struct Form {
    base: Preferences,
    updates: bool,
    questions: bool,
    quiet: bool,
    hours: QuietHours,
}
impl Form {
    fn new(base: Preferences, zone: String) -> Self {
        Self {
            updates: base.system_notify,
            questions: base.system_ask,
            quiet: base.quiet_hours.is_some(),
            hours: base.quiet_hours.clone().unwrap_or_else(|| QuietHours {
                start: "22:00".into(),
                end: "07:00".into(),
                time_zone: zone,
            }),
            base,
        }
    }
    fn value(&self) -> Preferences {
        Preferences {
            system_notify: self.updates,
            system_ask: self.questions,
            quiet_hours: self.quiet.then(|| QuietHours {
                start: self.hours.start.trim().into(),
                end: self.hours.end.trim().into(),
                time_zone: self.hours.time_zone.trim().into(),
            }),
        }
    }
    fn dirty(&self) -> bool {
        self.value() != self.base
    }
    fn validate(&self) -> Result<(), (Key, &'static str)> {
        if self.quiet {
            for (key, value) in [(START, &self.hours.start), (END, &self.hours.end)] {
                if parse_hhmm(value.trim()).is_none() {
                    return Err((key, "Use 24-hour times in HH:MM format."));
                }
            }
            if self.hours.time_zone.trim().is_empty() {
                return Err((ZONE, "Enter a time zone, such as America/Chicago."));
            }
        }
        Ok(())
    }
}
fn merge(
    base: &Preferences,
    mut desired: Preferences,
    fresh: &Preferences,
) -> Result<Preferences, &'static str> {
    if desired.system_notify == base.system_notify {
        desired.system_notify = fresh.system_notify;
    }
    if desired.system_ask == base.system_ask {
        desired.system_ask = fresh.system_ask;
    }
    if desired.quiet_hours == base.quiet_hours {
        desired.quiet_hours.clone_from(&fresh.quiet_hours);
    } else if fresh.quiet_hours != base.quiet_hours && fresh.quiet_hours != desired.quiet_hours {
        return Err(CHANGED);
    }
    Ok(desired)
}

fn request(host: &dyn AutomationHost, edit: Option<(Preferences, Preferences)>) -> Outcome {
    let mut current = host.notification_preferences(None).map_err(|_| OFFLINE)?;
    if let Some((base, desired)) = edit {
        let desired = merge(&base, desired, &current)?;
        if current != desired {
            current = host
                .notification_preferences(Some(desired.clone()))
                .map_err(|_| FAILED)?;
            if current != desired {
                return Err(FAILED);
            }
        }
    }
    Ok((current, host.notification_zone()))
}

#[derive(Default)]
pub(crate) struct State {
    form: Option<Box<Form>>,
    revision: u64,
    busy: bool,
    saving: bool,
    message: Option<&'static str>,
}
impl State {
    fn submit(
        &mut self,
        host: Arc<dyn AutomationHost>,
        edit: Option<(Preferences, Preferences)>,
        cx: &mut Context<Action>,
    ) {
        if self.busy {
            return;
        }
        self.revision += 1;
        let id = self.revision;
        self.saving = edit.is_some();
        self.busy = cx.submit(REQUEST, move || {
            dispatch(Event::Done(id, Arc::new(request(&*host, edit))))
        });
        self.message = None;
    }
    fn load(&mut self, host: Option<Arc<dyn AutomationHost>>, cx: &mut Context<Action>) {
        if let Some(host) = host {
            if !self.form.as_ref().is_some_and(|f| f.dirty()) {
                self.submit(host, None, cx);
            }
        }
    }
    fn done(&mut self, id: u64, outcome: Outcome) {
        if !self.busy || self.revision != id {
            return;
        }
        self.busy = false;
        match outcome {
            Ok((prefs, zone)) => {
                self.form = Some(Box::new(Form::new(prefs, zone)));
                self.message = self.saving.then_some("Agent notifications saved.");
            }
            Err(message) => {
                if !self.saving && !self.form.as_ref().is_some_and(|f| f.dirty()) {
                    self.form = None;
                }
                self.message = Some(message);
            }
        }
        self.saving = false;
    }
    fn update(&mut self, host: Arc<dyn AutomationHost>, event: Event, cx: &mut Context<Action>) {
        if self.busy {
            return;
        }
        if matches!(event, Event::Retry | Event::Discard) {
            self.submit(host, None, cx);
            cx.focus(LINK);
            return;
        }
        let Some(form) = self.form.as_mut() else {
            return;
        };
        match event {
            Event::Save if form.dirty() => {
                if let Err((key, message)) = form.validate() {
                    self.message = Some(message);
                    cx.focus(key);
                    return;
                }
                let edit = (form.base.clone(), form.value());
                self.submit(host, Some(edit), cx);
                cx.focus(LINK);
                return;
            }
            Event::Toggle(key) => {
                match key {
                    UPDATES => form.updates = !form.updates,
                    QUESTIONS => form.questions = !form.questions,
                    QUIET => form.quiet = !form.quiet,
                    _ => return,
                }
                cx.focus(key);
            }
            Event::Text(key, value) if form.quiet => match key {
                START => form.hours.start = value,
                END => form.hours.end = value,
                ZONE => form.hours.time_zone = value,
                _ => return,
            },
            _ => return,
        }
        self.message = None;
    }
}
impl Sidebar {
    pub(in crate::dock::settings) fn open_notifications(
        &mut self,
        origin: Key,
        cx: &mut Context<Action>,
    ) {
        self.dock.settings = Settings {
            notifications: Some(Page::default()),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        let host = self
            .dock
            .automations
            .host
            .clone()
            .filter(|_| self.can_change_automations());
        self.dock.agent_alerts.load(host, cx);
        cx.focus(LINK);
    }
    pub(in crate::dock::settings) fn agent_notifications(
        &mut self,
        event: Event,
        cx: &mut Context<Action>,
    ) {
        if let Event::Done(id, result) = event {
            self.dock
                .agent_alerts
                .done(id, Arc::unwrap_or_clone(result));
            return;
        }
        if matches!(event, Event::Open)
            && self.dock.page == crate::dock::Page::Automations
            && !self.dock.open()
        {
            self.open_notifications(SHORTCUT, cx);
            return;
        }
        if !matches!(self.dock.overlay, Overlay::Settings(_)) || !self.can_change_automations() {
            return;
        }
        let Some(page) = self
            .dock
            .settings
            .notifications
            .as_mut()
            .filter(|page| !page.restoring)
        else {
            return;
        };
        page.choosing = false;
        if let Some(host) = self.dock.automations.host.clone() {
            self.dock.agent_alerts.update(host, event, cx);
        }
    }
}
pub(in crate::dock) fn shortcut() -> View<Action> {
    button(SHORTCUT, "Agent notifications", dispatch(Event::Open)).height(32)
}
