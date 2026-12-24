//! Link the projects another computer shares, and choose whether they see favorite models.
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
const OPEN: Key = "environment-link";
const LEAVE: Key = "environment-unlink";
const ADDRESS: Key = "environment-link-address";
const TOKEN: Key = "environment-link-token";
const CHOICES: Key = "environment-unlink-choices";
const KEEP: Key = "environment-unlink-keep";
const CONNECT: Key = "environment-link-connect";

/// Sharing choices saved in the desktop's own records. `None` is an unreadable record,
/// which is left alone.
pub(crate) struct Saved {
    pub(crate) favorites: Option<bool>,
    pub(crate) links: Option<Map<String, Value>>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            favorites: Some(false),
            links: Some(Map::new()),
        }
    }
}

impl Saved {
    fn hosts(&mut self) -> Option<&mut Vec<Value>> {
        self.links
            .as_mut()?
            .entry("hosts")
            .or_insert_with(|| json!([]))
            .as_array_mut()
    }

    fn forget(&mut self, id: Uuid) {
        let id = id.to_string();
        if let Some(hosts) = self.hosts() {
            hosts.retain(|host| host["credential"] != id.as_str());
        }
        let runs = self.links.as_mut().and_then(|l| l.get_mut("pending_runs"));
        if let Some(runs) = runs.and_then(Value::as_array_mut) {
            runs.retain(|run| run["host"] != id.as_str());
        }
    }

