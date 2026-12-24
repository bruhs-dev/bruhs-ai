use super::*;
use bruhs_models::{
    remote_hosts::{
        RemoteHost as Host, RemoteHostCommand as Command, RemoteHostProfile as Profile,
        RemoteHostSnapshot as Snapshot, RemoteHostState as Status,
    },
    Uuid,
};
use std::time::Duration;

pub(crate) mod linking;
pub(in crate::dock) mod shortcuts;
#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests;
mod view;

const LOAD: Key = "environment-load";
const POLL: Key = "environment-poll";
const LIST: Key = "environment-list";
const ACCESS: Key = "environment-access";
const REFRESH: Key = "environment-refresh";
const ICON: Key = "settings-environment-icon";
const ICONS: Key = "environment-icon-choices";
const ICON_CHOICES: [(&str, &str); 8] = [
    ("laptop", "Laptop"),
    ("desktop", "Desktop"),
    ("mac-mini", "Mac Mini"),
    ("studio", "Mac Studio"),
    ("server", "Server"),
    ("cloud", "Cloud / VM"),
    ("linux", "Linux"),
    ("terminal", "Terminal"),
];
const CHANGED: &str = "The environment changed. Refresh and review it again.";
const FIELDS: [(Key, Key, &str); 6] = [
    ("environment-name", "environment-name-title", "Name"),
    (
        "environment-host",
        "environment-host-title",
        "SSH alias or user@host",
    ),
    ("environment-ssh", "environment-ssh-title", "SSH port"),
    ("environment-local", "environment-local-title", "Local port"),
    (
        "environment-remote",
        "environment-remote-title",
        "Remote task port",
    ),
    (
        "environment-timeout",
        "environment-timeout-title",
        "Connection timeout (seconds)",
    ),
];

/// Local owner service for SSH environment profiles. Called on a worker.
pub trait EnvironmentHost: Send + Sync {
    fn environments(&self, command: Option<&Command>) -> Result<Snapshot, String>;
    fn open_forward(&self, local_port: u16) -> Result<(), String>;
    fn manages_access(&self) -> bool {
        false
    }
    fn open_access(&self) -> Result<(), String> {
        Err("Managing access is unavailable on this computer.".into())
    }
}

impl crate::chat::DesktopServices {
    #[must_use]
    pub fn with_environments(mut self, host: impl EnvironmentHost + 'static) -> Self {
        self.owner.environments = Some(Arc::new(host));
        self
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn EnvironmentHost>>,
    pub(crate) icon: Option<String>,
    pub(crate) saved: linking::Saved,
    busy: bool,
}

pub(crate) const DEFAULT_ICON: &str = "laptop";

struct Form {
    id: Uuid,
    original: Option<Host>,
    fields: [String; 6],
}

impl Form {
    fn new(host: Option<Host>, all: &[Host]) -> Self {
        let p = host.as_ref().map(|h| &h.profile);
        let fields = if let Some(p) = p {
            [
                p.name.clone(),
                p.host.clone(),
                p.ssh_port.to_string(),
                p.local_port.to_string(),
                p.remote_port.to_string(),
                p.connect_timeout_seconds.to_string(),
            ]
        } else {
            let port = (45001..=65535)
                .find(|p| all.iter().all(|h| h.profile.local_port != *p))
                .unwrap_or(45001);
            [
                String::new(),
                String::new(),
                "22".into(),
                port.to_string(),
                "45000".into(),
                "15".into(),
            ]
        };
        Self {
            id: p.map_or_else(Uuid::new_v4, |p| p.id),
            original: host,
            fields,
        }
    }

