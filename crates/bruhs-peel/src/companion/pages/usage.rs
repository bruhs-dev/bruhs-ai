use super::*;
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{usage_provider_bit, ALL_USAGE_PROVIDERS, THIS_COMPUTER},
    logic::{
        context_meter::format_tokens,
        mobile_usage::{toggle_environment, toggle_provider, UsageFilters},
        usage_dashboard::{processed, row_cost, Breakdown, Metric},
    },
};
use std::collections::BTreeSet;
mod history;
mod limits;
mod phone;

#[derive(Clone)]
pub enum Edit {
    Metric(Metric),
    Period(u16),
    Breakdown(Breakdown),
    Point(f64),
    Step(bool),
    Refresh,
    Limit(u64),
    Filters,
    Reset,
    Apply,
    Cancel,
    Clear,
    Select(u64),
}

#[derive(Default)]
pub(super) struct Report {
    metric: Metric,
    breakdown: Breakdown,
    interval: Option<usize>,
    plot_width: std::cell::Cell<u16>,
    applied: UsageFilters,
    pending: Option<UsageFilters>,
    data: Option<Data>,
    selected: Option<usize>,
}

fn command(id: Key, name: &str, edit: Edit) -> View<Action> {
    action(id, name, Event::Usage(edit))
}

enum OptionKind {
    Provider(Option<String>, Option<u8>),
    Environment(Option<String>),
}

impl Report {
    pub fn receive(&mut self, data: Data) {
        self.data = Some(data);
    }

    pub fn request(&self) -> Request {
        if self.metric == Metric::Limits {
            Request::Limits(self.applied.limit_environment.clone())
        } else {
            Request::History(self.applied.query.clone())
        }
    }

    pub fn update(&mut self, edit: Edit) -> bool {
        let mut reload = false;
        if !matches!(edit, Edit::Limit(_)) {
            self.selected = None;
        }
        match edit {
            Edit::Metric(metric) => {
                reload = self.data.is_none()
                    || (metric == Metric::Limits) != (self.metric == Metric::Limits);
                self.metric = metric;
            }
            Edit::Breakdown(value) => self.breakdown = value,
            Edit::Step(_) | Edit::Point(_) => self.select_interval(edit),
            Edit::Refresh => reload = true,
            Edit::Limit(id) => {
                let index = usize::try_from(id).ok();
                self.selected = if self.selected == index { None } else { index };
            }
            Edit::Period(days) => {
                self.applied.query.days = days;
                reload = true;
            }
            Edit::Filters => self.pending = Some(self.applied.clone()),
            Edit::Reset => {
                if let Some(next) = &mut self.pending {
                    next.reset(self.metric);
                }
            }
            Edit::Cancel => self.pending = None,
            Edit::Clear | Edit::Apply => {
                let next = if matches!(edit, Edit::Clear) {
                    let mut next = self.applied.clone();
                    next.reset(self.metric);
                    next
                } else if let Some(next) = self.pending.take() {
                    next
                } else {
                    return false;
                };
                reload = self.applied.requires_reload(&next, self.metric);
                self.applied = next;
            }
            Edit::Select(id) => {
                let Some((_, kind, _)) = self
                    .options()
                    .into_iter()
                    .nth(usize::try_from(id).unwrap_or(usize::MAX))
                else {
                    return false;
                };
                let Some(next) = &mut self.pending else {
                    return false;
                };
                match kind {
                    OptionKind::Provider(value, bit) => {
                        if self.metric == Metric::Limits {
                            next.limit_provider = value;
                        } else {
                            next.query.providers = toggle_provider(next.query.providers, bit);
                        }
                    }
                    OptionKind::Environment(value) => {
                        if self.metric == Metric::Limits {
                            next.limit_environment = value;
                        } else {
                            toggle_environment(&mut next.query.environments, value);
                        }
                    }
                }
            }
        }
        if reload {
            self.interval = None;
            self.data = None;
        }
        reload
    }

    fn options(&self) -> Vec<(String, OptionKind, bool)> {
        let draft = self.pending.as_ref().unwrap_or(&self.applied);
        let limits = self.metric == Metric::Limits;
        let mut providers = vec![("All providers".to_owned(), None)];
        if limits {
            if let Some(Data::Limits(data)) = &self.data {
                for r in &data.rows {
                    if !providers.iter().any(|(name, _)| name == &r.provider) {
                        providers.push((r.provider.clone(), None));
                    }
                }
            }
        } else {
            providers.extend(
                AgentProvider::ALL.map(|p| (p.label().to_owned(), Some(usage_provider_bit(p)))),
            );
        }
        let mut options = vec![];
        for (i, (name, bit)) in providers.into_iter().enumerate() {
            let value = (i > 0).then(|| name.clone());
            let selected = if limits {
                draft.limit_provider == value
            } else if draft.query.providers == ALL_USAGE_PROVIDERS {
                i == 0
            } else {
                bit.is_some_and(|b| draft.query.providers & b != 0)
            };
            options.push((name, OptionKind::Provider(value, bit), selected));
        }
        let names = match &self.data {
            Some(Data::History(d)) => d.environments.as_slice(),
            Some(Data::Limits(d)) => d.environments.as_slice(),
            _ => &[],
        };
        let mut environments = vec!["All environments".to_owned(), THIS_COMPUTER.into()];
        for name in names {
            if !environments.contains(name) {
                environments.push(name.clone());
            }
        }
        for (i, name) in environments.into_iter().enumerate() {
            let value = (i > 0).then(|| name.clone());
            let selected = if limits {
                draft.limit_environment == value
            } else {
                draft
                    .query
                    .environments
                    .as_ref()
                    .map_or(i == 0, |names| i > 0 && names.contains(&name))
            };
            options.push((name, OptionKind::Environment(value), selected));
        }
        options
    }

