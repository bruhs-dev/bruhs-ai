//! Optional desktop reads are independent of the transcript and command queue.
use super::directory::Filter;
use super::navigation::icon_button;
use super::render::{activate_control, section};
use super::tools::glyph;
use super::*;
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{quota_countdown, usage_provider_bit, ALL_USAGE_PROVIDERS},
    logic::usage_dashboard::{reading_age, Breakdown, Metric},
    num::ToFloatLossy,
};
use bruhs_ui::{
    card::{card, CardVariant},
    icons,
    tabs::{TabItem, TabStyle, Tabs},
    zoom::px as scaled,
};
mod filters;
mod history;
use filters::{text_action, UsageFilters};

#[derive(Default)]
pub(super) struct Pages {
    pub models: Option<ClientResult<Vec<bruhs_models::runtime_models::ModelChoice>>>,
    pub model_load: Option<Task<()>>,
    pub projects: Option<ClientResult<Vec<MobileProject>>>,
    pub picker: Option<super::creation::Picker>,
    pub sharing: bool,
    metric: Metric,
    applied: UsageFilters,
    pending: Option<UsageFilters>,
    breakdown: Breakdown,
    limits: Option<ClientResult<MobileLimits>>,
    history: Option<ClientResult<Box<MobileUsageHistory>>>,
    loading: Option<Task<()>>,
}

