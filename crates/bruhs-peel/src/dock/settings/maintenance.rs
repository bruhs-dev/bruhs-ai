use super::*;
mod view;

const OPTIONS: Key = "settings-retention-options";
const SLEEP: Key = "settings-keep-awake";
const CLEAN: Key = "settings-delete-expired-logs";
const JOB: Key = "settings-maintenance-request";

/// Access to this computer's power assertion, rotated log and capture service.
pub trait MaintenanceHost: Send + Sync {
    /// Acquire one assertion and return its main-thread release action.
    fn prevent_idle_sleep(&self) -> Box<dyn FnOnce()>;
    fn worktree_reuse(&self, _enabled: Option<bool>) -> Result<bool, String> {
        Err("Worktree file reuse is unavailable in this window.".into())
    }
    fn capture_retention(&self, days: Option<u16>) -> Result<u16, String>;
    fn cleanup(&self, logs: u16, captures: u16) -> Result<String, String>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_maintenance(mut self, host: impl MaintenanceHost + 'static) -> Self {
        self.maintenance = Some(Arc::new(host));
        self
    }
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub(crate) keep_awake: bool,
    pub(crate) retention_days: u16,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) loaded: bool,
    pub(crate) prefs: Option<Preferences>,
    pub(crate) host: Option<Arc<dyn MaintenanceHost>>,
    release: Option<Box<dyn FnOnce()>>,
    captures: Option<u16>,
    busy: bool,
    status: Option<String>,
}

impl Drop for State {
    fn drop(&mut self) {
        self.release_sleep();
    }
}

impl State {
    fn release_sleep(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }

    fn request(&mut self, job: Job, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone().filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        self.status = None;
        cx.latest(JOB, move || {
            act(match job {
                Job::Retention(days) => Change::Loaded(host.capture_retention(days)),
                Job::Clean(logs, captures) => Change::Cleaned(host.cleanup(logs, captures)),
            })
        });
    }

    fn scope(&self) -> (u16, u16) {
        (
            self.prefs.unwrap_or_default().retention_days,
            self.captures.unwrap_or_default(),
        )
    }
}

enum Job {
    Retention(Option<u16>),
    Clean(u16, u16),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Menu {
    Logs,
    Captures,
}
impl Menu {
    fn key(self) -> Key {
        match self {
            Self::Logs => "settings-log-retention",
            Self::Captures => "settings-capture-retention",
        }
    }
    fn days(self, state: &State) -> Option<u16> {
        match self {
            Self::Logs => Some(state.prefs?.retention_days),
            Self::Captures => state.captures,
        }
    }
    fn choices(self, state: &State) -> Vec<u16> {
        let mut days = vec![0, 1, 7, 14, 30, 90];
        if let Some(current) = self.days(state).filter(|d| !days.contains(d)) {
            days.push(current);
        }
        days
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Sleep,
    Choose(Menu),
    Select(u64),
    Retry,
    Loaded(Result<u16, String>),
    Review,
    Confirm,
    Cleaned(Result<String, String>),
    Back,
}

fn act(change: Change) -> Action {
    edit(Edit::Maintenance(change))
}

#[derive(Default)]
pub(super) enum Page {
    #[default]
    Main,
    Choose(Menu),
    Review(u16, u16),
}

impl Page {
    pub(super) fn back(&self) -> Option<Action> {
        (!matches!(self, Self::Main)).then(|| act(Change::Back))
    }
}

impl Sidebar {
    fn maintenance_writable(&self) -> bool {
        self.dock.maintenance.loaded
            && self
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store())
    }

    pub(crate) fn update_sleep_prevention(&mut self) {
        let state = &mut self.dock.maintenance;
        if let Some(host) = &state.host {
            if state.prefs.is_some_and(|p| p.keep_awake)
                && self
                    .live
                    .as_ref()
                    .is_some_and(|live| !live.read_only_store() && live.any_running())
            {
                state
                    .release
                    .get_or_insert_with(|| host.prevent_idle_sleep());
            } else {
                state.release_sleep();
            }
        }
    }

    pub(super) fn open_maintenance(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            maintenance: Some(Page::Main),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        if self.maintenance_writable() && self.dock.maintenance.prefs.is_some() {
            self.dock.maintenance.request(Job::Retention(None), cx);
        }
        cx.focus_first_available(vec![SLEEP, "settings-maintenance"]);
    }

    pub(super) fn edit_maintenance(&mut self, change: Change, cx: &mut Context<Action>) {
        let open = matches!(self.dock.overlay, Overlay::Settings(_))
            && self.dock.settings.maintenance.is_some();
        let writable = self.maintenance_writable();
        let state = &mut self.dock.maintenance;
        if let Change::Loaded(_) | Change::Cleaned(_) = change {
            if !state.busy {
                return;
            }
            state.busy = false;
            match change {
                Change::Loaded(result) => {
                    state.captures = result.as_ref().ok().copied();
                    state.status = result.err();
                }
                Change::Cleaned(result) => state.status = Some(result.unwrap_or_else(|e| e)),
                _ => unreachable!(),
            }
            if let Some(text) = state.status.as_deref().filter(|_| open) {
                cx.announce(text);
            }
            return;
        }
        if !open || !writable || state.prefs.is_none() {
            return;
        }
        let Some(page) = &mut self.dock.settings.maintenance else {
            return;
        };
        match (&*page, change) {
            (Page::Choose(menu), Change::Back) => cx.focus(menu.key()),
            (Page::Review(..), Change::Back) => cx.focus(CLEAN),
            (Page::Main, Change::Sleep) => {
                let prefs = state.prefs.as_mut().expect("valid policy");
                prefs.keep_awake = !prefs.keep_awake;
                self.schedule_checkpoint(cx, false);
                return;
            }
            _ if state.busy => return,
            (Page::Main, Change::Retry) if state.captures.is_none() => {
                state.request(Job::Retention(None), cx);
                return;
            }
            (Page::Main, Change::Choose(menu)) if menu.days(state).is_some() => {
                *page = Page::Choose(menu);
                cx.focus(OPTIONS);
                return;
            }
            (Page::Choose(menu), Change::Select(index)) => {
                let Ok(index) = usize::try_from(index) else {
                    return;
                };
                let Some(&days) = menu.choices(state).get(index) else {
                    return;
                };
                cx.focus(menu.key());
                let menu = *menu;
                *page = Page::Main;
                if menu.days(state) != Some(days) {
                    match menu {
                        Menu::Logs => {
                            state.status = None;
                            state.prefs.as_mut().expect("valid policy").retention_days = days;
                            self.schedule_checkpoint(cx, false);
                        }
                        Menu::Captures => state.request(Job::Retention(Some(days)), cx),
                    }
                }
                return;
            }
            (Page::Main, Change::Review) if state.host.is_some() && state.scope() != (0, 0) => {
                let (logs, captures) = state.scope();
                *page = Page::Review(logs, captures);
                cx.focus("settings-cleanup-cancel");
                return;
            }
            (Page::Review(logs, captures), Change::Confirm)
                if state.scope() == (*logs, *captures) =>
            {
                state.request(Job::Clean(*logs, *captures), cx);
                cx.focus(SLEEP);
            }
            _ => return,
        }
        *page = Page::Main;
    }
}