    fn profile(&self) -> Result<Profile, (usize, &'static str)> {
        let [name, host, ssh, local, remote, timeout] = self.fields.each_ref().map(|v| v.trim());
        let p = Profile {
            id: self.id,
            name: name.into(),
            host: host.into(),
            ssh_port: ssh
                .parse()
                .ok()
                .filter(|p| *p != 0)
                .ok_or((2, "Enter an SSH port between 1 and 65535."))?,
            local_port: local
                .parse()
                .ok()
                .filter(|p| *p >= 1024)
                .ok_or((3, "Enter a local port between 1024 and 65535."))?,
            remote_port: remote
                .parse()
                .ok()
                .filter(|p| *p != 0)
                .ok_or((4, "Enter a remote task port between 1 and 65535."))?,
            connect_timeout_seconds: timeout
                .parse()
                .ok()
                .filter(|p| *p > 0)
                .ok_or((5, "Enter a positive timeout in seconds."))?,
        };
        p.validate().map_err(|e| {
            (
                usize::from(!name.is_empty() && name.len() <= bruhs_models::mobile::REQUEST_BYTES),
                e,
            )
        })?;
        Ok(p)
    }
}

pub(in crate::dock) struct Page {
    id: Uuid,
    unavailable: bool,
    hosts: Vec<Host>,
    rows: Rows,
    keys: Vec<u64>,
    next: u64,
    selected: Option<Uuid>,
    loaded: bool,
    editing: Option<Form>,
    deleting: Option<Host>,
    error: Option<String>,
    saving: bool,
    choosing: bool,
    access: Option<String>,
    linking: linking::Linking,
}

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Connect,
    Disconnect,
    Edit,
    Remove,
    Open,
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Poll(Uuid),
    Done(Uuid, Result<Snapshot, String>),
    Select(u64),
    Add,
    Act(Uuid, Operation),
    Field(usize, String),
    Next(usize),
    Save,
    Confirm(Uuid),
    Cancel,
    ChooseIcon,
    PickIcon(u64),
    ManageAccess,
    AccessOpened(Uuid, Result<(), String>),
    Linking(linking::Change),
}

fn act(c: Change) -> Action {
    edit(Edit::Environments(Box::new(c)))
}

enum Work {
    Refresh,
    Write(Command, Option<Host>),
    Open(Host),
}

fn checked(snapshot: Snapshot) -> Result<Snapshot, String> {
    if let Some(error) = &snapshot.error {
        return Err(error.clone());
    }
    let mut ids = std::collections::HashSet::new();
    if snapshot
        .hosts
        .iter()
        .any(|h| !ids.insert(h.profile.id) || h.profile.validate().is_err())
    {
        return Err("Invalid environment list. Check the computer and refresh.".into());
    }
    Ok(snapshot)
}

fn matches_host(snapshot: &Snapshot, id: Uuid, expected: Option<&Host>) -> bool {
    match (snapshot.hosts.iter().find(|h| h.profile.id == id), expected) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.profile == b.profile
                && a.state == b.state
                && a.connection_id == b.connection_id
                && a.updated_at_ms == b.updated_at_ms
        }
        _ => false,
    }
}

impl Work {
    fn run(self, service: &dyn EnvironmentHost) -> Result<Snapshot, String> {
        let current = checked(service.environments(None)?)?;
        match self {
            Self::Refresh => Ok(current),
            Self::Open(host) => {
                if host.state != Status::Connected
                    || !matches_host(&current, host.profile.id, Some(&host))
                {
                    return Err(CHANGED.into());
                }
                service.open_forward(host.profile.local_port)?;
                Ok(current)
            }
            Self::Write(command, expected) => {
                let id = match &command {
                    Command::Save { profile } => profile.id,
                    Command::Connect { id }
                    | Command::Disconnect { id }
                    | Command::Delete { id } => *id,
                };
                if !matches_host(&current, id, expected.as_ref()) {
                    return Err(CHANGED.into());
                }
                checked(service.environments(Some(&command))?)
            }
        }
    }
}

impl State {
    fn request(&mut self, page: &mut Page, work: Work, cx: &mut Context<Action>) {
        let Some(service) = self
            .host
            .clone()
            .filter(|_| !self.busy && !page.unavailable)
        else {
            return;
        };
        self.busy = true;
        page.error = None;
        page.saving = !matches!(work, Work::Refresh);
        let id = page.id;
        cx.cancel(POLL);
        cx.latest(LOAD, move || {
            act(Change::Done(id, work.run(service.as_ref())))
        });
    }
}

impl Page {
    pub(super) fn back(&self) -> Option<Action> {
        if self.linking.open() {
            return Some(act(Change::Linking(linking::Change::Cancel)));
        }
        (self.choosing || self.reviewing()).then(|| act(Change::Cancel))
    }

    fn reviewing(&self) -> bool {
        self.editing.is_some() || self.deleting.is_some() || self.linking.open()
    }

    fn selected(&self) -> Option<&Host> {
        let id = self.selected?;
        self.hosts.iter().find(|h| h.profile.id == id)
    }

