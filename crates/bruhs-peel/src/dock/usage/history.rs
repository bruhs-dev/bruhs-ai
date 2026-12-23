use super::*;
mod chart;
mod table;
use bruhs_models::{
    agent_extensions::{UsageTotal, THIS_COMPUTER},
    logic::usage_dashboard::{
        cache_hit, cost_per_million, dollars, percentage, pricing_coverage, share, Breakdown,
        ModelKey,
    },
};

pub(super) const LINKED: Key = "usage-linked-history";
const ENVIRONMENTS: Key = "usage-environment-list";
const MODELS: Key = "usage-model-list";

#[derive(Default)]
pub(super) struct History {
    pub(super) load: Option<Load>,
    pub(super) local_pending: bool,
    linked_pending: bool,
    local: Option<Arc<UsageDashboardReport>>,
    linked: Option<Arc<UsageDashboardReport>>,
    environments: Vec<String>,
    pub(super) selected: Option<Vec<String>>,
    pub(super) chooser: Option<Rows>,
    keys: Vec<(u64, String)>,
    models: Option<Rows>,
    model_keys: Vec<(u64, ModelKey)>,
    detail: Option<(u64, TextSnapshot)>,
    next: u64,
    breakdown: Breakdown,
    chart: chart::Chart,
    table: table::Table,
}

