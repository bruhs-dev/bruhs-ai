mod limits;
use super::*;
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{
        usage_provider_bit, UsageDashboardReport, UsageDashboardRequest, UsageHistoryPeriod,
        ALL_USAGE_PROVIDERS,
    },
    logic::usage_dashboard::{processed, ranked_models, row_cost, summary, Metric},
};
pub use limits::LimitHost;
use peel::{document, TextBuffer, TextSnapshot};
use std::sync::Arc;

pub(crate) const READ: &str = "usage-load";
pub(crate) type Load =
    Arc<dyn Fn(UsageDashboardRequest) -> Result<UsageDashboardReport, String> + Send + Sync>;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Period {
    Last24h,
    Days(u16),
}

impl Default for Period {
    fn default() -> Self {
        Self::Days(30)
    }
}

#[derive(Clone)]
pub(crate) enum Edit {
    Limits(limits::Change),
    Period(Period),
    Providers(bool),
    Provider(u64, Option<bool>),
    Metric(Metric),
    Refresh,
    Loaded(Result<Arc<UsageDashboardReport>, String>),
}

#[derive(Default)]
pub(crate) struct Usage {
    pub load: Option<Load>,
    period: Period,
    providers: Option<u8>,
    filters: Option<Rows>,
    cost: bool,
    refreshing: bool,
    error: Option<String>,
    limits: Box<limits::Limits>,
    data: Option<Arc<UsageDashboardReport>>,
    rendered: Option<TextSnapshot>,
}

fn edit(value: Edit) -> Action {
    action(Event::Report(value))
}

fn tab(key: Key, title: &str, action: Action, selected: bool) -> View<Action> {
    let button = button(key, title.to_owned(), action).toggled(selected);
    if selected {
        button
            .background(appearance::theme().selection)
            .corner_radius(8)
    } else {
        button
    }
}

impl Dock {
    pub(crate) fn usage_keys_live(&self) -> bool {
        matches!(self.overlay, Overlay::Usage(_))
            && self.usage.load.is_some()
            && self.usage.filters.is_none()
            && !self.usage.limits.nested()
    }

    pub(crate) fn usage_key(&self, command: &str) -> Option<Action> {
        if !self.usage_keys_live() {
            return None;
        }
        Some(edit(match command {
            "usage.limits" if self.usage.limits.available() => Edit::Limits(limits::Change::Open),
            "usage.tokens" => Edit::Metric(Metric::Tokens),
            "usage.cost" => Edit::Metric(Metric::Cost),
            "usage.period.day" => Edit::Period(Period::Last24h),
            "usage.period.week" => Edit::Period(Period::Days(7)),
            "usage.period.month" => Edit::Period(Period::Days(30)),
            "usage.period.quarter" => Edit::Period(Period::Days(90)),
            _ => return None,
        }))
    }
}

impl Usage {
    pub(super) fn dismiss(&self) -> Action {
        if self.limits.active && self.limits.nested() {
            return self.limits.back();
        }
        if self.filters.is_some() {
            edit(Edit::Providers(false))
        } else {
            action(Event::Close)
        }
    }

    fn choices(&self) -> Rows {
        let selected = self.providers.unwrap_or(ALL_USAGE_PROVIDERS);
        Rows::new(
            std::iter::once(Item::new(0, "All providers").checked(self.providers.is_none())).chain(
                AgentProvider::ALL.into_iter().map(|provider| {
                    let bit = usage_provider_bit(provider);
                    Item::new(bit.into(), provider.label()).checked(selected & bit != 0)
                }),
            ),
        )
        .expect("unique provider bits")
    }

    pub fn refresh(&mut self, cx: &mut Context<Action>) {
        self.filters = None;
        if self.limits.active {
            self.limits.load(cx);
        } else {
            self.reload(cx);
        }
    }

    fn reload(&mut self, cx: &mut Context<Action>) {
        self.data = None;
        self.rendered = None;
        self.read_history(cx);
    }
    fn read_history(&mut self, cx: &mut Context<Action>) {
        self.error = None;
        self.refreshing = self.load.is_some();
        let Some(load) = self.load.clone() else {
            return;
        };
        let (days, last_24h_ending_at) = match self.period {
            Period::Days(days) => (Some(days), None),
            Period::Last24h => (None, Some(crate::EpochMs::now().as_millis() / 1000 + 1)),
        };
        let period = UsageHistoryPeriod {
            days,
            last_24h_ending_at,
            provider: None,
            providers: self.providers,
        };
        cx.latest(READ, move || {
            edit(Edit::Loaded(
                load(UsageDashboardRequest {
                    period,
                    environments: None,
                })
                .map(Arc::new),
            ))
        });
    }

