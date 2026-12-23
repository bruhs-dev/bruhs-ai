use super::*;
use crate::dock::settings::parts::{buttons, lines, small, text, Style, LINE, SMALL};
use bruhs_models::connections::{
    AttemptState, ConnectionAttempt, ConnectionState, ServiceConnection, ServiceProvider,
};
use bruhs_ui::controls::ButtonStyle;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

pub(super) const LINK: Key = "vault-connections";
const LOAD: Key = "vault-account-read";
const CHANGE: Key = "vault-account-change";
const POLL: Key = "vault-account-poll";
const WAIT: Duration = Duration::from_secs(2);
const PROVIDERS: [ServiceProvider; 3] = [
    ServiceProvider::Google,
    ServiceProvider::Microsoft,
    ServiceProvider::Github,
];

pub trait AccountHost: Send + Sync {
    fn list(&self) -> Result<Vec<ServiceConnection>, String>;
    fn sign_in(&self, provider: ServiceProvider, account: Option<&str>) -> Result<String, String>;
    fn attempt(&self, id: &str) -> Result<ConnectionAttempt, String>;
    fn cancel(&self, id: &str);
    fn disconnect(&self, provider: ServiceProvider, id: &str) -> Result<(), String>;
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_accounts(mut self, host: impl AccountHost + 'static) -> Self {
        self.owner.accounts = Some(Arc::new(host));
        self
    }
}

pub(crate) struct Login {
    host: Arc<dyn AccountHost>,
    id: String,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.host.cancel(&self.id);
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Work {
    #[default]
    Idle,
    Loading,
    SignIn(ServiceProvider),
    Disconnect(ServiceProvider),
}

type Rows = Result<Vec<ServiceConnection>, String>;

#[derive(Clone)]
pub(crate) enum Event {
    Toggle,
    Refresh,
    Connect(ServiceProvider),
    Cancel,
    Disconnect(ServiceProvider),
    Poll(u64),
    Started(u64, Result<Arc<Login>, String>),
    Checked(u64, Result<ConnectionAttempt, String>),
    Loaded(u64, Rows, Option<String>),
}

fn act(event: Event) -> Action {
    super::act(Change::Accounts(event))
}

#[derive(Default)]
pub(super) struct Accounts {
    open: bool,
    rows: Vec<ServiceConnection>,
    work: Work,
    turn: u64,
    login: Option<Arc<Login>>,
    error: Option<String>,
}

fn name(provider: ServiceProvider, action: &str) -> Key {
    match (provider, action) {
        (ServiceProvider::Google, "name") => "service-google",
        (ServiceProvider::Google, "status") => "service-google-status",
        (ServiceProvider::Google, "connect") => "service-google-connect",
        (ServiceProvider::Google, "cancel") => "service-google-cancel",
        (ServiceProvider::Google, _) => "service-google-disconnect",
        (ServiceProvider::Microsoft, "name") => "service-microsoft",
        (ServiceProvider::Microsoft, "status") => "service-microsoft-status",
        (ServiceProvider::Microsoft, "connect") => "service-microsoft-connect",
        (ServiceProvider::Microsoft, "cancel") => "service-microsoft-cancel",
        (ServiceProvider::Microsoft, _) => "service-microsoft-disconnect",
        (_, "name") => "service-github",
        (_, "status") => "service-github-status",
        (_, "connect") => "service-github-connect",
        (_, "cancel") => "service-github-cancel",
        _ => "service-github-disconnect",
    }
}

impl Accounts {
    fn current(&self, provider: ServiceProvider) -> Option<&ServiceConnection> {
        let mut rows = self.rows.iter().filter(|row| row.provider == provider);
        let first = rows.clone().next();
        rows.find(|row| row.state == ConnectionState::Connected)
            .or(first)
    }

    fn begin(&mut self, work: Work) -> u64 {
        self.work = work;
        static TURN: AtomicU64 = AtomicU64::new(1);
        self.turn = TURN.fetch_add(1, Ordering::Relaxed);
        self.turn
    }

    fn list(&mut self, host: Arc<dyn AccountHost>, note: Option<String>, cx: &mut Context<Action>) {
        let turn = self.begin(Work::Loading);
        cx.latest(LOAD, move || act(Event::Loaded(turn, host.list(), note)));
    }

    fn stop(&mut self, cx: &mut Context<Action>) {
        cx.cancel(POLL);
        self.login = None;
        self.begin(Work::Idle);
    }