    fn replace(&mut self, hosts: Vec<Host>) {
        let prior: std::collections::HashMap<_, _> = self
            .hosts
            .iter()
            .zip(&self.keys)
            .map(|(h, &k)| (h.profile.id, k))
            .collect();
        self.keys = hosts
            .iter()
            .map(|h| {
                prior.get(&h.profile.id).copied().unwrap_or_else(|| {
                    self.next += 1;
                    self.next
                })
            })
            .collect();
        if self.hosts.len() != hosts.len()
            || self
                .hosts
                .iter()
                .zip(&hosts)
                .any(|(a, b)| a.profile != b.profile || a.state != b.state)
        {
            self.rows = view::rows(&hosts, &self.keys);
        }
        self.hosts = hosts;
        if self.selected().is_none() {
            self.selected = self.hosts.first().map(|h| h.profile.id);
        }
        self.loaded = true;
    }

    fn poll(&self, cx: &mut Context<Action>) {
        if self.error.is_none() && !self.reviewing() && !self.unavailable {
            cx.after(POLL, Duration::from_secs(3), act(Change::Poll(self.id)));
        }
    }
}

impl Sidebar {
    pub(super) fn open_environments(&mut self, origin: Key, cx: &mut Context<Action>) {
        let state = &mut self.dock.environments;
        let unavailable =
            state.host.is_none() || self.live.as_ref().is_some_and(|l| l.read_only_store());
        let mut page = Box::new(Page {
            id: Uuid::new_v4(),
            unavailable,
            hosts: vec![],
            rows: Rows::default(),
            keys: vec![],
            next: 0,
            selected: None,
            loaded: false,
            editing: None,
            deleting: None,
            error: None,
            saving: false,
            choosing: false,
            access: None,
            linking: linking::Linking::default(),
        });
        state.request(&mut page, Work::Refresh, cx);
        self.dock.settings = Settings {
            environments: Some(page),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        cx.focus("settings-environments");
        self.watch_links(cx);
    }

    fn edit_environment_icon(&mut self, change: &Change, cx: &mut Context<Action>) -> bool {
        let writable = self
            .live
            .as_ref()
            .is_none_or(|live| !live.read_only_store());
        let icon = &mut self.dock.environments.icon;
        let Some(page) = self.dock.settings.environments.as_deref_mut() else {
            return false;
        };
        if !matches!(self.dock.overlay, Overlay::Settings(_)) || page.reviewing() {
            return false;
        }
        match change {
            Change::ChooseIcon if writable => {
                let Some(current) = icon.as_deref() else {
                    return true;
                };
                page.choosing = true;
                if let Some(at) = ICON_CHOICES.iter().position(|(id, _)| *id == current) {
                    cx.select(ICONS, at as u64);
                }
                cx.focus(ICONS);
            }
            Change::PickIcon(at) if page.choosing => {
                let picked = usize::try_from(*at)
                    .ok()
                    .and_then(|at| ICON_CHOICES.get(at));
                let Some((id, _)) = picked.filter(|_| writable) else {
                    return true;
                };
                page.choosing = false;
                cx.focus(ICON);
                if icon.as_deref().is_some_and(|current| current != *id) {
                    *icon = Some((*id).to_owned());
                    self.schedule_checkpoint(cx, false);
                }
            }
            Change::Cancel if page.choosing => {
                page.choosing = false;
                cx.focus(ICON);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn edit_environments(&mut self, change: Change, cx: &mut Context<Action>) {
        let change = match change {
            Change::Linking(change) => return self.edit_linking(change, cx),
            change => change,
        };
        if self.edit_environment_icon(&change, cx) {
            return;
        }
        let state = &mut self.dock.environments;
        if matches!(&change, Change::Done(..)) {
            state.busy = false;
        }
        let Some(page) = self
            .dock
            .settings
            .environments
            .as_deref_mut()
            .filter(|p| !p.unavailable && matches!(self.dock.overlay, Overlay::Settings(_)))
        else {
            return;
        };
        if state.busy
            && page.loaded
            && !page.saving
            && matches!(change, Change::Add | Change::Act(..))
        {
            cx.cancel(LOAD);
            state.busy = false;
        }
        match change {
            Change::ManageAccess => {
                let Some(host) = state.host.clone().filter(|host| host.manages_access()) else {
                    return;
                };
                page.access = None;
                let id = page.id;
                cx.latest(ACCESS, move || {
                    act(Change::AccessOpened(id, host.open_access()))
                });
            }
            Change::AccessOpened(id, result) => {
                if id == page.id {
                    page.access = result.err();
                }
            }
            Change::Done(id, result) => {
                if id != page.id {
                    state.request(page, Work::Refresh, cx);
                    return;
                }
                let saving = std::mem::take(&mut page.saving);
                let initial = !page.loaded;
                match result {
                    Ok(s) => {
                        if saving {
                            if let Some(form) = page.editing.take() {
                                page.selected = Some(form.id);
                            }
                            page.deleting = None;
                        }
                        let previous = page.selected;
                        page.replace(s.hosts);
                        if previous != page.selected || saving {
                            if let Some(i) = page
                                .hosts
                                .iter()
                                .position(|h| Some(h.profile.id) == page.selected)
                            {
                                cx.select(LIST, page.keys[i]);
                            }
                        }
                        if initial || saving {
                            cx.focus_first_available(vec![LIST, "environment-add", REFRESH]);
                        }
                        page.poll(cx);
                    }
                    Err(e) => {
                        page.error = Some(e);
                        if !page.reviewing() {
                            page.loaded = false;
                            cx.focus(REFRESH);
                        }
                    }
                }
            }
            _ if state.busy && !matches!(change, Change::Select(_)) => {}
            Change::Refresh if !page.reviewing() => state.request(page, Work::Refresh, cx),
            Change::Poll(id) if page.id == id && page.error.is_none() && !page.reviewing() => {
                state.request(page, Work::Refresh, cx)
            }
            Change::Cancel => {
                page.editing = None;
                page.deleting = None;
                if page.error.take().is_some() {
                    state.request(page, Work::Refresh, cx)
                } else {
                    page.poll(cx);
                }
                cx.focus_first_available(vec![LIST, "environment-add", REFRESH]);
            }
            _ if !page.loaded => {}
            Change::Next(i) if page.editing.is_some() && i < FIELDS.len() => cx.focus(FIELDS[i].0),
            Change::Field(i, s) => {
                if let Some(f) = page.editing.as_mut().and_then(|f| f.fields.get_mut(i)) {
                    *f = s;
                    page.error = None;
                }
            }
            Change::Confirm(id) => {
                if let Some(h) = page
                    .deleting
                    .clone()
                    .filter(|h| h.profile.id == id && !h.state.active())
                {
                    state.request(page, Work::Write(Command::Delete { id }, Some(h)), cx);
                }
            }
            Change::Save => {
                let Some(form) = page.editing.as_ref() else {
                    return;
                };
                match form.profile() {
                    Ok(profile) => state.request(
                        page,
                        Work::Write(Command::Save { profile }, form.original.clone()),
                        cx,
                    ),
                    Err((i, error)) => {
                        page.error = Some(error.into());
                        cx.focus(FIELDS[i].0);
                    }
                }
            }
            _ if page.reviewing() => {}
            Change::Select(key) => {
                if let Some(idx) = page.keys.iter().position(|k| *k == key) {
                    page.selected = Some(page.hosts[idx].profile.id);
                }
            }
            Change::Add => {
                page.editing = Some(Form::new(None, &page.hosts));
                cx.focus(FIELDS[0].0);
            }
            Change::Act(id, op) => {
                let Some(host) = page.selected().filter(|h| h.profile.id == id).cloned() else {
                    return;
                };
                match op {
                    Operation::Edit if !host.state.active() => {
                        page.editing = Some(Form::new(Some(host), &page.hosts));
                        cx.focus(FIELDS[0].0);
                    }
                    Operation::Remove if !host.state.active() => {
                        page.deleting = Some(host);
                        cx.focus("environment-keep");
                    }
                    Operation::Connect if !host.state.active() => {
                        state.request(page, Work::Write(Command::Connect { id }, Some(host)), cx)
                    }
                    Operation::Disconnect
                        if matches!(host.state, Status::Connecting | Status::Connected) =>
                    {
                        state.request(
                            page,
                            Work::Write(Command::Disconnect { id }, Some(host)),
                            cx,
                        )
                    }
                    Operation::Open if host.state == Status::Connected => {
                        state.request(page, Work::Open(host), cx)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