    pub fn update(&mut self, event: Edit, cx: &mut Context<Action>) {
        match event {
            Edit::Limits(change) => return self.limits.update(change, cx),
            Edit::Metric(metric) if self.limits.active => {
                if self.limits.nested() {
                    return;
                }
                self.limits.active = false;
                self.cost = metric == Metric::Cost;
                self.read_history(cx);
                cx.focus("usage-providers");
            }
            Edit::Period(_) | Edit::Refresh | Edit::Provider(..) | Edit::Providers(_)
                if self.limits.active =>
            {
                return
            }
            Edit::Period(period) => {
                self.period = period;
                return self.reload(cx);
            }
            Edit::Providers(open) => {
                self.filters = open.then(|| self.choices());
                cx.focus(if open {
                    "usage-provider-list"
                } else {
                    "usage-providers"
                });
                return;
            }
            Edit::Provider(id, checked) => {
                let Ok(bit) = u8::try_from(id) else {
                    return;
                };
                if self.filters.is_none() || bit & !ALL_USAGE_PROVIDERS != 0 || bit.count_ones() > 1
                {
                    return;
                }
                let selected = self.providers.unwrap_or(ALL_USAGE_PROVIDERS);
                let bits = if bit == 0 { ALL_USAGE_PROVIDERS } else { bit };
                let next = if checked.unwrap_or(selected & bits != bits) {
                    selected | bits
                } else {
                    selected & !bits
                };
                if next == selected {
                    return;
                }
                self.providers = (next != ALL_USAGE_PROVIDERS).then_some(next);
                self.filters = Some(self.choices());
                cx.select_in_place("usage-provider-list", id);
                return self.reload(cx);
            }
            Edit::Refresh => return self.read_history(cx),
            Edit::Metric(metric) => self.cost = metric == Metric::Cost,
            Edit::Loaded(data) => {
                self.refreshing = false;
                match data {
                    Err(reason) => {
                        cx.announce(&reason);
                        self.error = Some(reason);
                        return;
                    }
                    Ok(report) => self.data = Some(report),
                }
            }
        }
        let Some(data) = &self.data else { return };
        let mut text = TextBuffer::default();
        let total = summary(&data.report);
        let theme = appearance::theme();
        text.push_styled("This computer\n", theme.heading);
        if total.turns == 0 {
            text.push("No usage recorded in this period.");
        } else {
            text.push(&format!(
                "{} turns, {} tokens, {} estimated cost",
                total.turns,
                processed(&total),
                row_cost(&total)
            ));
            let metric = if self.cost {
                Metric::Cost
            } else {
                Metric::Tokens
            };
            for row in ranked_models(&data.report, metric) {
                text.push_styled(
                    &format!("\n\n{}: {}", row.provider.as_str(), row.model),
                    theme.body,
                );
                let value = if self.cost {
                    row_cost(row.total)
                } else {
                    format!("{} tokens", processed(row.total))
                };
                text.push(&format!("\n{} turns, {value}", row.total.turns));
            }
        }
        for model in &data.local_unpriced_models {
            text.push(&format!("\n\nNo pricing available for {model}."));
        }
        for notice in &data.notices {
            text.push("\n\n");
            text.push(notice);
        }
        self.rendered = Some(text.snapshot());
    }

