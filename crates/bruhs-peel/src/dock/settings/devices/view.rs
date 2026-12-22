use super::*;
fn name(policy: DeviceAccessPolicy) -> &'static str {
    DeviceAccessPolicy::CHOICES
        .iter()
        .find(|(key, _)| *key == policy.key())
        .map_or("Unavailable", |(_, title)| *title)
}
fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into()).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}
fn control(key: Key, title: impl Into<String>, change: Change) -> View<Action> {
    button(key, title.into(), action_for(change)).height(34)
}
fn device_item(id: u64, d: &Device) -> Item {
    let platform = match d.platform {
        DevicePlatform::Ios => "Apple simulator",
        DevicePlatform::Android => "Android device",
    };
    let status = match d.state.as_str() {
        "device" => "Connected",
        "Booted" => "Running",
        "Shutdown" => "Stopped",
        other => other,
    };
    Item::new(id, d.name.as_str()).detail(format!("{platform} · {} · {status}", d.id))
}

impl Page {
    pub(super) fn rebuild(&mut self, cx: &mut Context<Action>) {
        self.first += self.rows.items().len() as u64 + 1;
        self.selection = None;
        let mut items = Vec::new();
        let focus = match self.screen {
            Screen::Local => {
                if let Some(inventory) = self.inventory() {
                    for d in &inventory.devices {
                        items.push(device_item(self.first + items.len() as u64, d));
                    }
                }
                if items.is_empty() {
                    ACCESS
                } else {
                    LIST
                }
            }
            Screen::Remote => {
                if let Some(pool) = self.pool() {
                    for h in &pool.hosts {
                        items.push(
                            Item::new(self.first + items.len() as u64, h.label.as_str())
                                .detail(h.origin.as_str()),
                        );
                    }
                    for l in &pool.active_leases {
                        items.push(
                            Item::new(self.first + items.len() as u64, l.device_id.as_str())
                                .detail(format!("Lease · {} · {}", l.host_label, l.thread_id)),
                        );
                    }
                }
                if items.is_empty() {
                    POLICY
                } else {
                    POOL
                }
            }
            Screen::Policy => {
                let selected = self.pool().map(|p| p.policy.key());
                for (key, title) in DeviceAccessPolicy::CHOICES {
                    let mark = if Some(*key) == selected { "✓ " } else { "" };
                    items.push(Item::new(
                        self.first + items.len() as u64,
                        format!("{mark}{title}"),
                    ));
                }
                "device-policy-options"
            }
            Screen::Add => "device-label",
        };
        self.rows = Rows::new(items)
            .expect("unique device selection ids")
            .with_tooltips()
            .with_cells(52, |item, theme| {
                let main = label("device-name", item.label.as_ref()).height(20);
                if let Some(detail) = &item.detail {
                    column([
                        main,
                        label("device-description", detail.as_ref())
                            .control_style(ControlStyle {
                                text: theme.secondary,
                                ..Default::default()
                            })
                            .height(18),
                    ])
                    .gap(2)
                    .padding_xy(10, 6)
                } else {
                    column([main]).padding_xy(10, 16)
                }
            });
        cx.focus_first_available(vec![focus, "device-refresh", "settings-devices"]);
    }
    fn list(&self, key: Key, title: &str) -> View<Action> {
        list_box(key, title, self.rows.clone(), |id| {
            action_for(Change::Choose(id))
        })
        .initial_selection(self.first)
        .wrap_navigation()
        .height(176)
    }
    fn local(&self, parts: &mut Vec<View<Action>>, sidebar: &Sidebar, writable: bool) {
        if sidebar.has_linked_projects() {
            parts.push(heading("device-sources", "Device sources").height(28));
            parts.push(button("linked-projects", "Linked projects", links::start()).height(34));
        }
        let labs = sidebar.dock.simlock_hosts;
        let granted = self.grant().is_some();
        let ready = writable && self.loaded.is_some();
        let title = &sidebar.threads[&sidebar.current].title;
        parts.push(heading("device-access-title", "Agent device access").height(28));
        parts.push(note("device-detail",format!("For “{title}” on this computer. Access ends when revoked or when the host restarts.")).height(46));
        parts.push(
            control(
                ACCESS,
                if granted {
                    "Revoke access…"
                } else {
                    "Allow access…"
                },
                Change::Grant,
            )
            .enabled(ready),
        );
        parts.push(heading("device-local", "Local devices").height(28));
        parts.push(
            control(
                SCAN,
                if self.inventory().is_some() {
                    "Scan again"
                } else {
                    "Scan for local devices"
                },
                Change::Scan,
            )
            .enabled(granted && ready),
        );
        let status = if !granted {
            "Allow device access to scan."
        } else if self.inventory().is_none() {
            "Find Apple simulators and Android devices."
        } else if self.rows.items().is_empty() {
            "No devices found. Connect an Android device or install a simulator."
        } else {
            "Choose a device to review available power controls."
        };
        parts.push(note("device-scan-state", status).height(42));
        if let Some(inventory) = self.inventory() {
            if !self.rows.items().is_empty() {
                parts.push(self.list(LIST, "Local devices"));
                if let Some((verb, _)) = self
                    .selection
                    .and_then(|i| inventory.devices.get(i))
                    .and_then(power)
                {
                    parts.push(
                        control("device-power", format!("{verb} device…"), Change::Power)
                            .enabled(ready),
                    );
                }
            }
            for (key, diagnostic) in ["device-diagnostic-apple", "device-diagnostic-android"]
                .into_iter()
                .zip(&inventory.diagnostics)
            {
                parts.push(note(key, diagnostic).height(54));
            }
        }
        if self.remote_enabled(labs) {
            parts.push(heading("device-remote", "Remote devices").height(28));
            if let Some(pool) = self.pool() {
                parts.push(control(
                    "device-manage",
                    format!(
                        "Simlock · Hosts ({}) · Leases ({})",
                        pool.hosts.len(),
                        pool.active_leases.len()
                    ),
                    Change::Manage,
                ));
            } else if let Some(Err(error)) = self.loaded.as_deref().map(|l| &l.pool) {
                parts.push(note("device-pool-error", error).height(48));
            }
        }
    }
    fn remote(&self, parts: &mut Vec<View<Action>>, writable: bool) {
        let Some(pool) = self.pool() else { return };
        parts.push(heading("device-remote", "Remote devices").height(28));
        parts.push(note("device-policy-note","The Simlock policy applies to the whole pool. Turning it off releases all active leases.").height(48));
        parts.push(
            control(
                POLICY,
                format!("Simlock access · {}", name(pool.policy)),
                Change::Policy,
            )
            .enabled(writable),
        );
        parts.push(heading("device-hosts", "Hosts and leases").height(28));
        parts.push(control("device-add", "Add Simlock host", Change::Add).enabled(writable));
        if !self.rows.items().is_empty() {
            parts.push(self.list(POOL, "Simlock hosts and active leases"));
            if let Some(index) = self.selection {
                if index < pool.hosts.len() {
                    parts.push(
                        row([
                            control("device-probe", "Test…", Change::Probe).enabled(writable),
                            control("device-remove", "Remove…", Change::Remove).enabled(writable),
                        ])
                        .gap(8)
                        .height(34),
                    );
                } else {
                    parts.push(
                        control("device-release", "Release lease…", Change::Release)
                            .enabled(writable),
                    );
                }
            }
        }
    }
    pub(in crate::dock::settings) fn view(&self, sidebar: &Sidebar) -> View<Action> {
        if let Some(page) = &self.links {
            return page.view(sidebar.linked_send_shortcut());
        }
        let writable = self.allowed(sidebar);
        if self.pending.is_some() {
            return note("device-loading", "Checking device access…").height(48);
        }
        let mut parts = Vec::new();
        if let Some((_, text)) = &self.plan {
            parts.push(heading("device-review-title", "Review device action").height(32));
            let mut body = peel::TextBuffer::default();
            body.push(&bruhs_models::secrets::review_text(text));
            parts.push(
                peel::document(
                    "device-review",
                    "Device action",
                    body.snapshot().start_at_top(true),
                )
                .height(144),
            );
            parts.push(
                row([
                    control("device-back", "Cancel", Change::Back),
                    control("device-confirm", "Confirm", Change::Confirm).enabled(writable),
                ])
                .height(34)
                .gap(10),
            );
            return column(parts).gap(10);
        }
        if !writable {
            parts.push(
                note(
                    "device-read-only",
                    "Select a writable local thread to change device access.",
                )
                .height(44),
            );
        }
        if let Some(error) = &self.error {
            parts.push(note("device-error", error).height(48));
        } else if let Some(message) = self.loaded.as_deref().and_then(|l| l.message.as_ref()) {
            parts.push(note("device-status", message).height(40));
        }
        if !matches!(self.screen, Screen::Local) {
            parts.push(control("device-back", "Back", Change::Back).width(78));
        }
        match self.screen {
            Screen::Local => self.local(&mut parts, sidebar, writable),
            Screen::Remote => self.remote(&mut parts, writable),
            Screen::Policy => {
                parts.push(heading("device-policy-title", "Simlock access").height(26));
                parts.push(
                    list_box(
                        "device-policy-options",
                        "Simlock access",
                        self.rows.clone(),
                        |i| action_for(Change::SelectPolicy(i)),
                    )
                    .initial_selection(self.first)
                    .height(218),
                );
            }
            Screen::Add => {
                parts.push(heading("device-add-title", "Add a Simlock host").height(28));
                parts.push(label("device-name-label", "Host label").height(20));
                parts.push(
                    input("device-label", "Simlock host label", &self.label, |text| {
                        action_for(Change::Label(text))
                    })
                    .height(34),
                );
                parts.push(label("device-origin-label", "Gateway origin").height(20));
                parts.push(
                    input("device-origin", "Gateway origin", &self.origin, |text| {
                        action_for(Change::Origin(text))
                    })
                    .height(34),
                );
                parts.push(
                    note(
                        "device-example",
                        "Enter an HTTP or HTTPS origin such as https://lab.example:8443.",
                    )
                    .height(44),
                );
                parts.push(control("device-save", "Review host", Change::Save).enabled(writable));
            }
        }
        if matches!(self.screen, Screen::Local | Screen::Remote) {
            parts.push(control(
                "device-refresh",
                "Refresh permissions",
                Change::Refresh,
            ));
        }
        column(parts).gap(8)
    }
}