    pub(super) fn update(
        &mut self,
        event: Event,
        host: Option<Arc<dyn AccountHost>>,
        cx: &mut Context<Action>,
    ) {
        let Some(host) = host else {
            return;
        };
        match event {
            Event::Toggle => {
                self.open = !self.open;
                if self.open && self.rows.is_empty() && self.work == Work::Idle {
                    self.error = None;
                    self.list(host, None, cx);
                }
            }
            Event::Loaded(turn, rows, note) if turn == self.turn => {
                self.work = Work::Idle;
                self.error = note;
                match rows {
                    Ok(rows) => self.rows = rows,
                    Err(error) => self.error = Some(error),
                }
            }
            Event::Started(turn, result) if turn == self.turn => match result {
                Ok(login) => {
                    self.login = Some(login);
                    cx.after(POLL, WAIT, act(Event::Poll(turn)));
                }
                Err(error) => {
                    self.stop(cx);
                    self.error = Some(error);
                }
            },
            Event::Poll(turn) if turn == self.turn => {
                if let Some(id) = self.login.as_ref().map(|login| login.id.clone()) {
                    cx.latest(LOAD, move || act(Event::Checked(turn, host.attempt(&id))));
                }
            }
            Event::Checked(turn, result) if turn == self.turn => {
                let note = match result {
                    Ok(attempt) if attempt.state == AttemptState::Pending => {
                        return cx.after(POLL, WAIT, act(Event::Poll(turn)));
                    }
                    Ok(attempt) => attempt.message,
                    Err(error) => Some(error),
                };
                self.stop(cx);
                self.list(host, note, cx);
            }
            Event::Cancel if matches!(self.work, Work::SignIn(_)) => {
                self.stop(cx);
                self.error = None;
                cx.focus_first_available(vec!["vault-accounts-refresh", LINK]);
            }
            Event::Refresh if self.work == Work::Idle => {
                self.error = None;
                self.list(host, None, cx);
            }
            Event::Connect(provider) if self.work == Work::Idle => {
                let Some(row) = self.current(provider).filter(|row| row.configured) else {
                    return;
                };
                let account = row.id.clone();
                self.error = None;
                let turn = self.begin(Work::SignIn(provider));
                let sent = cx.submit(CHANGE, move || {
                    let started = host.sign_in(provider, account.as_deref());
                    act(Event::Started(
                        turn,
                        started.map(|id| Arc::new(Login { host, id })),
                    ))
                });
                self.reject(sent, cx);
            }
            Event::Disconnect(provider) if self.work == Work::Idle => {
                let Some(id) = self.current(provider).and_then(|row| row.id.clone()) else {
                    return;
                };
                self.error = None;
                let turn = self.begin(Work::Disconnect(provider));
                let sent = cx.submit(CHANGE, move || {
                    let error = host.disconnect(provider, &id).err();
                    act(Event::Loaded(turn, host.list(), error))
                });
                self.reject(sent, cx);
            }
            _ => {}
        }
    }

    fn reject(&mut self, sent: bool, cx: &mut Context<Action>) {
        if !sent {
            self.stop(cx);
            self.error = Some("A change is still in progress. Refresh in a moment.".into());
        }
    }

    fn status(&self, provider: ServiceProvider) -> &'static str {
        if self.work == Work::Disconnect(provider) {
            return "Disconnecting…";
        }
        if self.work == Work::SignIn(provider) {
            return "Waiting for browser login…";
        }
        match self.current(provider) {
            None if self.work == Work::Loading => "Loading account…",
            None => "Not checked",
            Some(row) if !row.configured => "Unavailable on this device",
            Some(row) => match row.state {
                ConnectionState::Connected => "Connected",
                ConnectionState::Disconnected => "Not connected",
                ConnectionState::NeedsSignIn => "Needs login",
                ConnectionState::Unavailable => "Keychain needs attention",
            },
        }
    }

    pub(super) fn open(&self) -> bool {
        self.open
    }

    pub(super) fn body(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let idle = self.work == Work::Idle;
        let small = |key, label: &str, event, enabled| {
            let action = (act(event), enabled);
            small(key, label, action, ButtonStyle::Outline, s)
        };
        let (refresh, width) = small("vault-accounts-refresh", "Refresh", Event::Refresh, idle);
        let mut parts = vec![(
            row([spacer(), refresh.width(width)]).gap(0).height(SMALL),
            SMALL,
        )];
        for provider in PROVIDERS {
            let current = self.current(provider);
            let connected = current.is_some_and(|row| row.id.is_some());
            let mut actions = Vec::new();
            if connected || current.is_some_and(|row| row.configured) {
                let label = if connected { "Reconnect" } else { "Connect" };
                let ready = idle && current.is_some_and(|row| row.configured);
                actions.push(small(
                    name(provider, "connect"),
                    label,
                    Event::Connect(provider),
                    ready,
                ));
            }
            if self.work == Work::SignIn(provider) {
                actions.push(small(
                    name(provider, "cancel"),
                    "Cancel",
                    Event::Cancel,
                    true,
                ));
            }
            if connected {
                actions.push(small(
                    name(provider, "disconnect"),
                    "Disconnect",
                    Event::Disconnect(provider),
                    idle,
                ));
            }
            let mut detail = self.status(provider).to_owned();
            if let Some(account) = current.and_then(|row| row.account.as_deref()) {
                detail = format!("{account}\n{detail}");
            }
            let count = lines(&detail, s);
            let words = column([
                text(name(provider, "name"), provider.name(), s.title, 1),
                text(name(provider, "status"), &detail, s.muted, count),
            ])
            .gap(0);
            let words_height = LINE * (count + 1);
            let part = if actions.is_empty() {
                (words, words_height)
            } else {
                let (actions, width) = buttons(actions);
                if s.stacked.is_some() {
                    let actions = row([actions.width(width), spacer()]).gap(0).height(SMALL);
                    (
                        column([words.height(words_height), actions]).gap(8),
                        words_height + 8 + SMALL,
                    )
                } else {
                    let actions = actions.width(width).height(SMALL);
                    (row([words, actions]).center_items().gap(8), words_height)
                }
            };
            parts.push(part);
        }
        let mut say = |key, value: &str| {
            let count = lines(value, s);
            parts.push((text(key, value, s.muted, count), LINE * count));
        };
        if let Some(error) = &self.error {
            say("service-connection-error", error);
        }
        if self.rows.iter().any(|row| row.id.is_some()) {
            say(
                "vault-accounts-note",
                "Disconnect only removes access from Bruhs. Manage service permissions with the provider.",
            );
        }
        parts
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
