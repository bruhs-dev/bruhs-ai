use super::*;
use bruhs_models::{
    agent_extensions::{UsageCreditChoice, UsageLimitAccount, UsageLimitSnapshot},
    Uuid,
};
mod cards;
mod wide;

/// The desktop usage service owns provider credentials and single-use credit offers.
pub trait LimitHost: Send + Sync {
    /// Subscribe while the token or cost history is open.
    fn watch(&self) -> Option<UsageFeed> {
        None
    }
    /// Discover price destinations and bind reads and edits to those identities.
    fn prices(&self, scope: Option<&[String]>) -> PriceBook;
    /// Load the configured hubs and key sources for the current user.
    fn sources(&self) -> Result<UsageSources, String>;
    /// Read one consistent set of subscription windows for the selected filters.
    fn read(
        &self,
        environment: Option<&str>,
        provider: Option<&str>,
    ) -> Result<UsageLimitSnapshot, String>;
    /// Apply the specific reset offer confirmed by the user.
    fn redeem(&self, handle: Uuid) -> Result<String, String>;
    /// Open a validated provider billing link.
    fn manage(&self, url: &str) -> bool;
}

impl crate::chat::DesktopServices {
    /// Attach the desktop subscription dashboard and account actions.
    #[must_use]
    pub fn with_usage_limits(mut self, host: impl LimitHost + 'static) -> Self {
        self.limits = Some(Arc::new(host));
        self
    }
}

pub(super) const LOAD: Key = "usage-limits-load";
const LIST: Key = "usage-limit-accounts";
const FILTER: Key = "usage-limit-filter";
const DETAIL: Key = "usage-limit-detail";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filter {
    Environment,
    Provider,
}
impl Filter {
    fn key(self) -> Key {
        match self {
            Self::Provider => "usage-limit-provider",
            Self::Environment => "usage-limit-environment",
        }
    }
    fn all(self) -> Key {
        match self {
            Self::Provider => "All providers",
            Self::Environment => "All environments",
        }
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Refresh,
    Loaded(Result<Arc<UsageLimitSnapshot>, String>),
    Select(u64),
    Account(u64, Key),
    Back,
    Filter(Filter),
    Choose(u64),
    Reveal,
    Review,
    Confirm(Uuid),
    Redeemed(Result<String, String>),
    Managed(bool),
}
fn send(change: Change) -> Action {
    edit(Edit::Limits(change))
}
fn short_name(account: &UsageLimitAccount) -> &str {
    let identity = account.email.as_deref().unwrap_or(&account.label);
    identity.split_once('@').map_or(identity, |(name, _)| name)
}

fn now() -> i64 {
    crate::EpochMs::now().as_millis() / 1000
}
#[derive(Default)]
pub(super) struct Limits {
    pub(super) host: Option<Arc<dyn LimitHost>>,
    pub(super) active: bool,
    loading: bool,
    pending: bool,
    confirming: bool,
    revealed: bool,
    pub(super) filter: Option<Filter>,
    choices: Rows,
    next_id: u64,
    provider: Option<String>,
    pub(super) environment: Option<String>,
    providers: Vec<String>,
    environments: Vec<String>,
    data: Option<Arc<UsageLimitSnapshot>>,
    cards: cards::Cards,
    selected: Option<(u64, usize)>,
    origin: Option<Key>,
    message: Option<String>,
    error: Option<String>,
}

impl Usage {
    pub(crate) fn attach_limits(&mut self, host: Option<Arc<dyn LimitHost>>) {
        self.limits.active = host.is_some();
        self.limits.host = host;
    }

