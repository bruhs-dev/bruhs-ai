use super::view::{control, Row};
use super::*;
use crate::chat::devices::links::{Address, LinkRequest, Linked, Source};
use crate::dock::settings::parts::{
    button_row, buttons, content, field as entry, note, small, switch_with, Setting, Style,
    CONTROL_WIDTH, FIELD_HEIGHT, SMALL,
};
use bruhs_ui::controls::{ButtonStyle, SWITCH_WIDTH};
use peel::{secure_input, SecretText, TextStyle};
use serde_json::{json, Map, Value};
use std::sync::Weak;

const WORK: Key = "environment-link-work";
pub(super) const OPEN: Key = "environment-link";
const LEAVE: Key = "environment-unlink";
const ADDRESS: Key = "environment-link-address";
const TOKEN: Key = "environment-link-token";
const CHOICES: Key = "environment-unlink-choices";
const KEEP: Key = "environment-unlink-keep";
const CONNECT: Key = "environment-link-connect";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Projects,
    Shortcuts,
}

struct Words {
    link: &'static str,
    detail: &'static str,
    token: &'static str,
    linked: &'static str,
    leave: &'static str,
    kept: &'static str,
}

impl Kind {
    fn words(self) -> Words {
        match self {
            Self::Projects => Words {
                link: "Link projects",
                detail: "Use a Projects access token issued by the other computer. It is saved in this computer’s keychain and sent only to that computer.",
                token: "Project access token",
                linked: "Projects linked.",
                leave: "Disconnect linked projects?",
                kept: "Its access token is removed from this computer. Projects on the other computer stay there.",
            },
            Self::Shortcuts => Words {
                link: "Link keyboard shortcuts",
                detail: "Use a shortcut access token issued by the other computer. It is saved in this computer’s keychain and sent only to that computer. If it allows editing, your shortcut edits are saved there too.",
                token: "Shortcut access token",
                linked: "Keyboard shortcuts linked.",
                leave: "Disconnect keyboard shortcuts?",
                kept: "Its access token is removed from this computer. Shortcuts on the other computer stay as they are.",
            },
        }
    }

    fn open_key(self) -> Key {
        match self {
            Self::Projects => OPEN,
            Self::Shortcuts => shortcuts::OPEN,
        }
    }

    fn sources(self, host: &dyn crate::chat::devices::Host) -> Arc<[Source]> {
        match self {
            Self::Projects => host.linked_sources(),
            Self::Shortcuts => host.shortcut_sources(),
        }
    }
}

pub(crate) struct Saved {
    pub(crate) favorites: Option<bool>,
    pub(crate) projects: Option<Map<String, Value>>,
    pub(crate) shortcuts: Option<Map<String, Value>>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            favorites: Some(false),
            projects: Some(Map::new()),
            shortcuts: Some(Map::new()),
        }
    }
}

impl Saved {
    fn links(&self, kind: Kind) -> Option<&Map<String, Value>> {
        match kind {
            Kind::Projects => self.projects.as_ref(),
            Kind::Shortcuts => self.shortcuts.as_ref(),
        }
    }

    pub(in crate::dock) fn selected(&self) -> Option<Uuid> {
        let id = self.shortcuts.as_ref()?.get("selected")?.as_str()?;
        Uuid::parse_str(id).ok()
    }

    pub(in crate::dock) fn select(&mut self, id: Option<Uuid>) {
        if self.selected() == id || self.hosts(Kind::Shortcuts).is_none() {
            return;
        }
        if let Some(links) = &mut self.shortcuts {
            links.insert("selected".into(), json!(id));
        }
    }

    fn hosts(&mut self, kind: Kind) -> Option<&mut Vec<Value>> {
        match kind {
            Kind::Projects => &mut self.projects,
            Kind::Shortcuts => &mut self.shortcuts,
        }
        .as_mut()?
        .entry("hosts")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    }

    fn forget(&mut self, kind: Kind, id: Uuid) {
        if kind == Kind::Shortcuts && self.selected() == Some(id) {
            self.select(None);
        }
        let id = id.to_string();
        if let Some(hosts) = self.hosts(kind) {
            hosts.retain(|host| host["credential"] != id.as_str());
        }
        if kind == Kind::Shortcuts {
            return;
        }
        let runs = self
            .projects
            .as_mut()
            .and_then(|l| l.get_mut("pending_runs"));
        if let Some(runs) = runs.and_then(Value::as_array_mut) {
            runs.retain(|run| run["host"] != id.as_str());
        }
    }