#[derive(Clone)]
pub(crate) enum Change {
    Linked(Result<Arc<UsageDashboardReport>, String>),
    Filter,
    Select(u64, Option<bool>),
    By(Breakdown),
    Models,
    Inspect(u64),
    Ranked(u64),
    Point(f64),
    Step(bool),
    Back,
}
fn send(e: Change) -> Action {
    edit(Edit::History(e))
}
impl crate::chat::DesktopServices {
    /// Read shared aggregate usage separately so a slow environment never delays local history.
    #[must_use]
    pub fn with_linked_usage(
        mut self,
        read: impl Fn(UsageDashboardRequest) -> UsageDashboardReport + Send + Sync + 'static,
    ) -> Self {
        self.linked_usage = Some(Arc::new(move |request| Ok(read(request))));
        self
    }
}
impl History {
    pub(super) fn pending(&self) -> bool {
        self.local_pending || self.linked_pending
    }
    pub(super) fn nested(&self) -> bool {
        self.chooser.is_some() || self.models.is_some() || self.detail.is_some()
    }
    pub(super) fn dismiss(&self) -> Action {
        send(Change::Back)
    }
    pub(super) fn clear(&mut self) {
        self.local = None;
        self.linked = None;
        self.chart = Default::default();
        self.table = Default::default();
    }
    pub(super) fn close(&mut self, cx: &mut Context<Action>) {
        cx.cancel(LINKED);
        self.local_pending = false;
        self.linked_pending = false;
        self.chooser = None;
        self.models = None;
        self.detail = None;
    }
    pub(super) fn request(
        &mut self,
        period: UsageHistoryPeriod,
        linked: bool,
        cx: &mut Context<Action>,
    ) -> UsageDashboardRequest {
        let request = UsageDashboardRequest {
            period,
            environments: self.selected.clone(),
        };
        self.local_pending = true;
        if !linked {
            return request;
        }
        self.linked_pending = self.load.is_some();
        if let Some(read) = self.load.clone() {
            let query = request.clone();
            cx.latest(LINKED, move || {
                send(Change::Linked(read(query).map(Arc::new)))
            });
        }
        request
    }
    fn choices(&self) -> Rows {
        let checked = |name: &String| {
            self.selected
                .as_ref()
                .is_none_or(|selected| selected.contains(name))
        };
        Rows::new(
            std::iter::once(Item::new(0, "All environments").checked(self.selected.is_none()))
                .chain(
                    self.keys
                        .iter()
                        .map(|(id, name)| Item::new(*id, name.clone()).checked(checked(name))),
                ),
        )
        .expect("environment ids")
    }
    fn filter(&mut self) {
        let mut available = vec![THIS_COMPUTER.to_owned()];
        for name in self
            .environments
            .iter()
            .chain(self.selected.iter().flatten())
        {
            if !name.is_empty() && !available.contains(name) {
                available.push(name.clone());
            }
        }
        self.keys = available
            .into_iter()
            .map(|name| {
                self.next += 1;
                (self.next, name)
            })
            .collect();
        self.chooser = Some(self.choices());
    }
    fn change(&mut self, id: u64, checked: Option<bool>) -> bool {
        if self.chooser.is_none() {
            return false;
        }
        let next = if id == 0 {
            let on = checked.unwrap_or(self.selected.is_some());
            if on {
                None
            } else {
                Some(vec![])
            }
        } else {
            let Some((_, name)) = self.keys.iter().find(|(key, _)| *key == id) else {
                return false;
            };
            let mut names = self
                .selected
                .clone()
                .unwrap_or_else(|| self.keys.iter().map(|(_, key)| key.clone()).collect());
            let present = names.contains(name);
            if checked == Some(present) {
                return false;
            }
            if present {
                names.retain(|s| s != name);
            } else {
                names.push(name.clone());
            }
            (names.len() != self.keys.len()).then_some(names)
        };
        if next == self.selected {
            return false;
        }
        self.selected = next;
        self.chooser = Some(self.choices());
        true
    }
    pub(super) fn scope(&self) -> String {
        if self.load.is_none() {
            return THIS_COMPUTER.to_owned();
        }
        match self.selected.as_deref() {
            None => "All environments".into(),
            Some([]) => "No environments".into(),
            Some([one]) => one.clone(),
            Some(names) => format!("{} environments", names.len()),
        }
    }
    pub(super) fn page(&self, prices: bool) -> Option<View<Action>> {
        let back = |key| button(key, "Back", self.dismiss()).height(34);
        if let Some(rows) = &self.chooser {
            return Some(column([
                list_box(ENVIRONMENTS, "Environments", rows.clone(), |id| {
                    send(Change::Select(id, None))
                })
                .on_check(|id, on| send(Change::Select(id, Some(on)))),
                prices::menu(
                    button("usage-environments-done", "Done", self.dismiss()),
                    prices,
                ),
            ]));
        }
        if let Some((_, text)) = &self.detail {
            return Some(column([
                document("usage-model-report", "Model usage", text.clone()),
                back("usage-model-back"),
            ]));
        }
        self.models.as_ref().map(|rows| {
            column([
                list_box(MODELS, "Model usage", rows.clone(), |id| {
                    send(Change::Inspect(id))
                })
                .without_default_selection(),
                back("usage-models-back"),
            ])
        })
    }
    pub(super) fn controls(&self, hourly: bool, details: bool) -> View<Action> {
        let by = |key, kind: Breakdown| {
            tab(
                key,
                kind.label(hourly),
                send(Change::By(kind)),
                kind == self.breakdown,
            )
        };
        row([
            by("usage-by-model", Breakdown::Model),
            by("usage-by-time", Breakdown::Day),
            button("usage-inspect", "Details", send(Change::Models))
                .accessibility("Model details")
                .enabled(details),
        ])
        .height(32)
    }
    pub(super) fn button(&self) -> View<Action> {
        button("usage-environments", self.scope(), send(Change::Filter))
            .accessibility(format!("Environment · {}", self.scope()))
    }
}

