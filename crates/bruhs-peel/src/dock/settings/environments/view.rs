use super::linking::Kind;
use super::*;
use crate::dock::settings::parts::{
    button_row, buttons, card, choices, content, dropdown, field as entry, icon_button, inset,
    note, page, page_style, small, tinted, unnamed, Setting, Style, CONTROL_WIDTH, FIELD_HEIGHT,
    ROW_INSET, SELECT_HEIGHT, SMALL,
};
use crate::dock::settings::voice::{heading, TITLE_LINE};
use bruhs_ui::controls::{ButtonStyle, Controls};

fn status(state: Status) -> &'static str {
    match state {
        Status::Connecting => "Connecting",
        Status::Disconnecting => "Disconnecting",
        Status::Connected => "Connected",
        Status::Disconnected => "Disconnected",
        Status::Interrupted => "Interrupted",
        Status::Failed => "Failed",
    }
}
pub(super) fn rows(hosts: &[Host], keys: &[u64]) -> Rows {
    Rows::new(hosts.iter().zip(keys).map(|(h, &key)| {
        let p = &h.profile;
        Item::new(key, p.name.as_str()).detail(format!("{}  {}", status(h.state), p.host))
    }))
    .expect("unique environment row keys")
}
const SHARING_GAP: u16 = 8;
const ACCESS_INSET: u16 = 9;
const ACCESS_ICON: u16 = 12;
const HEADING_ICON: u16 = 14;

pub(super) type Row = (View<Action>, u16);

pub(super) fn control(key: Key, name: &str, action: (Action, bool), s: &Style) -> Row {
    small(key, name, action, ButtonStyle::Outline, s)
}
fn field<const I: usize>(text: String) -> Action {
    act(Change::Field(I, text))
}
impl Page {
    fn form(&self, form: &Form, s: &Style) -> Vec<Row> {
        let actions: [fn(String) -> Action; 6] = [
            field::<0>, field::<1>, field::<2>, field::<3>, field::<4>, field::<5>,
        ];
        let title = if form.original.is_some() {
            "Edit environment"
        } else {
            "Add SSH environment"
        };
        let mut rows = vec![Setting::new(
            ("environment-editor", "environment-editor-detail"),
            title,
            "Add an SSH alias or user@host to forward a remote task port to this computer. Only connect to a host you trust.",
        )
        .view(None, (0, 0), s)];
        for (i, (key, title, name)) in FIELDS.iter().copied().enumerate() {
            let submit = if i == 5 {
                act(Change::Save)
            } else {
                act(Change::Next(i + 1))
            };
            let editor = entry(key, (name, name), &form.fields[i], actions[i], s)
                .on_submit(submit)
                .on_cancel(act(Change::Cancel))
                .enabled(!self.saving);
            rows.push(Setting::new((title, title), name, "").view(
                Some(editor),
                (CONTROL_WIDTH.min(content(s)), FIELD_HEIGHT),
                s,
            ));
        }
        if let Some(error) = &self.error {
            rows.push(note("environment-editor-error", error, s));
        }
        rows.push(button_row(vec![
            small(
                "environment-save",
                "Save",
                (act(Change::Save), !self.saving),
                ButtonStyle::Primary,
                s,
            ),
            control(
                "environment-cancel",
                "Cancel",
                (act(Change::Cancel), !self.saving),
                s,
            ),
        ]));
        rows
    }

    fn removal(&self, host: &Host, s: &Style) -> Vec<Row> {
        let place = format!("{} ({})", host.profile.name, host.profile.host);
        let mut rows = vec![Setting::new(
            ("environment-review", "environment-review-name"),
            "Remove environment?",
            &place,
        )
        .view(None, (0, 0), s)];
        if let Some(error) = &self.error {
            rows.push(note("environment-delete-error", error, s));
        }
        rows.push(button_row(vec![
            control(
                "environment-keep",
                "Keep",
                (act(Change::Cancel), !self.saving),
                s,
            ),
            control(
                "environment-confirm",
                "Remove",
                (act(Change::Confirm(host.profile.id)), !self.saving),
                s,
            ),
        ]));
        rows
    }

