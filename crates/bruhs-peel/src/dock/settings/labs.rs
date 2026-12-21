use super::*;

const GUEST: Key = "labs-enable-guest-links";
const SUGGEST: Key = "labs-enable-suggestions";
const HOSTS: Key = "labs-enable-simlock-hosts";
const REUSE: Key = "labs-toggle-worktree-reuse";
const JOB: Key = "labs-reuse-request";

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(crate) struct Flags {
    pub(crate) guest_links: bool,
    pub(crate) simlock_hosts: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Self {
            guest_links: true,
            simlock_hosts: false,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) flags: Option<Flags>,
    pub(crate) suggestions: Option<bool>,
    pub(crate) suggestion_model: Option<String>,
    reuse: Option<bool>,
    busy: bool,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct Page {
    confirm: bool,
}

#[derive(Clone)]
pub(crate) enum Change {
    Guests,
    Suggestions,
    Hosts,
    ManageHosts,
    Reuse,
    Keep,
    Remove,
    Result(Result<bool, String>),
}

fn act(c: Change) -> Action {
    edit(Edit::Labs(c))
}

impl Sidebar {
    fn labs_writable(&self) -> bool {
        self.live
            .as_ref()
            .is_some_and(|live| !live.read_only_store())
            && self.dock.maintenance.loaded
    }

    pub(super) fn open_labs(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            labs: Some(Page::default()),
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        if self.labs_writable() {
            self.reuse_worktrees(None, cx);
        }
        cx.focus_first_available(vec![GUEST, SUGGEST, REUSE, "settings-labs"]);
    }

    fn reuse_worktrees(&mut self, desired: Option<bool>, cx: &mut Context<Action>) {
        let labs = &mut self.dock.labs;
        let Some(host) = self.dock.maintenance.host.clone().filter(|_| !labs.busy) else {
            return;
        };
        labs.busy = true;
        labs.error = None;
        cx.latest(JOB, move || {
            act(Change::Result(host.worktree_reuse(desired)))
        });
    }

    pub(super) fn edit_labs(&mut self, change: Change, cx: &mut Context<Action>) {
        let active =
            matches!(self.dock.overlay, Overlay::Settings(_)) && self.dock.settings.labs.is_some();
        if matches!(change, Change::ManageHosts) {
            if let Overlay::Settings(origin) = self.dock.overlay {
                if active
                    && self.dock.simlock_hosts
                    && self.devices_available()
                    && self.dock.settings.labs.as_ref().is_some_and(|p| !p.confirm)
                {
                    self.open_simlock_settings(origin, cx);
                }
            }
            return;
        }
        let writable = self.labs_writable();
        let labs = &mut self.dock.labs;
        if let Change::Result(result) = change {
            if !labs.busy {
                return;
            }
            labs.busy = false;
            labs.reuse = result.as_ref().ok().copied();
            labs.error = result.err();
            if let Some(message) = labs.error.as_deref().filter(|_| active) {
                cx.announce(message);
            }
            return;
        }
        if !active || !writable {
            return;
        }
        let Some(page) = &mut self.dock.settings.labs else {
            return;
        };
        if page.confirm {
            match change {
                Change::Remove if !labs.busy && labs.reuse == Some(true) => {
                    page.confirm = false;
                    self.reuse_worktrees(Some(false), cx);
                    cx.focus(GUEST);
                }
                Change::Keep => {
                    page.confirm = false;
                    cx.focus(REUSE);
                }
                _ => {}
            }
            return;
        }
        match change {
            Change::Guests => {
                let Some(p) = labs.flags.as_mut() else {
                    return;
                };
                p.guest_links = !p.guest_links;
            }
            Change::Suggestions => {
                let Some(on) = labs.suggestions.as_mut() else {
                    return;
                };
                *on = !*on;
                self.dismiss_prediction(cx);
            }
            Change::Hosts if labs.flags.is_some() => {
                self.dock.simlock_hosts = !self.dock.simlock_hosts
            }
            Change::Reuse if !labs.busy && self.dock.maintenance.host.is_some() => {
                if labs.reuse == Some(true) {
                    page.confirm = true;
                    cx.focus("labs-keep-copies");
                } else {
                    let desired = labs.reuse.map(|_| true);
                    self.reuse_worktrees(desired, cx);
                }
                return;
            }
            _ => return,
        }
        self.schedule_checkpoint(cx, false);
    }
}

fn note(key: Key, message: impl Into<String>) -> View<Action> {
    label(key, message.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(48)
}

fn setting(
    keys: [Key; 3],
    title: Key,
    help: Key,
    value: Option<bool>,
    enabled: bool,
    change: Change,
) -> View<Action> {
    let theme = appearance::theme();
    let switch = appearance::controls().switch(
        keys[0],
        title,
        (value.unwrap_or(false), enabled && value.is_some()),
        act(change),
        theme.surface,
        theme.window,
    );
    let help = if value.is_some() {
        help
    } else {
        "These settings use an unsupported format. They’ve been left unchanged."
    };
    row([
        column([
            label(keys[1], title)
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: theme.body,
                    ..Default::default()
                })
                .height(32),
            note(keys[2], help),
        ])
        .gap(0),
        switch.height(36),
    ])
    .padding_xy(14, 8)
    .gap(12)
    .center_items()
    .height(96)
    .background(theme.surface)
    .corner_radius(12)
}