    pub fn view(&self, views: &mut Vec<View<Action>>, loading: bool) {
        if self.pending.is_some() {
            let options = self.options();
            let mut checked = BTreeSet::new();
            let rows = Rows::new((0u64..).zip(options).map(|(id, (title, _, selected))| {
                if selected {
                    checked.insert(id);
                }
                Item::new(id, format!("Show {title}"))
            }))
            .expect("unique options")
            .with_cells(46, move |item, theme| {
                let mark = if checked.contains(&item.id) {
                    "✓"
                } else {
                    " "
                };
                label(
                    "option",
                    format!("{mark}  {}", item.label.trim_start_matches("Show ")),
                )
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                })
            });
            views.push(
                row([
                    command("cancel-filters", "Cancel filters", Edit::Cancel),
                    command("reset-filters", "Reset filters", Edit::Reset),
                ])
                .height(44),
            );
            views.push(list_box("filter-options", "Filters", rows, |id| {
                Action::Page(Event::Usage(Edit::Select(id)))
            }));
            views.push(command("apply-filters", "Apply filters", Edit::Apply));
            return;
        }
        let limits = self.metric == Metric::Limits;
        views.push(
            row([
                heading("usage-title", "Usage"),
                command("edit-filters", "Filters", Edit::Filters),
                command(
                    "refresh-usage",
                    if limits {
                        "Refresh limits"
                    } else {
                        "Refresh usage"
                    },
                    Edit::Refresh,
                )
                .enabled(!loading)
                .width(142),
            ])
            .height(44),
        );
        views.push(
            row(Metric::ALL.map(|metric| {
                command(metric.label(), metric.label(), Edit::Metric(metric))
                    .enabled(metric != self.metric)
            }))
            .height(44),
        );
        if !limits {
            views.push(
                row(
                    [("Past 24h", 0), ("7d", 7), ("30d", 30), ("90d", 90)].map(|(title, days)| {
                        command(title, title, Edit::Period(days))
                            .enabled(self.applied.query.days != days)
                    }),
                )
                .height(44),
            );
        }
        if self.applied.filtered(self.metric) {
            views.push(
                row([
                    label("selection", self.applied.summary(self.metric)),
                    command("clear-filters", "Clear filters", Edit::Clear).width(122),
                ])
                .height(44),
            );
        }
        self.report(views, None);
    }

    fn report(&self, views: &mut Vec<View<Action>>, mobile_width: Option<u16>) {
        let Some(data) = &self.data else {
            views.push(spacer());
            return;
        };
        let mut report = String::new();
        match data {
            Data::Limits(d) => {
                if d.partial {
                    views.push(label("partial", "Some readings are unavailable.").height(40));
                }
                let now = bruhs_models::EpochMs::now().as_millis() / 1000;
                let rows =
                    limits::windows(d, self.applied.limit_provider.as_deref(), now, mobile_width);
                if rows.items().is_empty() {
                    let explanation = if self.applied.filtered(Metric::Limits) {
                        "No limits match these filters."
                    } else {
                        "No providers reported subscription limits."
                    };
                    views.push(label("no-limits", explanation).height(64));
                    return;
                } else {
                    views.push(list_box("usage-data", "Usage report", rows.clone(), |id| {
                        Action::Page(Event::Usage(Edit::Limit(id)))
                    }));
                }
                let selected = self.selected.filter(|i| {
                    u64::try_from(*i)
                        .ok()
                        .is_some_and(|id| rows.position(id).is_some())
                });
                if let Some(r) = selected.and_then(|i| d.rows.get(i)) {
                    let reset = r.resets_at.map_or_else(
                        || "Reset time unavailable".into(),
                        |at| {
                            format!(
                                "Resets {}",
                                bruhs_models::agent_extensions::quota_countdown(
                                    at,
                                    bruhs_models::EpochMs::now().as_millis() / 1000
                                )
                            )
                        },
                    );
                    views.push(label("reset", reset).height(44));
                }
                return;
            }
            Data::History(d) => {
                let cost = self.metric == Metric::Cost;
                let hourly = self.applied.query.days == 0;
                let metric = if cost {
                    "Estimated API cost"
                } else {
                    "Processed tokens"
                };
                let summary = if d.total.turns == 0 {
                    "—".into()
                } else if cost {
                    row_cost(&d.total)
                } else {
                    format_tokens(processed(&d.total))
                };
                views.push(heading("metric", metric).height(32));
                views.push(label("amount", summary).height(32));
                let period = if hourly { "Hourly" } else { "Daily" };
                let unit = if cost {
                    "estimated API cost"
                } else {
                    "processed tokens"
                };
                views.push(heading("interval", format!("{period} {unit}")).height(36));
                for series in &d.series {
                    let value = if cost {
                        row_cost(&series.total)
                    } else {
                        format_tokens(processed(&series.total))
                    };
                    report.push_str(&format!("{}   {value}\n", series.provider.label()));
                }
                if d.partial {
                    report.push_str("Some readings are unavailable.");
                }
            }
            _ => return,
        }
        let mut content = TextBuffer::default();
        content.push(&report);
        views.push(document("usage-data", "Usage report", content.snapshot()));
    }
}