    fn selected_controls(&self, host: &Host, dock: &Dock, rows: &mut Vec<Row>, s: &Style) {
        let p = &host.profile;
        let action =
            |key, name, op| control(key, name, (act(Change::Act(p.id, op)), !self.saving), s);
        rows.push(note(
            "environment-address",
            &format!(
                "{} ({}:{})\nLocal port {} → remote task port {}",
                p.name, p.host, p.ssh_port, p.local_port, p.remote_port
            ),
            s,
        ));
        if let Some(error) = &host.error {
            rows.push(note("environment-host-error", error, s));
        }
        let mut actions = match host.state {
            Status::Disconnecting => return,
            Status::Connected => vec![
                action(
                    "environment-disconnect",
                    "Disconnect",
                    Operation::Disconnect,
                ),
                action("environment-open", "Open in browser", Operation::Open),
            ],
            Status::Connecting => vec![action(
                "environment-disconnect",
                "Disconnect",
                Operation::Disconnect,
            )],
            _ => vec![
                action("environment-connect", "Connect", Operation::Connect),
                action("environment-edit", "Edit", Operation::Edit),
                action("environment-remove", "Remove…", Operation::Remove),
            ],
        };
        if host.state == Status::Connected {
            for (kind, key, title) in [
                (Kind::Projects, "environment-link-tunnel", "Link projects"),
                (
                    Kind::Shortcuts,
                    "environment-link-tunnel-shortcuts",
                    "Link keybindings",
                ),
            ] {
                if self.can_link(dock, kind) {
                    let link = act(Change::Linking(super::linking::Change::Tunnel(kind, p.id)));
                    actions.push(control(key, title, (link, !self.saving), s));
                }
            }
        }
        rows.push(button_row(actions));
    }

    fn title_controls(&self, s: &Style) -> Row {
        let title = "Add SSH remote";
        let palette = appearance::prose().palette;
        let refresh = icon_button(
            REFRESH,
            ("Refresh", icons::REFRESH),
            s.icon,
            act(Change::Refresh),
        )
        .height(SMALL)
        .enabled(!self.saving);
        let refresh = (refresh, 24);
        let add = if self.saving {
            small(
                "environment-add",
                title,
                (act(Change::Add), false),
                ButtonStyle::Primary,
                s,
            )
        } else {
            let width = Controls::small_width_with_icon(title, HEADING_ICON);
            let plus = tinted(icons::PLUS, Rgb::from_hex(palette.surface[0]));
            let add = appearance::controls().small_button_with_icon(
                "environment-add",
                title,
                (plus, HEADING_ICON),
                act(Change::Add),
                ButtonStyle::Primary,
                s.fill,
            );
            (add.width(width).height(SMALL), width)
        };
        buttons(if s.stacked.is_some() {
            vec![add, refresh]
        } else {
            vec![refresh, add]
        })
    }

    fn remotes(&self, dock: &Dock, s: &Style) -> Vec<Row> {
        let heading = |control: Option<Row>| {
            let (control, width) = control.map_or((None, 0), |(view, width)| (Some(view), width));
            Setting::new(
                ("environment-title", "environment-empty"),
                "Remote environments",
                "",
            )
            .view(control, (width, SMALL), s)
        };
        if self.unavailable {
            return vec![
                heading(None),
                note(
                    "environment-unavailable",
                    "Manage SSH environments on the local owner computer.",
                    s,
                ),
            ];
        }
        let mut rows = Vec::new();
        if self.loaded {
            rows.push(heading(Some(self.title_controls(s))));
        } else if self.error.is_some() {
            let retry = control(REFRESH, "Retry", (act(Change::Refresh), true), s);
            rows.push(heading(Some(retry)));
        } else {
            rows.push(heading(None));
            rows.push(note("environment-loading", "Checking environments…", s));
        }
        if let Some(error) = &self.error {
            rows.push(note("environment-error", error, s));
        }
        if !self.loaded || self.hosts.is_empty() {
            return rows;
        }
        let height = match self.hosts.len() {
            1 => 76,
            2 => 134,
            _ => 192,
        };
        let key = self
            .hosts
            .iter()
            .position(|h| Some(h.profile.id) == self.selected)
            .map_or(self.keys[0], |i| self.keys[i]);
        let list = list_box(LIST, "Remote environments", self.rows.clone(), |id| {
            act(Change::Select(id))
        })
        .height(height)
        .wrap_navigation()
        .initial_selection(key);
        rows.push(inset(list, height));
        if let Some(host) = self.selected() {
            self.selected_controls(host, dock, &mut rows, s);
        }
        rows
    }