    pub fn view(&self, width: f64) -> View<Action> {
        if self.limits.active {
            return self.limits.view(width);
        }
        if self.load.is_none() {
            return label(
                "usage-offline",
                "Local usage is available in live desktop sessions.",
            );
        }
        if let Some(rows) = &self.filters {
            return column([
                list_box("usage-provider-list", "Providers", rows.clone(), |id| {
                    edit(Edit::Provider(id, None))
                })
                .on_check(|id, on| edit(Edit::Provider(id, Some(on)))),
                button("usage-provider-done", "Done", edit(Edit::Providers(false))).height(34),
            ]);
        }
        let period = |key, name, value| {
            button(key, name, edit(Edit::Period(value))).enabled(self.period != value)
        };
        let periods = row([
            period("usage-day", "Past 24h", Period::Last24h),
            period("usage-week", "7d", Period::Days(7)),
            period("usage-month", "30d", Period::Days(30)),
            period("usage-quarter", "90d", Period::Days(90)),
        ]);
        let name = match self.providers {
            None => "All providers".to_string(),
            Some(0) => "No providers".to_string(),
            Some(mask) if mask.is_power_of_two() => AgentProvider::ALL
                .into_iter()
                .find(|p| usage_provider_bit(*p) == mask)
                .expect("selected provider")
                .label()
                .to_owned(),
            Some(mask) => format!("{} providers", mask.count_ones()),
        };
        let refresh = button(
            "usage-refresh",
            if self.refreshing {
                "Refreshing…"
            } else {
                "Refresh"
            },
            edit(Edit::Refresh),
        )
        .enabled(!self.refreshing);
        let providers = button("usage-providers", name, edit(Edit::Providers(true)));
        let mut body = if self.limits.available() {
            let mut controls = vec![self.limits.tabs(Some(self.cost)), periods.height(34)];
            if width < 530. {
                controls.extend([providers.height(34), refresh.height(34)]);
            } else {
                controls.push(row([providers, refresh]).height(34));
            }
            controls
        } else {
            let metrics = row([
                button("usage-tokens", "Tokens", edit(Edit::Metric(Metric::Tokens)))
                    .enabled(self.cost),
                button("usage-cost", "Cost", edit(Edit::Metric(Metric::Cost))).enabled(!self.cost),
                refresh,
            ]);
            let mut controls = if width < 610. {
                vec![periods.height(34), metrics.height(34)]
            } else {
                vec![row([periods, metrics]).height(34)]
            };
            controls.push(providers.height(34));
            controls
        };
        if let Some(error) = &self.error {
            body.push(label("usage-error", error.clone()).height(40));
        }
        if let Some(text) = &self.rendered {
            body.push(document("usage-body", "Usage by model", text.clone()));
        } else if self.refreshing {
            body.push(label("usage-loading", "Loading local usage…"));
        } else {
            body.push(spacer());
        }
        column(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session};
    use std::sync::Mutex;

    #[test]
    fn usage_periods_filter_the_request_and_preserve_focus() {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorder = requests.clone();
        let mut model = Sidebar::fixture();
        model.dock.usage.load = Some(Arc::new(move |request| {
            recorder.lock().unwrap().push(request.period);
            Ok(UsageDashboardReport::default())
        }));
        let mut ui = Session::new(model, 390., 720.);
        assert!(ui.input("usage", Input::Activate));
        let first = ui.take_requests().pop().unwrap().run().unwrap();
        assert_eq!(
            requests.lock().unwrap()[0].days,
            Some(30),
            "Usage should start on the desktop month"
        );
        let before = crate::EpochMs::now().as_millis() / 1000;
        assert!(ui.input("usage-day", Input::Activate));
        assert!(!ui.complete(first));
        let hourly = ui.take_requests().pop().unwrap().run().unwrap();
        let period = requests.lock().unwrap()[1];
        assert_eq!(period.days, None);
        let end = period.last_24h_ending_at.unwrap();
        assert!(end > before && end <= crate::EpochMs::now().as_millis() / 1000 + 1);
        assert!(ui.complete(hourly));
        assert!(ui.input("usage-providers", Input::Activate));
        assert_eq!(ui.take_focus(), Some("usage-provider-list"));
        let bit = usage_provider_bit(AgentProvider::Codex);
        assert!(ui.input("usage-provider-list", Input::Check(bit.into(), false)));
        let filtered = ui.take_requests().pop().unwrap().run().unwrap();
        assert_eq!(
            requests.lock().unwrap()[2].provider_mask(),
            ALL_USAGE_PROVIDERS ^ bit
        );
        assert!(ui.input("usage-provider-list", Input::Cancel));
        assert_eq!(ui.take_focus(), Some("usage-providers"));
        assert!(ui.complete(filtered));
        assert!(ui.input("usage-quarter", Input::Activate));
        let last = ui.take_requests().pop().unwrap().run().unwrap();
        let period = requests.lock().unwrap()[3];
        assert_eq!(period.days, Some(90));
        assert_eq!(period.last_24h_ending_at, None);
        assert_eq!(period.provider_mask(), ALL_USAGE_PROVIDERS ^ bit);
        assert!(ui.complete(last));
        assert!(ui.input("usage-providers", Input::Activate));
        for expected in [None, Some(0), None] {
            assert!(ui.input("usage-provider-list", Input::Open(0)));
            let response = ui.take_requests().pop().unwrap().run().unwrap();
            assert_eq!(requests.lock().unwrap().last().unwrap().providers, expected);
            assert!(ui.complete(response));
        }
        assert!(ui.input("usage-provider-done", Input::Activate));
        assert_eq!(ui.take_focus(), Some("usage-providers"));
        assert!(ui.input("usage-close", Input::Activate));
        assert_eq!(ui.take_focus(), Some("usage"));
    }
}