    fn remember(&mut self, kind: Kind, linked: &Linked) {
        if let Some(old) = linked.replaced {
            self.forget(kind, old);
        }
        let id = linked.record["credential"].clone();
        let Some(hosts) = self.hosts(kind) else {
            return;
        };
        match hosts.iter_mut().find(|host| host["credential"] == id) {
            Some(host) => host.clone_from(&linked.record),
            None => hosts.push(linked.record.clone()),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Favorites,
    Open(Kind),
    Tunnel(Kind, Uuid),
    Address(String),
    Next,
    Token(SecretText),
    Connect,
    Connected(Kind, Weak<()>, Result<Linked, String>),
    Leave,
    LeaveShortcuts(Uuid),
    ViewShortcuts(Option<Uuid>),
    Choose(u64),
    Unlink,
    Unlinked(Kind, Uuid, Result<(), String>),
    Cancel,
}

pub(super) fn act(change: Change) -> Action {
    super::act(super::Change::Linking(change))
}

struct Form {
    kind: Kind,
    tunnel: Option<(Uuid, String)>,
    address: String,
    token: SecretText,
}

struct Leaving {
    kind: Kind,
    sources: Arc<[Source]>,
    chosen: usize,
    back: Key,
}

#[derive(Default)]
pub(super) struct Linking {
    form: Option<Form>,
    leaving: Option<Leaving>,
    clear: u64,
    pending: Option<Arc<()>>,
    error: Option<String>,
}

impl Linking {
    fn kind(&self) -> Kind {
        let form = self.form.as_ref().map(|f| f.kind);
        form.or(self.leaving.as_ref().map(|l| l.kind))
            .unwrap_or(Kind::Projects)
    }

    pub(super) fn open(&self) -> bool {
        self.form.is_some() || self.leaving.is_some()
    }

    fn close(&mut self) {
        *self = Self {
            clear: self.clear + 1,
            ..Self::default()
        };
    }

    pub(super) fn editor(&self, s: &Style) -> Option<Vec<Row>> {
        if let Some(form) = &self.form {
            return Some(self.form(form, s));
        }
        Some(self.departure(self.leaving.as_ref()?, s))
    }

    fn form(&self, form: &Form, s: &Style) -> Vec<Row> {
        let idle = self.pending.is_none();
        let words = form.kind.words();
        let cancel = || act(Change::Cancel);
        let mut rows = vec![Setting::new(
            ("environment-link-title", "environment-link-detail"),
            words.link,
            words.detail,
        )
        .view(None, (0, 0), s)];
        let mut place = |keys, name, view: View<Action>| {
            rows.push(Setting::new(keys, name, "").view(
                Some(view.on_cancel(cancel()).enabled(idle)),
                (CONTROL_WIDTH.min(content(s)), FIELD_HEIGHT),
                s,
            ));
        };
        if form.tunnel.is_none() {
            place(
                ("environment-link-address-title", ""),
                "HTTPS address",
                entry(
                    ADDRESS,
                    ("https://bruhs.example.com", "Environment HTTPS address"),
                    &form.address,
                    |value| act(Change::Address(value)),
                    s,
                )
                .on_submit(act(Change::Next)),
            );
        }
        place(
            ("environment-link-token-title", ""),
            words.token,
            secure_input(TOKEN, words.token, self.clear, |value| {
                act(Change::Token(value))
            })
            .control_style(ControlStyle {
                fill: Some(s.field),
                border: Some(s.field_ring),
                radius: 8,
                text: TextStyle {
                    font: appearance::prose().code,
                    size: 14,
                    ..s.text
                },
                text_padding: Some((appearance::FIELD_TEXT_INSET, FIELD_HEIGHT / 2)),
                accessibility_label: Some(words.token.into()),
                ..Default::default()
            })
            .height(FIELD_HEIGHT)
            .on_submit(act(Change::Connect)),
        );
        if let Some((_, name)) = &form.tunnel {
            rows.push(note(
                "environment-link-route",
                &format!("Connects through the SSH tunnel to {name}."),
                s,
            ));
        }
        if let Some(error) = &self.error {
            rows.push(note("environment-link-error", error, s));
        }
        rows.push(button_row(vec![
            small(
                CONNECT,
                if idle { "Connect" } else { "Connecting…" },
                (act(Change::Connect), idle && !form.token.is_empty()),
                ButtonStyle::Primary,
                s,
            ),
            small(
                "environment-link-cancel",
                "Cancel",
                (cancel(), true),
                ButtonStyle::Outline,
                s,
            ),
        ]));
        rows
    }

    fn departure(&self, leaving: &Leaving, s: &Style) -> Vec<Row> {
        let Leaving {
            kind,
            sources,
            chosen,
            ..
        } = leaving;
        let words = kind.words();
        let idle = self.pending.is_none();
        let place = |source: &Source| format!("{} ({})", source.title, source.address);
        let mut rows = vec![Setting::new(
            ("environment-unlink-title", "environment-unlink-detail"),
            words.leave,
            words.kept,
        )
        .view(None, (0, 0), s)];
        if sources.len() > 1 {
            rows.push(crate::dock::settings::parts::choices(
                (CHOICES, "Linked computers"),
                sources.iter().map(place).collect(),
                Some(*chosen),
                |at| act(Change::Choose(at)),
                s,
            ));
        }
        rows.push(note(
            "environment-unlink-name",
            &place(&sources[*chosen]),
            s,
        ));
        if let Some(error) = &self.error {
            rows.push(note("environment-link-error", error, s));
        }
        let action =
            |key, name, change| small(key, name, (act(change), idle), ButtonStyle::Outline, s);
        rows.push(button_row(vec![
            action(KEEP, "Keep", Change::Cancel),
            action("environment-unlink-confirm", "Disconnect", Change::Unlink),
        ]));
        rows
    }
}

impl Page {
    pub(super) fn links<'a>(
        &self,
        dock: &'a Dock,
    ) -> Option<&'a Arc<dyn crate::chat::devices::Host>> {
        dock.devices
            .as_ref()
            .filter(|_| !self.unavailable && Offered::of(dock).has(DEVICES))
    }