pub(super) fn segmented<const N: usize>(
    id: &'static str,
    labels: [&'static str; N],
    selected: usize,
    cx: &Context<'_, Companion>,
    choose: impl Fn(&mut Companion, usize, &mut Window, &mut Context<'_, Companion>) + 'static,
) -> Tabs {
    let view = cx.entity().downgrade();
    Tabs::new(id, id, TabStyle::Segmented, selected)
        .fill()
        .touch_targets()
        .items(
            labels
                .into_iter()
                .enumerate()
                .map(|(index, name)| TabItem::new((id, index), name).child(name)),
        )
        .on_select(move |index, w, cx| {
            let _ = view.update(cx, |s, cx| {
                choose(s, index, w, cx);
                cx.notify();
            });
        })
}

pub(super) fn muted(text: impl Into<SharedString>) -> Div {
    bruhs_ui::field::field_help(text)
}

// The first selection narrows All. Removing the last selection restores All.
fn toggle_provider(mask: u8, bit: Option<u8>) -> u8 {
    let Some(bit) = bit else {
        return ALL_USAGE_PROVIDERS;
    };
    match mask {
        ALL_USAGE_PROVIDERS => bit,
        current if current == bit => ALL_USAGE_PROVIDERS,
        _ => mask ^ bit,
    }
}

fn toggle_environment(selected: &mut Option<Vec<String>>, name: Option<String>) {
    let Some(name) = name else {
        *selected = None;
        return;
    };
    let names = selected.get_or_insert_with(Vec::new);
    if let Some(index) = names.iter().position(|n| n == &name) {
        names.remove(index);
        if names.is_empty() {
            *selected = None;
        }
    } else {
        names.push(name);
    }
}

impl Companion {
    pub(super) fn has_scope(&self, scope: MobileScope) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.device.scopes.contains(&scope))
    }

    pub(super) fn switch_tab(
        &mut self,
        tab: Option<Filter>,
        w: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        w.blur(cx);
        self.inbox.choosing_project = false;
        self.inbox.search_open = false;
        self.search.set_value("", w, cx);
        self.removal = None;
        if std::mem::take(&mut self.creating) && self.online {
            self.status = None;
        }
        self.pages = Pages::default();
        self.access = tab.is_none();
        self.filter = tab.unwrap_or(Filter::Recent);
        self.speech.cancel();
        self.draft.set_placeholder("Message Bruhs", w, cx);
        self.reset_list();
        self.load_page(cx);
        cx.notify();
    }

    pub(super) fn load_page(&mut self, cx: &mut Context<'_, Self>) {
        let projects = self.creating && self.has_scope(MobileScope::LinkedDrafts);
        let usage = self.is_directory()
            && self.filter == Filter::Usage
            && self.has_scope(MobileScope::Usage);
        if !projects && !usage {
            self.pages.loading = None;
            return;
        }
        let limits = self.pages.metric == Metric::Limits;
        if self.pages.loading.is_some()
            || (if projects {
                self.pages.projects.is_some()
            } else if limits {
                self.pages.limits.is_some()
            } else {
                self.pages.history.is_some()
            })
        {
            return;
        }
        let Some(client) = self.client() else { return };
        let query = self.pages.applied.query.clone();
        let limit_environment = self.pages.applied.limit_environment.clone();
        // Dropping this task cancels callbacks for an old host, filter or period.
        let job = self.runtime.spawn(async move {
            if projects {
                client.projects().await.map(MobileReadReply::Projects)
            } else if limits {
                client
                    .limits(limit_environment.as_deref())
                    .await
                    .map(MobileReadReply::Limits)
            } else {
                client.history(&query).await.map(MobileReadReply::History)
            }
        });
        self.pages.loading = Some(cx.spawn(async move |view, cx| {
            let reply = job.await.unwrap_or_else(|_| {
                Err(Failure::new(
                    FailureKind::Network,
                    "The request was interrupted.",
                ))
            });
            let _ = view.update(cx, |s, cx| {
                s.pages.loading = None;
                match reply {
                    Ok(MobileReadReply::Projects(rows)) => {
                        if s.creating && s.source == super::creation::SourceChoice::Automatic {
                            let selected = s
                                .inbox
                                .project
                                .as_ref()
                                .and_then(|name| {
                                    let mut matches = rows.iter().filter(|p| &p.name == name);
                                    let first = matches.next()?;
                                    matches.next().is_none().then_some(first)
                                })
                                .or_else(|| rows.iter().find(|p| p.current));
                            s.source = selected.cloned().map_or(
                                super::creation::SourceChoice::General,
                                super::creation::SourceChoice::Project,
                            );
                        }
                        s.pages.projects = Some(Ok(rows));
                    }
                    Ok(MobileReadReply::Limits(data)) => s.pages.limits = Some(Ok(data)),
                    Ok(MobileReadReply::History(data)) => s.pages.history = Some(Ok(data)),
                    Err(e) if projects => {
                        if s.source == super::creation::SourceChoice::Automatic {
                            s.source = super::creation::SourceChoice::General;
                        }
                        s.pages.projects = Some(Err(e));
                    }
                    Err(e) if limits => s.pages.limits = Some(Err(e)),
                    Err(e) => s.pages.history = Some(Err(e)),
                    _ => {}
                }
                cx.notify();
            });
        }));
    }

    fn refresh_usage(&mut self, cx: &mut Context<'_, Self>) {
        self.pages.loading = None;
        self.pages.pending = None;
        if self.pages.metric == Metric::Limits {
            self.pages.limits = None;
        } else {
            self.pages.history = None;
        }
        self.reset_list();
        self.load_page(cx);
        cx.notify();
    }

    pub(super) fn usage_header(&self, header: Div, cx: &Context<'_, Self>) -> Div {
        let row = div().flex().items_center().gap_2();
        let allowed = self.has_scope(MobileScope::Usage);
        if self.pages.pending.is_some() && allowed {
            return header.child(
                row.child(activate_control(
                    icon_button(
                        "close-filters",
                        "Cancel filters",
                        icons::CLOSE,
                        WebButtonVariant::Ghost,
                        true,
                    ),
                    true,
                    cx,
                    Self::back,
                ))
                .child(
                    super::navigation::mobile_title("Filters")
                        .flex_1()
                        .min_w_0(),
                )
                .child(activate_control(
                    text_action("reset-filters", "Reset filters").child("Reset"),
                    true,
                    cx,
                    |s, _, cx| {
                        if let Some(draft) = &mut s.pages.pending {
                            draft.reset(s.pages.metric);
                        }
                        cx.notify();
                    },
                )),
            );
        }
        let row = row.child(super::navigation::mobile_title("Usage").flex_1().min_w_0());
        if !allowed {
            return header.child(row);
        }
        let enabled = self.pages.loading.is_none();
        let limits = self.pages.metric == Metric::Limits;
        let filtered = self.pages.applied.filtered(self.pages.metric);
        let row = row
            .child(activate_control(
                text_action("usage-filters", "Filters")
                    .when(filtered, |b| b.text_color(theme::accent_soft_text()))
                    .child(
                        div()
                            .rounded_full()
                            .px_3()
                            .py_2()
                            .bg(if filtered {
                                theme::selection()
                            } else {
                                theme::fill()
                            })
                            .child("Filters"),
                    ),
                true,
                cx,
                |s, _, cx| {
                    s.pages.pending = Some(s.pages.applied.clone());
                    s.reset_list();
                    cx.notify();
                },
            ))
            .child(activate_control(
                icon_button(
                    "reload-usage",
                    if limits {
                        "Refresh limits"
                    } else {
                        "Refresh usage"
                    },
                    icons::REFRESH,
                    WebButtonVariant::Ghost,
                    enabled,
                ),
                enabled,
                cx,
                |s, _, cx| s.refresh_usage(cx),
            ));
        let view = cx.entity().downgrade();
        let selected = Metric::ALL
            .iter()
            .position(|m| *m == self.pages.metric)
            .unwrap_or_default();
        let tabs = Tabs::new("usage-metric", "Usage view", TabStyle::Line, selected)
            .w_full()
            .gap_0()
            .fill()
            .touch_targets()
            .items(Metric::ALL.into_iter().enumerate().map(|(i, metric)| {
                TabItem::new(("metric", i), metric.label()).child(
                    div()
                        .w_full()
                        .text_center()
                        .text_size(scaled(15.).min(px(21.)))
                        .when(i == selected, |el| el.font_weight(FontWeight::SEMIBOLD))
                        .child(metric.label()),
                )
            }))
            .on_select(move |i, _, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.pages.metric != Metric::ALL[i] {
                        s.pages.metric = Metric::ALL[i];
                        s.pages.loading = None;
                        s.reset_list();
                        s.load_page(cx);
                        cx.notify();
                    }
                });
            });
        header.child(row).child(tabs)
    }

    fn period_picker(&self, cx: &Context<'_, Self>) -> Tabs {
        let periods = [0, 7, 30, 90];
        let selected = periods
            .iter()
            .position(|d| *d == self.pages.applied.query.days)
            .unwrap_or(2);
        let view = cx.entity().downgrade();
        Tabs::new("usage-period", "Period", TabStyle::Navigation, selected)
            .radio()
            .w_full()
            .gap_1()
            .fill()
            .touch_targets()
            .items(
                ["24h", "7d", "30d", "90d"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        TabItem::new(("days", i), if i == 0 { "Past 24h" } else { label }).child(
                            div()
                                .text_size(scaled(14.).min(px(20.)))
                                .text_color(if selected == i {
                                    theme::rambutan_100()
                                } else {
                                    theme::rambutan_400()
                                })
                                .child(label),
                        )
                    }),
            )
            .on_select(move |i, _, cx| {
                let _ = view.update(cx, |s, cx| {
                    if s.pages.applied.query.days != periods[i] {
                        s.pages.applied.query.days = periods[i];
                        s.refresh_usage(cx);
                    }
                });
            })
    }

    pub(super) fn usage_page(&self, mut pane: Div, cx: &Context<'_, Self>) -> Div {
        pane = pane.pt_3().gap_3();
        if !self.has_scope(MobileScope::Usage) {
            let message = if self.session.is_none() {
                "Connect to your computer to load usage."
            } else {
                "Pair again in Sharing & access on your computer with View cost, tokens and limits enabled. Update both apps if this option is missing."
            };
            return pane
                .child(section("usage-access", "Usage access"))
                .child(muted(message));
        }
        if let Some(draft) = &self.pages.pending {
            return self.usage_filters(pane, draft, cx);
        }
        if self.pages.applied.filtered(self.pages.metric) {
            pane = pane.child(self.active_filters(cx));
        }
        if self.pages.metric != Metric::Limits {
            pane = pane.child(self.period_picker(cx));
            return match &self.pages.history {
                Some(Ok(data)) => self.history_page(pane, data, cx),
                Some(Err(_)) => {
                    pane.child(muted("Couldn’t load usage history. Refresh to try again."))
                }
                None => pane.child(muted("Loading usage…")),
            };
        }
        let now = now_ms() / 1000;
        let data = match &self.pages.limits {
            None => return pane.child(muted("Checking limits…")),
            Some(Err(_)) => {
                return pane.child(muted("Couldn’t read limits. Refresh to try again."))
            }
            Some(Ok(data)) => data,
        };
        let mut rows = std::collections::BTreeMap::new();
        let order = [
            "Codex",
            "Claude",
            "Grok",
            "OpenCode",
            "Antigravity",
            "Cursor",
        ];
        for r in &data.rows {
            if self
                .pages
                .applied
                .limit_provider
                .as_ref()
                .is_some_and(|p| p != &r.provider)
                || r.resets_at.is_some_and(|t| t <= now)
            {
                continue;
            }
            let rank = order
                .iter()
                .position(|p| *p == r.provider)
                .unwrap_or(order.len());
            rows.entry((rank, &r.provider))
                .or_insert_with(Vec::new)
                .push(r);
        }
        if data.partial {
            pane = pane.child(muted(
                "Some sources could not report limits. Check Usage on your computer.",
            ));
        }
        if rows.is_empty() {
            return pane.child(muted(if self.pages.applied.filtered(Metric::Limits) {
                "No limits match these filters."
            } else {
                "No providers reported subscription limits."
            }));
        }
        for ((_, provider), windows) in rows {
            let logo = provider
                .to_ascii_lowercase()
                .parse::<AgentProvider>()
                .map_or(icons::GAUGE, bruhs_ui::composer::provider_logo_path);
            let age = windows
                .iter()
                .map(|r| r.observed_at)
                .min()
                .and_then(|at| reading_age(at, now));
            let mut group = card(CardVariant::Subtle)
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(glyph(logo, 21., theme::rambutan_100()))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(scaled(16.))
                                        .child(provider.clone()),
                                ),
                        )
                        .when_some(age, |row, age| row.child(muted(format!("Updated {age}")))),
                );
            for (i, window) in windows.iter().enumerate() {
                if windows[..i].iter().any(|r| r.name == window.name) {
                    continue;
                }
                let left = window.pool_left;
                let title = &window.name;
                let mut card = super::render::thread_container(i)
                    .when(i > 0, |el| el.pt_3())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .when(super::inbox::large_type(), |el| el.flex_col().items_start())
                            .gap_2()
                            .child(
                                div()
                                    .when(!super::inbox::large_type(), |el| el.flex_1())
                                    .min_w_0()
                                    .text_size(scaled(14.))
                                    .text_color(theme::rambutan_300())
                                    .child(title.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("{provider}-{i}")))
                                    .role(Role::Label)
                                    .aria_label(format!("{provider}, {title}, {left}% left"))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(scaled(17.))
                                    .child(format!("{left}% left")),
                            ),
                    );
                let segments: Vec<_> = windows.iter().filter(|w| w.name == *title).collect();
                for r in &segments {
                    let account = if segments.len() > 1 {
                        format!("Account {}  ", r.account_number)
                    } else {
                        String::new()
                    };
                    let reset = r.resets_at.map_or_else(
                        || "No reset time".into(),
                        |at| format!("Resets {}", quota_countdown(at, now)),
                    );
                    let detail = if segments.len() > 1 && r.pool_refill > 0 {
                        format!("{account}{reset}  +{}% of pool", r.pool_refill)
                    } else {
                        format!("{account}{reset}")
                    };
                    let color = if r.used_percent >= 90 {
                        theme::lychee_300()
                    } else {
                        theme::pandan_300()
                    };
                    card = card
                        .child(bruhs_ui::card::meter(
                            1. - f32::from(r.used_percent) / 100.,
                            color,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_between()
                                .gap_1()
                                .child(muted(detail))
                                .when_some(r.pace.clone(), |el, pace| el.child(muted(pace))),
                        );
                }
                group = group.child(card);
            }
            pane = pane.child(group);
        }
        pane
    }
}
pub(super) fn meter_bar(percent: f64) -> Div {
    let color = if percent >= 90. {
        theme::lychee_300()
    } else if percent >= 75. {
        theme::durian_300()
    } else {
        theme::pandan_300()
    };
    bruhs_ui::card::meter((percent / 100.).to_f32_lossy(), color)
}

#[cfg(test)]
mod tests {
    use super::{
        toggle_environment, toggle_provider, usage_provider_bit, AgentProvider, ALL_USAGE_PROVIDERS,
    };

    #[test]
    fn mobile_usage_history_combines_filters_and_restores_all() {
        let a = usage_provider_bit(AgentProvider::Claude);
        let b = usage_provider_bit(AgentProvider::Codex);
        let one = toggle_provider(ALL_USAGE_PROVIDERS, Some(a));
        assert_eq!(one, a);
        assert_eq!(toggle_provider(one, Some(b)), a | b);
        assert_eq!(toggle_provider(a | b, Some(a)), b);
        assert_eq!(toggle_provider(b, Some(b)), ALL_USAGE_PROVIDERS);
        assert_eq!(toggle_provider(a | b, None), ALL_USAGE_PROVIDERS);
        let mut names = None;
        for name in ["Local", "Remote", "Local"] {
            toggle_environment(&mut names, Some(name.into()));
        }
        assert_eq!(names, Some(vec!["Remote".into()]));
        toggle_environment(&mut names, Some("Remote".into()));
        assert_eq!(names, None);
    }
}
