use super::*;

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
        Item::new(key, p.name.as_str()).detail(format!("{}  ·  {}", status(h.state), p.host))
    }))
    .expect("unique environment row keys")
}
fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            ..Default::default()
        })
        .height(44)
}
fn control(key: Key, name: &str, change: Change) -> View<Action> {
    button(key, name, act(change)).height(34)
}
fn field<const I: usize>(text: String) -> Action {
    act(Change::Field(I, text))
}
fn controls(parts: Vec<View<Action>>, width: f64) -> View<Action> {
    if width < 410. {
        column(parts).gap(6)
    } else {
        row(parts).gap(8).height(34)
    }
}
impl Page {
    fn form(&self, form: &Form, parts: &mut Vec<View<Action>>, width: f64) {
        let actions: [fn(String) -> Action; 6] = [
            field::<0>, field::<1>, field::<2>, field::<3>, field::<4>, field::<5>,
        ];
        for (i, (key, title, name)) in FIELDS.iter().copied().enumerate() {
            let submit = if i == 5 {
                act(Change::Save)
            } else {
                act(Change::Next(i + 1))
            };
            let editor = input(key, name, &form.fields[i], actions[i])
                .height(32)
                .on_submit(submit)
                .on_cancel(act(Change::Cancel))
                .enabled(!self.saving);
            let caption = label(title, name).height(22);
            parts.push(if width < 480. {
                column([caption, editor]).gap(3).height(57)
            } else {
                row([caption.width(220), editor])
                    .gap(10)
                    .center_items()
                    .height(34)
            });
        }
        if let Some(error) = &self.error {
            parts.push(note("environment-editor-error", error));
        }
        parts.push(controls(
            vec![
                control("environment-save", "Save", Change::Save).enabled(!self.saving),
                control("environment-cancel", "Cancel", Change::Cancel).enabled(!self.saving),
            ],
            width,
        ));
    }

    fn selected_controls(&self, host: &Host, parts: &mut Vec<View<Action>>, width: f64) {
        let p = &host.profile;
        let action =
            |key, name, op| control(key, name, Change::Act(p.id, op)).enabled(!self.saving);
        parts.push(note(
            "environment-address",
            format!(
                "{}  ·  {}:{}\nLocal port {} → remote task port {}",
                p.name, p.host, p.ssh_port, p.local_port, p.remote_port
            ),
        ));
        if let Some(error) = &host.error {
            parts.push(note("environment-host-error", error));
        }
        let buttons = match host.state {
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
        parts.push(controls(buttons, width));
    }

    pub(in crate::dock::settings) fn view(&self, dock: &Dock, width: f64) -> View<Action> {
        let mut parts = vec![];
        if let Some(form) = &self.editing {
            let title = if form.original.is_some() {
                "Edit environment"
            } else {
                "Add SSH environment"
            };
            parts.push(heading("environment-editor", title).height(30));
            self.form(form, &mut parts, width);
        } else if let Some(host) = &self.deleting {
            parts.push(heading("environment-review", "Remove environment?").height(32));
            parts.push(note(
                "environment-review-name",
                format!("{}  ·  {}", host.profile.name, host.profile.host),
            ));
            if let Some(error) = &self.error {
                parts.push(note("environment-delete-error", error));
            }
            parts.push(controls(
                vec![
                    control("environment-keep", "Keep", Change::Cancel).enabled(!self.saving),
                    control(
                        "environment-confirm",
                        "Remove",
                        Change::Confirm(host.profile.id),
                    )
                    .enabled(!self.saving),
                ],
                width,
            ));
        } else {
            let local = heading("environment-local-title-row", "This computer").height(30);
            if Offered::of(dock).has(SHARING) {
                parts.push(controls(
                    vec![
                        local,
                        button(
                            "environment-sharing",
                            "Sharing & access",
                            edit(Edit::Section(SHARING)),
                        )
                        .height(34),
                    ],
                    width,
                ));
            }
            parts.push(heading("environment-title", "Remote environments").height(30));
            if self.unavailable {
                parts.push(note(
                    "environment-unavailable",
                    "Manage SSH environments on the local owner computer.",
                ));
            } else {
                if let Some(error) = &self.error {
                    parts.push(note("environment-error", error));
                }
                if self.loaded {
                    if self.hosts.is_empty() {
                        parts.push(note("environment-empty","Add an SSH alias or user@host to forward a remote task port to this computer."));
                    } else {
                        let list = list_box(LIST, "Remote environments", self.rows.clone(), |id| {
                            act(Change::Select(id))
                        })
                        .height(match self.hosts.len() {
                            1 => 76,
                            2 => 134,
                            _ => 192,
                        })
                        .wrap_navigation();
                        let key = self
                            .hosts
                            .iter()
                            .position(|h| Some(h.profile.id) == self.selected)
                            .map_or(self.keys[0], |i| self.keys[i]);
                        parts.push(list.initial_selection(key));
                        if let Some(host) = self.selected() {
                            self.selected_controls(host, &mut parts, width);
                        }
                    }
                    parts.push(controls(
                        vec![
                            control("environment-add", "Add environment", Change::Add)
                                .enabled(!self.saving),
                            control(REFRESH, "Refresh", Change::Refresh).enabled(!self.saving),
                        ],
                        width,
                    ));
                } else if self.error.is_some() {
                    parts.push(control(REFRESH, "Retry", Change::Refresh));
                } else {
                    parts.push(note("environment-loading", "Checking environments…"));
                }
            }
        }
        column(parts).gap(8)
    }
}