    fn remember(&mut self, linked: &Linked) {
        if let Some(old) = linked.replaced {
            self.forget(old);
        }
        let id = linked.record["credential"].clone();
        let Some(hosts) = self.hosts() else { return };
        match hosts.iter_mut().find(|host| host["credential"] == id) {
            Some(host) => host.clone_from(&linked.record),
            None => hosts.push(linked.record.clone()),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Favorites,
    Open,
    Tunnel(Uuid),
    Address(String),
    Next,
    Token(SecretText),
    Connect,
    Connected(Weak<()>, Result<Linked, String>),
    Leave,
    Choose(u64),
    Unlink,
    Unlinked(Uuid, Result<(), String>),
    Cancel,
}

fn act(change: Change) -> Action {
    super::act(super::Change::Linking(change))
}

struct Form {
    tunnel: Option<(Uuid, String)>,
    address: String,
    token: SecretText,
}

#[derive(Default)]
pub(super) struct Linking {
    form: Option<Form>,
    leaving: Option<(Arc<[Source]>, usize)>,
    clear: u64,
    pending: Option<Arc<()>>,
    error: Option<String>,
}

impl Linking {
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
        let (sources, chosen) = self.leaving.as_ref()?;
        Some(self.departure(sources, *chosen, s))
    }

    fn form(&self, form: &Form, s: &Style) -> Vec<Row> {
        let idle = self.pending.is_none();
        let cancel = || act(Change::Cancel);
        let mut rows = vec![Setting::new(
            ("environment-link-title", "environment-link-detail"),
            "Link projects",
            "Use a Projects access token issued by the other computer. It is saved in this computer’s keychain and sent only to that computer.",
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
            "Project access token",
            secure_input(TOKEN, "Project access token", self.clear, |value| {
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
                text_padding: Some((10, FIELD_HEIGHT / 2)),
                accessibility_label: Some("Project access token".into()),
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

    fn departure(&self, sources: &[Source], chosen: usize, s: &Style) -> Vec<Row> {
        let idle = self.pending.is_none();
        let place = |source: &Source| format!("{} ({})", source.title, source.address);
        let mut rows = vec![Setting::new(
            ("environment-unlink-title", "environment-unlink-detail"),
            "Disconnect linked projects?",
            "Its access token is removed from this computer. Projects on the other computer stay there.",
        )
        .view(None, (0, 0), s)];
        if sources.len() > 1 {
            rows.push(crate::dock::settings::parts::choices(
                (CHOICES, "Linked computers"),
                sources.iter().map(place).collect(),
                Some(chosen),
                |at| act(Change::Choose(at)),
                s,
            ));
        }
        rows.push(note("environment-unlink-name", &place(&sources[chosen]), s));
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
    /// Linking needs the project service and records this window may write.
    fn links<'a>(&self, dock: &'a Dock) -> Option<&'a Arc<dyn crate::chat::devices::Host>> {
        dock.devices
            .as_ref()
            .filter(|_| !self.unavailable && Offered::of(dock).has(DEVICES))
    }

    pub(super) fn can_link(&self, dock: &Dock) -> bool {
        self.links(dock).is_some() && dock.environments.saved.links.is_some()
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
        if dock.environments.saved.links.is_none() {
            return rows;
        }
        let linked = host.linked_sources().len();
        let count = match linked {
            0 => String::new(),
            1 => "1 computer".to_owned(),
            many => format!("{many} computers"),
        };
        let mut controls = vec![control(OPEN, "Link", (act(Change::Open), true), s)];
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
        rows.push(
            Setting::new(
                ("environment-linked", "environment-linked-detail"),
                "Linked projects",
                &count,
            )
            .view(Some(view), (width, SMALL), s),
        );
        rows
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

    fn drop_link(&self, id: Uuid, cx: &mut Context<Action>) -> bool {
        let Some(host) = self.dock.devices.clone() else {
            return false;
        };
        cx.submit(WORK, move || {
            act(Change::Unlinked(id, host.unlink_projects(id)))
        })
    }

    /// The other computer accepted the token and the keychain holds it. Save the link, or
    /// remove the token again when the person left before it finished.
    fn linked(&mut self, wanted: bool, linked: &Linked, cx: &mut Context<Action>) {
        let id = linked.record["credential"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        let saved = &mut self.dock.environments.saved;
        let known = saved.hosts().is_some_and(|hosts| {
            hosts
                .iter()
                .any(|host| host["credential"] == linked.record["credential"])
        });
        if !wanted && !known {
            if let Some(id) = id {
                self.drop_link(id, cx);
            }
            return;
        }
        saved.remember(linked);
        self.schedule_checkpoint(cx, false);
        if let Some(old) = linked.replaced {
            self.drop_link(old, cx);
        }
    }

    pub(super) fn edit_linking(&mut self, change: Change, cx: &mut Context<Action>) {
        match change {
            Change::Connected(pending, result) => {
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
                        self.linked(wanted, &linked, cx);
                        if wanted {
                            self.close_linking(OPEN, cx);
                            cx.announce("Projects linked.");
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
            Change::Unlinked(id, result) => {
                let done = result.is_ok();
                let page = self.dock.settings.environments.as_deref_mut();
                let asked = page.filter(|page| {
                    page.linking.pending.is_some()
                        && matches!(&page.linking.leaving, Some((s, at)) if s[*at].id == id)
                });
                let wanted = asked.is_some();
                if let (Some(page), Err(error)) = (asked, result) {
                    page.linking.pending = None;
                    cx.announce(&error);
                    page.linking.error = Some(error);
                    cx.focus(KEEP);
                }
                if done {
                    self.dock.environments.saved.forget(id);
                    self.schedule_checkpoint(cx, false);
                    if wanted {
                        self.close_linking(OPEN, cx);
                    }
                }
                return;
            }
            _ => {}
        }
        if !matches!(self.dock.overlay, Overlay::Settings(_)) {
            return;
        }
        let Some(page) = self.dock.settings.environments.as_deref() else {
            return;
        };
        let Some(host) = page.links(&self.dock).cloned() else {
            return;
        };
        let can_link = page.can_link(&self.dock);
        if matches!(change, Change::Favorites) {
            if let Some(on) = &mut self.dock.environments.saved.favorites {
                *on = !*on;
                self.schedule_checkpoint(cx, false);
            }
            return;
        }
        if matches!(change, Change::Cancel) {
            let focus = if page.linking.leaving.is_some() {
                LEAVE
            } else {
                OPEN
            };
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
            Change::Tunnel(id) => page
                .selected()
                .filter(|h| h.profile.id == *id && h.state == Status::Connected)
                .map(|h| (*id, h.profile.name.clone())),
            _ => None,
        };
        let state = &mut page.linking;
        match change {
            Change::Open | Change::Tunnel(_) if idle => {
                if matches!(change, Change::Tunnel(_)) && tunnel.is_none() {
                    return;
                }
                cx.focus(if tunnel.is_some() { TOKEN } else { ADDRESS });
                state.form = Some(Form {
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
                    let result = host.link_projects(request, weak.clone());
                    act(Change::Connected(weak, result))
                }) {
                    state.pending = Some(owner);
                    state.error = None;
                } else {
                    cx.announce("Wait for the other linked project change to finish.");
                }
            }
            Change::Leave if idle => {
                let sources = host.linked_sources();
                if !sources.is_empty() {
                    state.leaving = Some((sources, 0));
                    cx.focus(KEEP);
                }
            }
            Change::Choose(at) => {
                if let (Some((sources, chosen)), Ok(at)) = (&mut state.leaving, usize::try_from(at))
                {
                    if at < sources.len() {
                        *chosen = at;
                        state.error = None;
                    }
                }
            }
            Change::Unlink => {
                let Some((sources, chosen)) = &state.leaving else {
                    return;
                };
                let id = sources[*chosen].id;
                if self.drop_link(id, cx) {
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
