use super::*;
use crate::dock::settings::devices::Host;
use crate::dock::settings::parts::{small, switch_with, Setting, Style, SMALL};
use bruhs_models::local_tools::{GrantRequest, Principal, ToolGrant, ToolScope};
use bruhs_ui::controls::{ButtonStyle, SWITCH_WIDTH};
use std::sync::{Arc, Weak};

pub(super) const SWITCH: Key = "settings-agent-browser-access";
const RETRY: Key = "tool-settings-retry";
const LOAD: Key = "browser-access-read";
const SAVE: Key = "browser-access-change";
const STALE: &str = "Browser access changed. Refresh and try again.";

type Reply = Result<Option<ToolGrant>, String>;

#[derive(Clone)]
pub(crate) enum Event {
    Refresh,
    Toggle,
    Loaded(Weak<()>, Reply),
}

fn act(event: Event) -> Action {
    super::act(Change::Access(event))
}

#[derive(Default)]
pub(super) struct Access {
    principal: String,
    thread: u64,
    grant: Option<Option<ToolGrant>>,
    pending: Option<Arc<()>>,
    error: Option<String>,
}

fn read(host: &dyn Host, principal: &str) -> Reply {
    let mut grants = host
        .tools()?
        .grants
        .into_iter()
        .filter(|g| g.scope == ToolScope::Browser && g.principal == principal);
    let grant = grants.next();
    if grants.next().is_some() || grant.as_ref().is_some_and(|g| g.id.is_empty()) {
        return Err(STALE.into());
    }
    Ok(grant)
}

fn change(host: &dyn Host, principal: &str, expected: &Option<ToolGrant>) -> Reply {
    if read(host, principal)? != *expected {
        return Err(STALE.into());
    }
    let request = GrantRequest {
        principal: principal.to_owned(),
        scope: ToolScope::Browser,
    };
    host.set_grant(request, expected.as_ref().map(|g| g.id.as_str()))?;
    let next = read(host, principal)?;
    if next.is_some() == expected.is_some() {
        return Err(STALE.into());
    }
    Ok(next)
}

impl Access {
    pub(super) fn open(sidebar: &Sidebar, cx: &mut Context<Action>) -> Option<Self> {
        let host = sidebar.dock.devices.clone()?;
        let mut access = Self {
            principal: sidebar.current.clone(),
            thread: sidebar.threads.get(&sidebar.current)?.key,
            ..Self::default()
        };
        access.load(host, cx);
        Some(access)
    }

    fn start(&mut self) -> Weak<()> {
        let owner = Arc::new(());
        let pending = Arc::downgrade(&owner);
        self.pending = Some(owner);
        self.error = None;
        pending
    }

    fn load(&mut self, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        let principal = self.principal.clone();
        let pending = self.start();
        cx.latest(LOAD, move || {
            act(Event::Loaded(pending, read(&*host, &principal)))
        });
    }

    fn toggle(&mut self, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        let Some(expected) = self.grant.clone() else {
            return;
        };
        let principal = self.principal.clone();
        let pending = self.start();
        let sent = cx.submit(SAVE, move || {
            let result = if pending.upgrade().is_some() {
                change(&*host, &principal, &expected)
            } else {
                Err(STALE.into())
            };
            act(Event::Loaded(pending, result))
        });
        if !sent {
            self.pending = None;
            self.error = Some("A change is still in progress. Refresh in a moment.".into());
        }
    }

    fn matches(&self, sidebar: &Sidebar) -> bool {
        matches!(Principal::parse(&self.principal), Principal::Thread(id) if !id.is_empty())
            && self.principal == sidebar.current
            && sidebar
                .threads
                .get(&self.principal)
                .is_some_and(|thread| thread.key == self.thread)
    }

    fn allowed(&self, sidebar: &Sidebar) -> bool {
        self.matches(sidebar)
            && sidebar
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store())
            && (!sidebar.dock.library.available() || sidebar.dock.library.writable)
    }

    pub(super) fn rows(&self, sidebar: &Sidebar, s: &Style) -> Vec<(View<Action>, u16)> {
        let title = sidebar
            .threads
            .get(&self.principal)
            .filter(|_| self.matches(sidebar))
            .map(|thread| thread.title.as_str());
        let description = title.map_or_else(
            || "Open a thread to manage its access.".into(),
            |title| format!("For “{title}” until you revoke access or the host restarts."),
        );
        let name = "Agent browser access";
        let on = self.grant.as_ref().is_some_and(Option::is_some);
        let ready = self.allowed(sidebar) && self.grant.is_some() && self.pending.is_none();
        let control = switch_with(SWITCH, name, (on, ready), act(Event::Toggle), s);
        let mut rows = vec![Setting::new(
            ("browser-access-label", "browser-access-detail"),
            name,
            &description,
        )
        .view(Some(control), (SWITCH_WIDTH, SWITCH_WIDTH), s)];
        if let Some(error) = &self.error {
            let (retry, width) = small(
                RETRY,
                "Refresh",
                (act(Event::Refresh), self.pending.is_none()),
                ButtonStyle::Outline,
                s,
            );
            rows.push(
                Setting::new(
                    ("tool-settings-label", "tool-settings-error"),
                    "Local tools",
                    error,
                )
                .view(Some(retry), (width, SMALL), s),
            );
        }
        rows
    }
}

impl Sidebar {
    pub(super) fn edit_browser_access(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(host) = self.dock.devices.clone() else {
            return;
        };
        let (allowed, current) = match self.browser_access() {
            Some(access) => (access.allowed(self), access.matches(self)),
            None => return,
        };
        let Some(access) = self
            .dock
            .settings
            .browser
            .as_mut()
            .and_then(|page| page.access.as_mut())
        else {
            return;
        };
        match event {
            Event::Loaded(pending, result) => {
                let mine = access
                    .pending
                    .as_ref()
                    .is_some_and(|owner| Weak::ptr_eq(&pending, &Arc::downgrade(owner)));
                if !mine {
                    return;
                }
                access.pending = None;
                match result {
                    Ok(grant) => access.grant = Some(grant),
                    Err(error) => {
                        access.grant = None;
                        access.error = Some(error);
                    }
                }
            }
            _ if access.pending.is_some() || !current => {}
            Event::Refresh => access.load(host, cx),
            Event::Toggle if allowed => access.toggle(host, cx),
            Event::Toggle => {}
        }
    }

    pub(super) fn browser_access(&self) -> Option<&Access> {
        self.dock.settings.browser.as_ref()?.access.as_ref()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