    pub(in crate::dock) fn can_close(&self) -> bool {
        !self.limits.pending && !self.sources.saving && !self.prices.saving
    }
    pub(in crate::dock) fn close(&mut self, cx: &mut Context<Action>) {
        self.prices.close(cx);
        self.sources.close(cx);
        self.watch.stop(cx);
        self.history.close(cx);
        cx.cancel(READ);
        self.refreshing = false;
        cx.cancel(LOAD);
        self.limits.loading = false;
        self.limits.leave();
    }
}
impl Limits {
    pub(super) fn invalidate(&mut self) {
        self.cards = Default::default();
        self.data = None;
        self.loading = false;
        self.message = None;
        self.error = None;
    }
    pub(super) fn available(&self) -> bool {
        self.host.is_some()
    }
    pub(super) fn nested(&self) -> bool {
        self.filter.is_some() || self.selected.is_some() || self.pending
    }
    pub(super) fn back(&self) -> Action {
        send(Change::Back)
    }
    pub(super) fn tabs(&self, cost: Option<bool>) -> View<Action> {
        row([
            tab(
                "usage-cost",
                "Cost",
                edit(Edit::Metric(Metric::Cost)),
                cost == Some(true),
            ),
            tab(
                "usage-tokens",
                "Tokens",
                edit(Edit::Metric(Metric::Tokens)),
                cost == Some(false),
            ),
            tab("usage-limits", "Limits", send(Change::Open), cost.is_none()),
            sources::button_view(),
        ])
        .height(34)
    }
    fn leave(&mut self) {
        self.selected = None;
        self.origin = None;
        self.revealed = false;
        self.confirming = false;
        self.filter = None;
        self.message = None;
    }
    pub(super) fn load(&mut self, cx: &mut Context<Action>) {
        if self.pending {
            return;
        }
        let Some(host) = self.host.clone() else {
            return;
        };
        self.loading = true;
        self.error = None;
        self.selected = None;
        self.revealed = false;
        self.confirming = false;
        let env = self.environment.clone();
        let provider = self.provider.clone();
        cx.latest(LOAD, move || {
            send(Change::Loaded(
                host.read(env.as_deref(), provider.as_deref()).map(Arc::new),
            ))
        });
    }
    fn account(&self) -> Option<&UsageLimitAccount> {
        self.data.as_ref()?.accounts.get(self.selected?.1)
    }
    fn offer(&self) -> Option<&UsageCreditChoice> {
        let account = self.account()?;
        account
            .reset
            .as_ref()
            .filter(|offer| account.credits > 0 && (offer.expires == 0 || offer.expires > now()))
    }
    fn open_filter(&mut self, filter: Filter, cx: &mut Context<Action>) {
        let (current, options) = match filter {
            Filter::Environment => (&self.environment, &self.environments),
            Filter::Provider => (&self.provider, &self.providers),
        };
        self.choices = Rows::new(std::iter::once(None).chain(options.iter().map(Some)).map(
            |option| {
                self.next_id += 1;
                let value = option.map_or(filter.all(), String::as_str);
                Item::new(self.next_id, value).trailing(if current.as_ref() == option {
                    "✓"
                } else {
                    ""
                })
            },
        ))
        .expect("distinct choices");
        self.filter = Some(filter);
        cx.focus(FILTER);
    }
    fn select_filter(&mut self, id: u64, cx: &mut Context<Action>) {
        let Some(filter) = self.filter else {
            return;
        };
        let Some(i) = self.choices.position(id) else {
            return;
        };
        let value = (i > 0).then(|| self.choices.items()[i].label.to_string());
        let current = match filter {
            Filter::Provider => &mut self.provider,
            Filter::Environment => &mut self.environment,
        };
        self.filter = None;
        cx.focus(filter.key());
        if *current != value {
            *current = value;
            self.data = None;
            self.cards = Default::default();
            self.message = None;
            self.load(cx);
        }
    }
    pub(super) fn update(&mut self, e: Change, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if self.pending && !matches!(e, Change::Redeemed(_)) {
            return;
        }
        match e {
            Change::Open if !self.active => {
                self.active = true;
                self.load(cx);
                cx.focus("usage-limit-provider");
            }
            Change::Loaded(result) if self.loading => {
                self.loading = false;
                match result {
                    Ok(data) => {
                        if !data.environments.is_empty() {
                            self.environments.clone_from(&data.environments);
                        }
                        if !data.providers.is_empty() {
                            self.providers.clone_from(&data.providers);
                        }
                        self.cards = cards::build(&data, now(), &mut self.next_id);
                        self.data = Some(data);
                        self.error = None;
                    }
                    Err(reason) => {
                        if self.active {
                            cx.announce(&reason);
                        }
                        self.error = Some(reason);
                    }
                }
            }
            Change::Redeemed(result) if self.pending => {
                self.pending = false;
                self.leave();
                let message = result.unwrap_or_else(|err| err);
                cx.announce(&message);
                self.message = Some(message);
                self.data = None;
                self.cards = Default::default();
                self.load(cx);
                cx.focus("usage-limit-provider");
            }
            _ if !self.active => {}
            Change::Managed(false) => {
                self.error = Some("Unable to open the provider page.".into());
            }
            Change::Refresh if !self.loading && !self.nested() => {
                self.message = None;
                self.load(cx);
            }
            Change::Filter(filter) if !self.nested() => self.open_filter(filter, cx),
            Change::Choose(id) => self.select_filter(id, cx),
            Change::Back => {
                if self.confirming {
                    self.confirming = false;
                    cx.focus("usage-limit-review");
                } else if let Some(filter) = self.filter.take() {
                    cx.focus(filter.key());
                } else if let Some((id, _)) = self.selected.take() {
                    self.revealed = false;
                    if let Some(key) = self.origin.take() {
                        cx.focus(key);
                    } else {
                        cx.select(LIST, id);
                        cx.focus(LIST);
                    }
                }
            }
            Change::Select(id) | Change::Account(id, _) if !self.nested() && !self.loading => {
                match self.cards.targets.get(&id) {
                    Some(cards::Target::Account(index)) => {
                        self.origin = match e {
                            Change::Account(_, key) => Some(key),
                            _ => None,
                        };
                        self.selected = Some((id, *index));
                        self.revealed = false;
                        cx.focus("usage-limit-back");
                    }
                    Some(cards::Target::Link(url)) => {
                        let url = url.clone();
                        cx.latest("usage-limit-link", move || {
                            send(Change::Managed(host.manage(&url)))
                        });
                    }
                    None => {}
                }
            }
            Change::Reveal if self.selected.is_some() && !self.confirming => {
                self.revealed = !self.revealed
            }
            Change::Review if self.offer().is_some() && !self.loading && self.error.is_none() => {
                self.confirming = true;
                cx.focus("usage-limit-cancel");
            }
            Change::Confirm(handle) if self.confirming => {
                if self.offer().is_none_or(|offer| offer.handle != handle) {
                    self.confirming = false;
                    self.error = Some("Offer expired. Refresh limits to check again.".into());
                    return;
                }
                self.pending = true;
                cx.latest("usage-limit-redeem", move || {
                    send(Change::Redeemed(host.redeem(handle)))
                });
            }
            _ => {}
        }
    }