    pub(super) fn can_link(&self, dock: &Dock, kind: Kind) -> bool {
        let free = kind == Kind::Projects
            || !(dock.shortcut_links.busy() || dock.shortcut_links.retrying());
        free && self.links(dock).is_some() && dock.environments.saved.links(kind).is_some()
    }

    pub(super) fn sharing_rows(&self, dock: &Dock, s: &Style) -> Vec<Row> {
        let Some(host) = self.links(dock) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if let Some(on) = dock.environments.saved.favorites {
            let name = "Share favorite models";
            let control = switch_with(
                "environment-share-favorites",
                name,
                (on, true),
                act(Change::Favorites),
                s,
            );
            rows.push(
                Setting::new(
                    ("environment-favorites", "environment-favorites-detail"),
                    name,
                    "",
                )
                .view(Some(control), (SWITCH_WIDTH, SWITCH_WIDTH), s),
            );
        }
        if dock.environments.saved.projects.is_some() {
            rows.push(Self::project_row(host.as_ref(), s));
        }
        if dock.environments.saved.shortcuts.is_some() {
            rows.extend(shortcuts::rows(&dock.shortcut_links, s));
        }
        rows
    }

    fn project_row(host: &dyn crate::chat::devices::Host, s: &Style) -> Row {
        let linked = host.linked_sources().len();
        let count = match linked {
            0 => String::new(),
            1 => "1 computer".to_owned(),
            many => format!("{many} computers"),
        };
        let mut controls = vec![control(
            OPEN,
            "Link",
            (act(Change::Open(Kind::Projects)), true),
            s,
        )];
        if linked > 0 {
            let devices = edit(Edit::Section(DEVICES));
            controls.push(control(
                "environment-linked-projects",
                "View in Devices",
                (devices, true),
                s,
            ));
            controls.push(control(LEAVE, "Disconnect…", (act(Change::Leave), true), s));
        }
        let (view, width) = buttons(controls);
        Setting::new(
            ("environment-linked", "environment-linked-detail"),
            "Linked projects",
            &count,
        )
        .view(Some(view), (width, SMALL), s)
    }
}