    fn icon(&self, state: &State, s: &Style, rows: &mut Vec<Row>) {
        let Some(current) = state.icon.as_deref() else {
            return;
        };
        let name = "Environment icon";
        let selected = ICON_CHOICES.iter().position(|(id, _)| *id == current);
        let value = selected.map_or(current, |at| ICON_CHOICES[at].1);
        let menu = dropdown(ICON, name, value, act(Change::ChooseIcon), s);
        rows.push(
            Setting::new(("environment-icon", "environment-icon-detail"), name, "").view(
                Some(menu),
                (CONTROL_WIDTH, SELECT_HEIGHT),
                s,
            ),
        );
        if self.choosing {
            let names = ICON_CHOICES.map(|(_, name)| name.to_owned()).to_vec();
            let pick = |at| act(Change::PickIcon(at));
            rows.push(choices((ICONS, name), names, selected, pick, s));
        }
    }

    fn manage_access(s: &Style) -> Row {
        let title = "Manage access";
        let width = Controls::small_width_with_icon(title, HEADING_ICON);
        let manage = button(
            "manage-environment-access",
            title,
            act(Change::ManageAccess),
        )
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: s.text.foreground,
                ..appearance::small_action()
            },
            border: Some(s.field_ring),
            radius: 8,
            leading: true,
            text_padding: Some((ACCESS_INSET, 0)),
            accessory: Some((tinted(icons::EXTERNAL_LINK, s.icon), ACCESS_ICON)),
            preserve_svg_color: true,
            ..Default::default()
        });
        (manage.width(width).height(SMALL), width)
    }

    fn sharing(&self, dock: &Dock, s: &Style) -> Option<Row> {
        let host = dock.environments.host.as_ref();
        let manages = host.is_some_and(|host| host.manages_access());
        let mut rows = self.sharing_rows(dock, s);
        if rows.is_empty() && !manages {
            return None;
        }
        if let Some(error) = &self.access {
            rows.push(note("environment-access-error", error, s));
        }
        if rows.is_empty() {
            rows.push(note(
                "environment-sharing-detail",
                "Choose what other computers can open here.",
                s,
            ));
        }
        let mut title_row = vec![
            spacer().width(ROW_INSET - 1),
            column([
                spacer().exact_height(((f64::from(SMALL) - TITLE_LINE) / 2.).floor()),
                heading("environment-sharing-title", "Sharing", s.text),
            ])
            .gap(0),
        ];
        if manages {
            title_row.push(Self::manage_access(s).0);
        }
        title_row.push(spacer().width(ROW_INSET));
        let title_row = row(title_row).gap(0).height(SMALL);
        let (card, height) = card(rows, s);
        let total = SMALL + SHARING_GAP + height;
        Some((
            column([title_row, spacer().height(SHARING_GAP), card.height(height)])
                .gap(0)
                .height(total),
            total,
        ))
    }

    pub(in crate::dock::settings) fn view(&self, dock: &Dock, width: f64) -> View<Action> {
        let s = &page_style(width);
        if let Some(form) = &self.editing {
            return page(vec![unnamed(card(self.form(form, s), s))]);
        }
        if let Some(rows) = self.linking.editor(s) {
            return page(vec![unnamed(card(rows, s))]);
        }
        if let Some(host) = &self.deleting {
            return page(vec![unnamed(card(self.removal(host, s), s))]);
        }
        let mut parts = Vec::new();
        let mut local = Vec::new();
        if Offered::of(dock).has(SHARING) {
            let (sharing, width) = small(
                "environment-sharing",
                "Sharing & access",
                (edit(Edit::Section(SHARING)), true),
                ButtonStyle::Outline,
                s,
            );
            local.push(
                Setting::new(
                    ("environment-local-title-row", "environment-local-detail"),
                    "This computer",
                    "",
                )
                .view(Some(sharing), (width, SMALL), s),
            );
        }
        self.icon(&dock.environments, s, &mut local);
        if !local.is_empty() {
            parts.push(unnamed(card(local, s)));
        }
        parts.push(unnamed(card(self.remotes(dock, s), s)));
        parts.extend(self.sharing(dock, s).map(unnamed));
        page(parts)
    }
}
