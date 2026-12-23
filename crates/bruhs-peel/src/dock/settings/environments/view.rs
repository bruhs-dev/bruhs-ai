use super::*;
use crate::dock::settings::parts::{
    button_row, buttons, card, content, field as entry, icon_button, inset, note, page, page_style,
    small, tinted, Setting, Style, CONTROL_WIDTH, FIELD_HEIGHT, SMALL,
};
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
type Row = (View<Action>, u16);

fn control(key: Key, name: &str, (change, enabled): (Change, bool), s: &Style) -> Row {
    small(key, name, (act(change), enabled), ButtonStyle::Outline, s)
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
            "Only connect to a host you trust.",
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
                (Change::Cancel, !self.saving),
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
                (Change::Cancel, !self.saving),
                s,
            ),
            control(
                "environment-confirm",
                "Remove",
                (Change::Confirm(host.profile.id), !self.saving),
                s,
            ),
        ]));
        rows
    }

    fn selected_controls(&self, host: &Host, rows: &mut Vec<Row>, s: &Style) {
        let p = &host.profile;
        let action = |key, name, op| control(key, name, (Change::Act(p.id, op), !self.saving), s);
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
        let actions = match host.state {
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
        let add = if self.saving {
            small(
                "environment-add",
                title,
                (act(Change::Add), false),
                ButtonStyle::Primary,
                s,
            )
        } else {
            let width = Controls::small_width(title, true) + 4;
            let plus = tinted(icons::PLUS, Rgb::from_hex(palette.surface[0]));
            let add = appearance::controls().small_button(
                "environment-add",
                title,
                Some(plus),
                act(Change::Add),
                ButtonStyle::Primary,
                s.fill,
            );
            (add.width(width).height(SMALL), width)
        };
        buttons(vec![(refresh, 24), add])
    }

    fn remotes(&self, s: &Style) -> Vec<Row> {
        let heading = |description, control: Option<Row>| {
            let (control, width) = control.map_or((None, 0), |(view, width)| (Some(view), width));
            Setting::new(
                ("environment-title", "environment-empty"),
                "Remote environments",
                description,
            )
            .view(control, (width, SMALL), s)
        };
        if self.unavailable {
            return vec![
                heading("", None),
                note(
                    "environment-unavailable",
                    "Manage SSH environments on the local owner computer.",
                    s,
                ),
            ];
        }
        let mut rows = Vec::new();
        if self.loaded {
            let description = if self.hosts.is_empty() {
                "Add an SSH alias or user@host to forward a remote task port to this computer."
            } else {
                ""
            };
            rows.push(heading(description, Some(self.title_controls(s))));
        } else if self.error.is_some() {
            let retry = control(REFRESH, "Retry", (Change::Refresh, true), s);
            rows.push(heading("", Some(retry)));
        } else {
            rows.push(heading("", None));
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
            self.selected_controls(host, &mut rows, s);
        }
        rows
    }

    pub(in crate::dock::settings) fn view(&self, dock: &Dock, width: f64) -> View<Action> {
        let s = &page_style(width);
        if let Some(form) = &self.editing {
            return page(vec![card(self.form(form, s), s)]);
        }
        if let Some(host) = &self.deleting {
            return page(vec![card(self.removal(host, s), s)]);
        }
        let mut parts = Vec::new();
        if Offered::of(dock).has(SHARING) {
            let (sharing, width) = small(
                "environment-sharing",
                "Sharing & access",
                (edit(Edit::Section(SHARING)), true),
                ButtonStyle::Outline,
                s,
            );
            parts.push(card(
                vec![Setting::new(
                    ("environment-local-title-row", "environment-local-detail"),
                    "This computer",
                    "",
                )
                .view(Some(sharing), (width, SMALL), s)],
                s,
            ));
        }
        parts.push(card(self.remotes(s), s));
        page(parts)
    }
}