fn amount(total: &UsageTotal, metric: Metric) -> String {
    if metric == Metric::Cost {
        row_cost(total)
    } else {
        format!("{} tokens", processed(total))
    }
}
fn totals(text: &mut TextBuffer, total: &UsageTotal) {
    text.push(&format!(
        "\nInput {}    Output {}\nCache read {}    Cache write {}",
        total.input, total.output, total.cache_read, total.cache_write
    ));
    if let Some(hit) = cache_hit(total) {
        text.push(&format!("    {} cache hit", percentage(hit)));
    }
    text.push(&format!(
        "\n{}",
        pricing_coverage(total.turns, total.unpriced_turns)
    ));
    if let Some(rate) = cost_per_million(total) {
        text.push(&format!("    {} per million tokens", dollars(rate)));
    }
}
fn timeline(
    text: &mut TextBuffer,
    metric: Metric,
    days: &std::collections::BTreeMap<String, UsageTotal>,
    hours: &std::collections::BTreeMap<i64, UsageTotal>,
    hourly: bool,
) {
    let mut line = |name: &str, total: &UsageTotal| {
        text.push(&format!(
            "\n\n{name}    {} turns    {}",
            total.turns,
            amount(total, metric)
        ));
    };
    if hourly {
        for (hour, total) in hours.iter().rev() {
            if let Some(time) = hour
                .checked_mul(1000)
                .and_then(|ms| bruhs_ui::calendar::wall_clock_from_instant(ms, |_| 0))
            {
                line(&time.format("%b %-d %H:%M UTC").to_string(), total);
            }
        }
        if hours.is_empty() {
            text.push("\n\nNo hourly activity reported.");
        }
    } else {
        for (day, total) in days.iter().rev() {
            line(day, total);
        }
        if days.is_empty() {
            text.push("\n\nNo daily activity reported.");
        }
    }
}