    fn details(&self, account: &UsageLimitAccount) -> View<Action> {
        let mut content = vec![];
        let mut text = TextBuffer::default();
        text.push_styled(
            &format!("{} · {}\n", account.provider, short_name(account)),
            appearance::theme().heading,
        );
        if let Some(email) = &account.email {
            text.push(if self.revealed { email } else { "Email hidden" });
            text.push("\n");
        }
        for (label, value) in [
            ("Workspace", account.workspace.clone()),
            ("Plan", account.plan.clone()),
            ("Signed in", account.sign_in_locations()),
            ("Reset credits", account.reset_credit_summary(now())),
        ] {
            if let Some(value) = value {
                text.push(&format!("\n{label}  {value}"));
            }
        }
        text.push(
            self.cards
                .describe(self.selected.expect("account selected").0),
        );
        if account.zero_spend_cap {
            text.push("\n$0 spend cap");
        }
        content.push(document(
            DETAIL,
            "Subscription account",
            text.snapshot().start_at_top(true),
        ));
        if let Some(error) = &self.error {
            content.push(label("usage-limit-warning", error.clone()).height(36));
        }
        if self.confirming {
            if let Some(credit) = &account.reset {
                content.push(
                    label(
                        "usage-limit-prompt",
                        format!(
                            "Use one credit from {} to reset this account’s limits?",
                            credit.hub
                        ),
                    )
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(58),
                );
                content.push(
                    row([
                        button("usage-limit-cancel", "Cancel", self.back()).enabled(!self.pending),
                        button(
                            "usage-limit-confirm",
                            if self.pending {
                                "Resetting…"
                            } else {
                                "Use one credit"
                            },
                            send(Change::Confirm(credit.handle)),
                        )
                        .enabled(!self.pending),
                    ])
                    .height(36),
                );
            }
        } else {
            let mut buttons = vec![button("usage-limit-back", "Back", self.back())];
            if account.email.is_some() {
                buttons.push(button(
                    "usage-limit-email",
                    if self.revealed {
                        "Hide email"
                    } else {
                        "Show email"
                    },
                    send(Change::Reveal),
                ));
            }
            if self.offer().is_some() && self.error.is_none() {
                buttons.push(button(
                    "usage-limit-review",
                    "Reset limits",
                    send(Change::Review),
                ));
            }
            content.push(row(buttons).height(36));
        }
        column(content)
    }
    pub(super) fn view(&self, width: f64) -> View<Action> {
        if let Some(account) = self.account() {
            return self.details(account);
        }
        if let Some(filter) = self.filter {
            return column([
                list_box(FILTER, filter.all(), self.choices.clone(), |id| {
                    send(Change::Choose(id))
                })
                .without_default_selection(),
                prices::menu(
                    button("usage-limit-back", "Back", self.back()),
                    matches!(filter, Filter::Environment),
                ),
            ]);
        }
        self.compact(width)
    }
    fn selectors(&self) -> [View<Action>; 2] {
        let selector = |filter: Filter, value: &Option<String>| {
            let title = value.as_deref().unwrap_or(filter.all());
            button(filter.key(), title.to_owned(), send(Change::Filter(filter))).accessibility(
                format!(
                    "{} · {title}",
                    match filter {
                        Filter::Environment => "Environment",
                        Filter::Provider => "Provider",
                    }
                ),
            )
        };
        [
            selector(Filter::Environment, &self.environment),
            selector(Filter::Provider, &self.provider),
        ]
    }
    fn compact(&self, width: f64) -> View<Action> {
        let mut body = vec![self.tabs(None)];
        let filters = self.selectors();
        let refresh = button(
            "usage-refresh",
            if self.loading {
                "Refreshing…"
            } else {
                "Refresh limits"
            },
            send(Change::Refresh),
        )
        .enabled(!self.loading);
        if width < 530. {
            body.push(row(filters).height(34));
            body.push(refresh.height(34));
        } else {
            body.push(row(filters.into_iter().chain([refresh])).height(34));
        }
        for (key, message) in [
            ("usage-limit-result", &self.message),
            ("usage-limit-error", &self.error),
        ] {
            if let Some(message) = message {
                body.push(
                    label(key, message.clone())
                        .control_style(ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(42),
                );
            }
        }
        if self.data.is_some() {
            if let Some(summary) = &self.cards.status {
                body.push(
                    label("usage-limit-status", summary.clone())
                        .control_style(ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(38),
                );
            }
            body.push(
                list_box(LIST, "Subscription limits", self.cards.rows(), |id| {
                    send(Change::Select(id))
                })
                .without_default_selection(),
            );
        } else {
            body.push(spacer());
        }
        column(body)
    }
}

#[cfg(test)]
mod tests;