impl Page {
    pub(super) fn back(&self) -> Option<Action> {
        self.confirm.then(|| act(Change::Keep))
    }
    pub(super) fn view(&self, sidebar: &Sidebar) -> View<Action> {
        let state = &sidebar.dock.labs;
        let enabled = sidebar.labs_writable();
        if self.confirm {
            return column([
                heading("labs-remove-title","Turn off worktree file reuse?").height(32),
                note("labs-remove-help","Bruhs will delete cached copies of worktree files. Your working files stay in place."),
                row([button("labs-keep-copies","Cancel",act(Change::Keep)),
                    button("labs-remove-copies","Delete copies",act(Change::Remove)).enabled(enabled && !state.busy)
                ]).gap(8).height(34)
            ]).gap(12);
        }
        let mut rows = vec![heading("labs-title", "Experimental features").height(26)];
        if !enabled {
            rows.push(note(
                "labs-readonly",
                "Labs settings are read only in this window.",
            ));
        }
        rows.push(setting(
            [GUEST, "labs-guest-links", "labs-guest-info"],
            "Guest links",
            "Guests can follow a thread in their browser. You approve their messages.",
            state.flags.map(|p| p.guest_links),
            enabled,
            Change::Guests,
        ));
        rows.push(setting(
            [SUGGEST, "labs-suggest-next", "labs-suggest-info"],
            "Suggest next prompt",
            "Press Tab to accept a suggested follow-up.",
            state.suggestions,
            enabled,
            Change::Suggestions,
        ));
        rows.push(setting(
            [HOSTS, "labs-simlock-hosts", "labs-simlock-info"],
            "Simlock device hosts",
            "Lease simulators and emulators from your Simlock pool.",
            state.flags.map(|_| sidebar.dock.simlock_hosts),
            enabled,
            Change::Hosts,
        ));
        if sidebar.dock.simlock_hosts && sidebar.devices_available() {
            let title = if sidebar.dock.simlock_configured {
                "Manage hosts"
            } else {
                "Set up hosts"
            };
            rows.push(
                button("labs-set-up-simlock-hosts", title, act(Change::ManageHosts)).height(36),
            );
        }
        if enabled && sidebar.dock.maintenance.host.is_some() {
            if let Some(error) = &state.error {
                rows.push(note("labs-error", error));
                rows.push(
                    button(REUSE, "Retry worktree file reuse", act(Change::Reuse)).height(36),
                );
            } else if state.busy {
                rows.push(note("labs-progress", "Updating worktree file reuse…"));
            } else if let Some(reuse) = state.reuse {
                rows.push(setting(
                    [REUSE, "labs-worktree-reuse", "labs-worktree-info"],
                    "Reuse worktree files",
                    "Start new worktrees from cached copies. Turning this off deletes the copies.",
                    Some(reuse),
                    enabled,
                    Change::Reuse,
                ));
            }
        }
        column(rows).gap(10)
    }
}