impl Usage {
    pub(crate) fn attach_linked_usage(&mut self, read: Option<Load>) {
        self.history.load = read;
    }
    fn metric(&self) -> Metric {
        if self.cost {
            Metric::Cost
        } else {
            Metric::Tokens
        }
    }
    pub(super) fn receive(
        &mut self,
        linked: bool,
        result: Result<Arc<UsageDashboardReport>, String>,
        cx: &mut Context<Action>,
    ) {
        let state = &mut self.history;
        if linked {
            state.linked_pending = false;
        } else {
            state.local_pending = false;
        }
        let background = !self.refreshing;
        self.refreshing &= state.pending();
        match result {
            Ok(report) if linked => {
                state.environments.clone_from(&report.environments);
                state.linked = Some(report);
            }
            Ok(report) => state.local = Some(report),
            Err(reason) => {
                if !self.limits.active && !background {
                    cx.announce(&reason);
                }
                self.error = Some(reason);
                return;
            }
        }
        self.data = match (&state.local, &state.linked) {
            (Some(local), Some(remote)) => {
                let mut combined = local.as_ref().clone();
                combined.merge(remote.as_ref().clone());
                Some(Arc::new(combined))
            }
            (local, remote) => local.clone().or_else(|| remote.clone()),
        };
        if let Some(report) = &self.data {
            state.chart.refresh(report, self.period);
        }
        self.render_table(background);
    }
    pub(super) fn render_history(&mut self) {
        self.render_table(false);
    }
    fn render_table(&mut self, preserve_keys: bool) {
        let Some(data) = &self.data else {
            return;
        };
        if self.history.chart.visible() {
            self.history.table = table::Table::new(
                data,
                self.metric(),
                self.period,
                &mut self.history.next,
                preserve_keys.then_some(&self.history.table),
            );
        }
        let mut text = TextBuffer::default();
        let total = summary(&data.report);
        let theme = appearance::theme();
        text.push_styled(&format!("{}\n", self.history.scope()), theme.heading);
        if total.turns == 0 {
            text.push("No usage recorded in this period.");
        } else {
            text.push(&format!(
                "{} turns, {} tokens, {} estimated cost",
                total.turns,
                processed(&total),
                row_cost(&total)
            ));
            totals(&mut text, &total);
            table::report(&mut text, data, self.cost);
            let metric = self.metric();
            if self.history.breakdown == Breakdown::Day {
                timeline(
                    &mut text,
                    metric,
                    &data.report.by_day,
                    &data.report.by_hour,
                    self.period == Period::Last24h,
                );
            } else {
                for row in ranked_models(&data.report, metric) {
                    text.push_styled(
                        &format!("\n\n{}: {}", row.provider.as_str(), row.model),
                        theme.body,
                    );
                    text.push(&format!(
                        "\n{} turns, {}",
                        row.total.turns,
                        amount(row.total, metric)
                    ));
                    if let Some(fraction) = share(row.total, &total, metric) {
                        text.push(&format!("    {}", percentage(fraction)));
                    }
                }
            }
        }
        for model in &data.local_unpriced_models {
            text.push(&format!("\n\nNo pricing available for {model}."));
        }
        for notice in &data.notices {
            text.push("\n\n");
            text.push(notice);
        }
        self.rendered = Some(text.snapshot().start_at_top(true));
    }
    pub(super) fn history_event(&mut self, e: Change, cx: &mut Context<Action>) {
        match e {
            Change::Linked(data) => self.receive(true, data, cx),
            _ if self.limits.active => {}
            Change::Point(_) | Change::Step(_) if !self.history.nested() => {
                self.history.chart.select(e, self.cost, cx)
            }
            Change::By(kind) if kind != self.history.breakdown => {
                self.history.breakdown = kind;
                self.render_history();
            }
            Change::Filter if self.history.load.is_some() => {
                self.history.filter();
                cx.focus(ENVIRONMENTS);
            }
            Change::Select(id, on) if self.history.change(id, on) => {
                cx.select_in_place(ENVIRONMENTS, id);
                self.reload(cx);
            }
            Change::Models if !self.refreshing => {
                let Some(data) = &self.data else {
                    return;
                };
                let mut items = vec![];
                self.history.model_keys.clear();
                let metric = self.metric();
                for row in ranked_models(&data.report, metric) {
                    self.history.next += 1;
                    let id = self.history.next;
                    self.history.model_keys.push((id, row.key()));
                    items.push(
                        Item::new(id, row.model)
                            .detail(format!(
                                "{} · {} turns",
                                row.provider.label(),
                                row.total.turns
                            ))
                            .trailing(amount(row.total, metric)),
                    );
                }
                self.history.models = Some(Rows::new(items).expect("distinct usage models"));
                cx.focus(MODELS);
            }
            Change::Ranked(id) | Change::Inspect(id) if !self.refreshing => {
                let candidates = match e {
                    Change::Ranked(_)
                        if !self.history.nested() && self.history.breakdown == Breakdown::Model =>
                    {
                        &self.history.table.keys
                    }
                    Change::Inspect(_)
                        if self.history.models.is_some() && self.history.detail.is_none() =>
                    {
                        &self.history.model_keys
                    }
                    _ => return,
                };
                let Some((_, key)) = candidates.iter().find(|(k, _)| *k == id) else {
                    return;
                };
                let Some(data) = &self.data else {
                    return;
                };
                let Some(row) = ranked_models(&data.report, self.metric())
                    .into_iter()
                    .find(|row| row.key() == *key)
                else {
                    return;
                };
                let mut text = TextBuffer::default();
                text.push_styled(row.model, appearance::theme().heading);
                text.push(&format!(
                    "\n{} · {} turns · {} tokens · {} estimated cost\n",
                    row.provider.label(),
                    row.total.turns,
                    processed(row.total),
                    row_cost(row.total)
                ));
                totals(&mut text, row.total);
                if let Some(detail) = row.detail {
                    if self.cost {
                        table::cost_text(
                            &mut text,
                            &detail.cost_by_type,
                            &detail.cost_by_speed,
                            &detail.fast_pricing,
                        );
                    }
                    timeline(
                        &mut text,
                        self.metric(),
                        &detail.by_day,
                        &detail.by_hour,
                        self.period == Period::Last24h,
                    );
                } else {
                    text.push("\n\nNo model trend reported for this period.");
                }
                self.history.detail = Some((id, text.snapshot().start_at_top(true)));
                cx.focus("usage-model-back");
            }
            Change::Back => {
                if let Some((id, _)) = self.history.detail.take() {
                    let key = if self.history.models.is_some() {
                        MODELS
                    } else {
                        table::LIST
                    };
                    cx.select(key, id);
                    cx.focus(key);
                } else if self.history.models.take().is_some() {
                    cx.focus("usage-inspect");
                } else if self.history.chooser.take().is_some() {
                    cx.focus("usage-environments");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
