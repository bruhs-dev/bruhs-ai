use super::*;
use bruhs_models::{
    crew::{apps_reason, APPS_NEED_ASK},
    secrets::review_text,
};
use peel::secure_input;

fn note(key: Key, text: impl Into<String>, height: u16) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            ..Default::default()
        })
        .height(height)
}
fn logo(app: &apps::AppConnector, theme: peel::Theme) -> View<()> {
    let mut ink = theme.body;
    if let Some(rgb) = apps::app_logo_rgb(app.id) {
        ink.foreground = Some(Rgb::from_hex(rgb));
    }
    label("plugin-logo", "")
        .control_style(ControlStyle {
            svg: apps::app_logo_svg(app.id).map(str::as_bytes),
            svg_size: Some(24),
            text: ink,
            ..Default::default()
        })
        .width(34)
        .height(32)
}
fn cell(item: &Item, theme: peel::Theme) -> View<()> {
    if item.is_header() {
        return heading("plugin-group", item.label.as_ref())
            .height(26)
            .padding_xy(10, 2);
    }
    let mut parts = vec![];
    if let Some(app) = item.leading.as_deref().and_then(apps::connector) {
        parts.push(logo(app, theme));
    }
    parts.push(
        column([
            label("plugin-title", item.label.as_ref()).height(20),
            label("plugin-detail", item.detail.as_deref().unwrap_or_default())
                .height(18)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    ..Default::default()
                }),
        ])
        .gap(2),
    );
    if let Some(status) = item.trailing.as_deref() {
        parts.push(
            label("plugin-status", status)
                .width(if status == apps::CHANGE_UNFINISHED {
                    164
                } else {
                    108
                })
                .height(24),
        );
    }
    row(parts).center_items().padding_xy(10, 8).gap(8)
}
fn rows(items: Vec<Item>) -> Rows {
    Rows::new(items)
        .expect("unique plugin rows")
        .with_tooltips()
        .with_variable_cells(56, |item| if item.is_header() { 34 } else { 56 }, cell)
}
impl Page {
    pub(super) fn rebuild(&mut self, state: &mut State) {
        self.targets.clear();
        self.agent_keys.clear();
        let Some(listing) = self.listing.as_ref() else {
            return;
        };
        let mut items = vec![];
        let groups = apps::plugin_groups(listing, &self.query, |id| self.tests.get(id).copied());
        for (name, group) in apps::PLUGIN_GROUPS.into_iter().zip(groups) {
            if group.is_empty() {
                continue;
            }
            items.push(Item::new(state.nonce(), name).heading());
            for target in group {
                let (id, account) = match &target {
                    PluginRow::App(app) => (*app, None),
                    PluginRow::Account { app, id } => {
                        (*app, listing.accounts.iter().find(|a| a.id == *id))
                    }
                };
                let Some(app) = apps::connector(id) else {
                    continue;
                };
                let key = state.nonce();
                let mut item = Item::new(key, app.name);
                item.leading = Some(id.into());
                item = if let Some(account) = account {
                    let test = self.tests.get(&account.id).copied();
                    let status =
                        apps::account_trouble(account, test).map_or("Manage", |(status, _)| status);
                    item.detail(apps::app_account_line(app, account, &listing.bruhs))
                        .trailing(status)
                } else {
                    item.detail(app.host).trailing(apps::CONNECT)
                };
                items.push(item);
                self.targets.insert(key, target);
            }
        }
        self.rows = rows(items);
        let mut agents = vec![];
        for (i, bruh) in listing.bruhs.iter().enumerate() {
            let key = state.nonce();
            self.agent_keys.insert(key, i);
            let name = review_text(&bruh.name);
            let mut item = Item::new(key, name.as_str());
            if self.form.is_none() {
                if let Some(account) = self.account() {
                    let on = bruh.apps.contains(&account.id);
                    let hint = if bruh.unavailable.is_some() {
                        APPS_NEED_ASK
                    } else if on {
                        "Has access"
                    } else {
                        "No access"
                    };
                    item = item.detail(hint);
                    if self.grant(i).is_some() {
                        item = item
                            .switch(on)
                            .check_label(format!("Review access for {name}"));
                    }
                }
            } else {
                item = item.detail(if bruh.unavailable.is_some() {
                    APPS_NEED_ASK
                } else {
                    "Only this Bruh"
                });
            }
            agents.push(item);
        }
        self.agents = rows(agents);
    }
    pub(in crate::dock::settings) fn view(&self, state: &State, width: f64) -> View<Action> {
        if self.unavailable {
            return note(
                "plugins-unavailable",
                "Open a writable desktop workspace with the local owner service to manage plugins.",
                74,
            );
        }
        if state.saving || self.loading {
            return note(
                "plugins-busy",
                if state.saving {
                    "Checking the account and refreshing plugins…"
                } else {
                    apps::APPS_LOADING
                },
                56,
            );
        }
        let mut parts = Vec::new();
        if self.selected.is_some() {
            parts.push(
                row([
                    button(
                        BACK,
                        if self.review.is_some() || self.form.is_some() {
                            "Cancel"
                        } else {
                            "Back"
                        },
                        act(Change::Back),
                    )
                    .width(82),
                    heading(
                        "plugin-heading",
                        self.connector().map_or(TITLE, |app| app.name),
                    ),
                ])
                .height(36)
                .center_items(),
            );
        }
        if let Some(message) = self.notice {
            parts.push(note("plugins-notice", message, 44));
        }
        match (&self.listing, self.connector()) {
            (_, None) => {
                parts.push(
                    row([
                        note("plugins-description", apps::APPS_DESCRIPTION, 44),
                        button(REFRESH, "Refresh", act(Change::Refresh))
                            .width(96)
                            .height(34),
                    ])
                    .center_items()
                    .height(44),
                );
                if self.listing.is_some() {
                    parts.push(
                        input(FILTER, apps::APPS_SEARCH, &self.query, |q| {
                            act(Change::Query(q))
                        })
                        .height(34)
                        .navigates(LIST),
                    );
                    if self.rows.items().is_empty() {
                        parts.push(note("plugins-empty", apps::NO_APPS_MATCH, 42));
                    } else {
                        parts.push(
                            list_box(LIST, TITLE, self.rows.clone(), |id| act(Change::Choose(id)))
                                .height(482),
                        );
                    }
                }
            }
            (Some(listing), Some(app)) => {
                let account = self.account();
                if let Some(a) = account.filter(|_| self.form.as_ref().is_none_or(|f| f.replace)) {
                    parts.push(note(
                        "plugin-account",
                        apps::app_account_line(app, a, &listing.bruhs),
                        46,
                    ));
                }
                if let Some(form) = &self.form {
                    self.fields(&mut parts, form, app, listing);
                } else if let Some(a) = account {
                    if let Some((key, review)) = &self.review {
                        let (message, verb) = match review {
                            Review::Disconnect => (
                                apps::disconnect_confirm(&apps::app_account_name(a)),
                                apps::DISCONNECT,
                            ),
                            Review::Grant { index, on } => {
                                let bruh = review_text(&listing.bruhs[*index].name);
                                let account = apps::app_account_name(a);
                                if *on {
                                    (format!("Allow {bruh} to use {account} as you? Actions follow this Bruh’s permission settings."),"Grant access")
                                } else {
                                    (
                                        format!("Remove {bruh}’s access to {account}?"),
                                        "Remove access",
                                    )
                                }
                            }
                        };
                        parts.push(note("plugin-review", message, 86));
                        parts.push(
                            button("plugin-confirm", verb, act(Change::Confirm(*key))).height(34),
                        );
                    } else {
                        self.account_controls(&mut parts, listing, a, width);
                    }
                }
            }
            _ => {}
        }
        column(parts).gap(10)
    }
    fn fields(
        &self,
        parts: &mut Vec<View<Action>>,
        form: &Form,
        app: &apps::AppConnector,
        listing: &AppsListing,
    ) {
        if !form.replace {
            parts.push(
                input("plugin-name", "Account name (optional)", &form.name, |v| {
                    act(Change::Name(v))
                })
                .height(34),
            );
            parts.push(note("plugin-name-hint", apps::APP_NAME_HINT, 38));
            let owner = form
                .agent
                .and_then(|i| listing.bruhs.get(i))
                .map(|b| review_text(&b.name));
            let scope = owner.as_deref().unwrap_or(apps::SCOPE_SHARED);
            parts.push(
                button(
                    "plugin-scope",
                    format!("Used by · {scope}"),
                    act(Change::Scope),
                )
                .height(34)
                .enabled(!listing.bruhs.is_empty()),
            );
            if let Some(agent) = form.agent {
                let mut choices =
                    list_box("plugin-owner", "Choose a Bruh", self.agents.clone(), |id| {
                        act(Change::Agent(id))
                    })
                    .height(136);
                if let Some(item) = self.agents.items().get(agent) {
                    choices = choices.active_row(item.id);
                }
                parts.push(choices);
            }
        }
        parts.push(note("plugin-scopes", app.scopes_hint, 52));
        parts.push(if self.help.is_some() {
            button(
                "plugin-help",
                format!("{} ↗", apps::GET_TOKEN),
                act(Change::Help(form.nonce)),
            )
            .height(34)
        } else {
            note("plugin-help-url", app.token_help_url, 42)
        });
        parts.push(
            secure_input(TOKEN, apps::PARAM_TOKEN, form.nonce, |value| {
                act(Change::Token(value))
            })
            .on_cancel(act(Change::Back))
            .on_submit(act(Change::Submit(form.nonce)))
            .height(34),
        );
        parts.push(
            button(
                "plugin-submit",
                if form.replace {
                    apps::REPLACE_TOKEN
                } else {
                    apps::TEST_AND_CONNECT
                },
                act(Change::Submit(form.nonce)),
            )
            .enabled(!form.token.is_empty())
            .height(36),
        );
    }
    fn account_controls(
        &self,
        parts: &mut Vec<View<Action>>,
        listing: &AppsListing,
        account: &AppAccount,
        width: f64,
    ) {
        let trouble = apps::account_trouble(account, self.tests.get(&account.id).copied());
        let mut test = apps::TEST;
        let mut replace = apps::REPLACE_TOKEN;
        if let Some((message, fix)) = trouble {
            parts.push(note("plugin-attention", message, 28));
            match fix {
                apps::AccountFix::CheckAgain => test = fix.label(),
                apps::AccountFix::Reconnect => replace = fix.label(),
            }
        }
        let actions = [
            button("plugin-test", test, act(Change::Test)).height(34),
            button("plugin-replace", replace, act(Change::Replace)).height(34),
            button("plugin-add", apps::ADD_ACCOUNT, act(Change::Add)).height(34),
            button(
                "plugin-disconnect",
                apps::DISCONNECT,
                act(Change::Disconnect),
            )
            .height(34),
        ];
        parts.push(if width < 530. {
            column(actions).gap(6)
        } else {
            row(actions).height(34).gap(6)
        });
        if account.scope != CredentialScope::Global {
            return;
        }
        parts.push(heading("plugin-grants-title", apps::GRANTS_LABEL).height(28));
        if !apps_ready(listing.protocol) {
            parts.push(note(
                "plugin-grants-blocked",
                apps_reason(Some(listing.protocol))
                    .unwrap_or("Update the service to manage access."),
                58,
            ));
        } else if listing.bruhs.is_empty() {
            parts.push(note("plugin-no-bruhs", apps::NO_BRUHS_FOR_APPS, 44));
        } else {
            parts.push(
                list_box(GRANTS, apps::GRANTS_LABEL, self.agents.clone(), |id| {
                    act(Change::Grant(id))
                })
                .on_check(|id, _| act(Change::Grant(id)))
                .height(216),
            );
        }
    }
}