impl Sidebar {
    fn close_linking(&mut self, focus: Key, cx: &mut Context<Action>) {
        if let Some(page) = self.dock.settings.environments.as_deref_mut() {
            page.linking.close();
            page.poll(cx);
            cx.focus_first_available(vec![focus, OPEN, LIST, REFRESH]);
        }
    }

    fn drop_link(&self, kind: Kind, id: Uuid, cx: &mut Context<Action>) -> bool {
        let Some(host) = self.dock.devices.clone() else {
            return false;
        };
        cx.submit(WORK, move || {
            let result = match kind {
                Kind::Projects => host.unlink_projects(id),
                Kind::Shortcuts => host.unlink_shortcuts(id),
            };
            act(Change::Unlinked(kind, id, result))
        })
    }

    fn linked(&mut self, kind: Kind, wanted: bool, linked: &Linked, cx: &mut Context<Action>) {
        let id = linked.record["credential"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        let saved = &mut self.dock.environments.saved;
        let known = saved.hosts(kind).is_some_and(|hosts| {
            hosts
                .iter()
                .any(|host| host["credential"] == linked.record["credential"])
        });
        if !wanted && !known {
            if let Some(id) = id {
                self.drop_link(kind, id, cx);
            }
            return;
        }
        saved.remember(kind, linked);
        if kind == Kind::Shortcuts && wanted {
            saved.select(id);
        }
        self.schedule_checkpoint(cx, false);
        if let Some(old) = linked.replaced {
            self.drop_link(kind, old, cx);
        }
        if kind == Kind::Shortcuts {
            self.watch_links(cx);
        }
    }

    pub(super) fn edit_linking(&mut self, change: Change, cx: &mut Context<Action>) {
        match change {
            Change::Connected(kind, pending, result) => {
                let page = self.dock.settings.environments.as_deref_mut();
                let current = pending.upgrade();
                let page = page.filter(|page| {
                    current
                        .as_ref()
                        .zip(page.linking.pending.as_ref())
                        .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
                });
                let wanted = page.is_some();
                match (result, page) {
                    (Ok(linked), _) => {
                        self.linked(kind, wanted, &linked, cx);
                        if wanted {
                            self.close_linking(kind.open_key(), cx);
                            cx.announce(kind.words().linked);
                        }
                    }
                    (Err(error), Some(page)) => {
                        page.linking.pending = None;
                        cx.announce(&error);
                        page.linking.error = Some(error);
                        cx.focus(TOKEN);
                    }
                    (Err(_), None) => {}
                }
                return;
            }
            Change::Unlinked(kind, id, result) => {
                let done = result.is_ok();
                let page = self.dock.settings.environments.as_deref_mut();
                let asked = page.filter(|page| {
                    page.linking.pending.is_some()
                        && page
                            .linking
                            .leaving
                            .as_ref()
                            .is_some_and(|l| l.kind == kind && l.sources[l.chosen].id == id)
                });
                let wanted = asked.is_some();
                if let (Some(page), Err(error)) = (asked, result) {
                    page.linking.pending = None;
                    cx.announce(&error);
                    page.linking.error = Some(error);
                    cx.focus(KEEP);
                }
                if done {
                    self.dock.environments.saved.forget(kind, id);
                    if kind == Kind::Shortcuts {
                        self.sync_links();
                    }
                    self.schedule_checkpoint(cx, false);
                    if wanted {
                        self.close_linking(kind.open_key(), cx);
                    }
                }
                return;
            }
            _ => {}
        }
        let Overlay::Settings(origin) = self.dock.overlay else {
            return;
        };
        let Some(page) = self.dock.settings.environments.as_deref() else {
            return;
        };
        let Some(host) = page.links(&self.dock).cloned() else {
            return;
        };
        let kind = match &change {
            Change::Open(kind) | Change::Tunnel(kind, _) => *kind,
            Change::LeaveShortcuts(_) | Change::ViewShortcuts(_) => Kind::Shortcuts,
            _ => page.linking.kind(),
        };
        let can_link = page.can_link(&self.dock, kind);
        if let Change::ViewShortcuts(id) = change {
            if !page.reviewing() {
                self.view_shortcuts(id, origin, cx);
            }
            return;
        }
        if matches!(change, Change::Favorites) {
            if let Some(on) = &mut self.dock.environments.saved.favorites {
                *on = !*on;
                self.schedule_checkpoint(cx, false);
            }
            return;
        }
        if matches!(change, Change::Cancel) {
            let leaving = page.linking.leaving.as_ref().map(|l| l.back);
            let focus = leaving.unwrap_or(kind.open_key());
            return self.close_linking(focus, cx);
        }
        let Some(page) = self
            .dock
            .settings
            .environments
            .as_deref_mut()
            .filter(|_| can_link)
        else {
            return;
        };
        if page.linking.pending.is_some() {
            return;
        }
        let idle = !page.reviewing();
        let tunnel = match &change {
            Change::Tunnel(_, id) => page
                .selected()
                .filter(|h| h.profile.id == *id && h.state == Status::Connected)
                .map(|h| (*id, h.profile.name.clone())),
            _ => None,
        };
        let state = &mut page.linking;
        match change {
            Change::Open(_) | Change::Tunnel(..) if idle => {
                if matches!(change, Change::Tunnel(..)) && tunnel.is_none() {
                    return;
                }
                cx.focus(if tunnel.is_some() { TOKEN } else { ADDRESS });
                state.form = Some(Form {
                    kind,
                    tunnel,
                    address: String::new(),
                    token: SecretText::default(),
                });
            }
            Change::Address(value) => {
                if let Some(form) = &mut state.form {
                    form.address = value;
                    state.error = None;
                }
            }
            Change::Token(value) => {
                if let Some(form) = &mut state.form {
                    form.token = value;
                    state.error = None;
                }
            }
            Change::Next if state.form.is_some() => cx.focus(TOKEN),
            Change::Connect => {
                let Some(form) = state.form.as_ref().filter(|f| !f.token.is_empty()) else {
                    return;
                };
                let request = LinkRequest {
                    address: match &form.tunnel {
                        Some((id, _)) => Address::Tunnel(*id),
                        None => Address::Https(form.address.trim().to_owned()),
                    },
                    token: form.token.clone(),
                };
                let owner = Arc::new(());
                let weak = Arc::downgrade(&owner);
                if cx.submit(WORK, move || {
                    let result = match kind {
                        Kind::Projects => host.link_projects(request, weak.clone()),
                        Kind::Shortcuts => host.link_shortcuts(request, weak.clone()),
                    };
                    act(Change::Connected(kind, weak, result))
                }) {
                    state.pending = Some(owner);
                    state.error = None;
                } else {
                    cx.announce("Wait for the other link change to finish.");
                }
            }
            Change::Leave if idle => {
                let sources = Kind::Projects.sources(host.as_ref());
                if !sources.is_empty() {
                    state.leaving = Some(Leaving {
                        kind: Kind::Projects,
                        sources,
                        chosen: 0,
                        back: LEAVE,
                    });
                    cx.focus(KEEP);
                }
            }
            Change::LeaveShortcuts(id) if idle => {
                let sources = kind.sources(host.as_ref());
                if let Some(at) = sources.iter().position(|s| s.id == id) {
                    state.leaving = Some(Leaving {
                        kind,
                        sources: Arc::new([sources[at].clone()]),
                        chosen: 0,
                        back: shortcuts::leave_key(at),
                    });
                    cx.focus(KEEP);
                }
            }
            Change::Choose(at) => {
                if let (Some(leaving), Ok(at)) = (&mut state.leaving, usize::try_from(at)) {
                    if at < leaving.sources.len() {
                        leaving.chosen = at;
                        state.error = None;
                    }
                }
            }
            Change::Unlink => {
                let Some(leaving) = &state.leaving else {
                    return;
                };
                let id = leaving.sources[leaving.chosen].id;
                if self.drop_link(kind, id, cx) {
                    if let Some(page) = self.dock.settings.environments.as_deref_mut() {
                        page.linking.pending = Some(Arc::new(()));
                        page.linking.error = None;
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests;
