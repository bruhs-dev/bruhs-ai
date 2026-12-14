//! The filter editor commits both dimensions together. Limits are single-select,
//! while Cost and Tokens share a multi-select history query.
use super::*;
use bruhs_ui::button::Control;

#[derive(Clone, Default)]
pub(super) struct UsageFilters {
    pub query: MobileUsageQuery,
    pub limit_environment: Option<String>,
    pub limit_provider: Option<String>,
}

impl UsageFilters {
    pub(super) fn filtered(&self, metric: Metric) -> bool {
        if metric == Metric::Limits {
            self.limit_environment.is_some() || self.limit_provider.is_some()
        } else {
            self.query.environments.is_some() || self.query.providers != ALL_USAGE_PROVIDERS
        }
    }

    pub(super) fn reset(&mut self, metric: Metric) {
        if metric == Metric::Limits {
            self.limit_environment = None;
            self.limit_provider = None;
        } else {
            self.query.environments = None;
            self.query.providers = ALL_USAGE_PROVIDERS;
        }
    }

    fn summary(&self, metric: Metric) -> String {
        let (provider, environment) = if metric == Metric::Limits {
            (self.limit_provider.clone(), self.limit_environment.clone())
        } else {
            let mask = self.query.providers;
            let provider = (mask != ALL_USAGE_PROVIDERS).then(|| {
                AgentProvider::ALL
                    .into_iter()
                    .find(|p| usage_provider_bit(*p) == mask)
                    .map_or_else(
                        || format!("{} providers", mask.count_ones()),
                        |p| p.label().to_owned(),
                    )
            });
            let environment = self.query.environments.as_deref().map(|names| match names {
                [name] => name.clone(),
                names => format!("{} environments", names.len()),
            });
            (provider, environment)
        };
        [provider, environment]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn requires_reload(&self, next: &Self, metric: Metric) -> bool {
        if metric == Metric::Limits {
            self.limit_environment != next.limit_environment
        } else {
            self.query != next.query
        }
    }
}

pub(super) fn text_action(id: &'static str, label: &'static str) -> Control {
    web_button(
        id,
        WebButtonVariant::Ghost,
        WebButtonSize::Default,
        ButtonState::Enabled,
    )
    .aria_label(label)
    .min_h(px(theme::TOUCH_TARGET_PT))
    .min_w(px(theme::TOUCH_TARGET_PT))
    .px_0()
    .text_size(scaled(14.).min(px(19.)))
}

impl Companion {
    pub(in crate::companion) fn editing_usage_filters(&self) -> bool {
        self.is_directory()
            && self.filter == Filter::Usage
            && self.pages.pending.is_some()
            && self.has_scope(MobileScope::Usage)
    }

    pub(in crate::companion) fn dismiss_usage_filters(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.editing_usage_filters() {
            return false;
        }
        self.pages.pending = None;
        self.reset_list();
        cx.notify();
        true
    }

    fn apply_usage_filters(&mut self, next: UsageFilters, cx: &mut Context<'_, Self>) {
        let reload = self.pages.applied.requires_reload(&next, self.pages.metric);
        self.pages.applied = next;
        if reload {
            self.refresh_usage(cx);
        } else {
            self.reset_list();
            cx.notify();
        }
    }

    pub(in crate::companion) fn apply_filters_button(&self, cx: &Context<'_, Self>) -> Div {
        div().px(px(16.)).py_1().child(activate_control(
            web_button(
                "apply-usage",
                WebButtonVariant::Primary,
                WebButtonSize::Default,
                ButtonState::Enabled,
            )
            .aria_label("Apply filters")
            .min_h(px(theme::TOUCH_TARGET_PT))
            .w_full()
            .rounded_full()
            .child("Apply filters"),
            true,
            cx,
            |s, _, cx| {
                if let Some(next) = s.pages.pending.take() {
                    s.apply_usage_filters(next, cx);
                }
            },
        ))
    }

    pub(super) fn active_filters(&self, cx: &Context<'_, Self>) -> Div {
        let summary = self.pages.applied.summary(self.pages.metric);
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(super::super::render::label("usage-selection", summary)),
            )
            .child(activate_control(
                text_action("clear-usage", "Clear filters")
                    .text_color(theme::accent_soft_text())
                    .child("Clear"),
                true,
                cx,
                |s, _, cx| {
                    let mut next = s.pages.applied.clone();
                    next.reset(s.pages.metric);
                    s.apply_usage_filters(next, cx);
                },
            ))
    }

    pub(super) fn usage_filters(
        &self,
        pane: Div,
        draft: &UsageFilters,
        cx: &Context<'_, Self>,
    ) -> Div {
        let limits = self.pages.metric == Metric::Limits;
        let data = self.pages.limits.as_ref().and_then(|r| r.as_ref().ok());
        let mut providers = vec![("All providers".to_owned(), None)];
        if limits {
            for row in data.into_iter().flat_map(|d| &d.rows) {
                if !providers.iter().any(|(p, _)| p == &row.provider) {
                    providers.push((
                        row.provider.clone(),
                        row.provider
                            .to_ascii_lowercase()
                            .parse::<AgentProvider>()
                            .ok(),
                    ));
                }
            }
        } else {
            providers.extend(AgentProvider::ALL.map(|p| (p.label().to_owned(), Some(p))));
        }
        let mut list = card(CardVariant::Subtle).flex().flex_col().gap_1().p_1();
        for (i, (name, provider)) in providers.into_iter().enumerate() {
            let bit = provider.map(usage_provider_bit);
            let value = (i != 0).then(|| name.clone());
            let selected = if limits {
                draft.limit_provider == value
            } else if draft.query.providers == ALL_USAGE_PROVIDERS {
                i == 0
            } else {
                bit.is_some_and(|b| draft.query.providers & b != 0)
            };
            let item = bruhs_ui::touch::choice_row(
                ("provider", i),
                &name,
                "",
                provider.map(bruhs_ui::composer::provider_logo_path),
                selected,
            )
            .aria_label(format!("Show {name}"));
            list = list.child(activate_control(item, true, cx, move |s, _, cx| {
                if let Some(draft) = &mut s.pages.pending {
                    if limits {
                        draft.limit_provider = value.clone();
                    } else {
                        draft.query.providers = toggle_provider(draft.query.providers, bit);
                    }
                    cx.notify();
                }
            }));
        }
        let pane = pane
            .child(section("filter-providers", "Providers"))
            .child(list);
        let names = if limits {
            data.map(|d| &d.environments)
        } else {
            self.pages
                .history
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .map(|d| &d.environments)
        };
        let mut environments = vec![
            "All environments".to_owned(),
            bruhs_models::agent_extensions::THIS_COMPUTER.into(),
        ];
        for name in names.into_iter().flatten() {
            if !environments.contains(name) {
                environments.push(name.clone());
            }
        }
        let mut list = card(CardVariant::Subtle).flex().flex_col().gap_1().p_1();
        for (i, name) in environments.into_iter().enumerate() {
            let value = (i != 0).then(|| name.clone());
            let selected = if limits {
                draft.limit_environment == value
            } else {
                draft
                    .query
                    .environments
                    .as_ref()
                    .map_or_else(|| i == 0, |names| names.contains(&name))
            };
            let item = bruhs_ui::touch::choice_row(("environment", i), &name, "", None, selected)
                .aria_label(format!("Show {name}"));
            list = list.child(activate_control(item, true, cx, move |s, _, cx| {
                if let Some(draft) = &mut s.pages.pending {
                    if limits {
                        draft.limit_environment = value.clone();
                    } else {
                        toggle_environment(&mut draft.query.environments, value.clone());
                    }
                    cx.notify();
                }
            }));
        }
        pane.child(section("filter-environments", "Environments"))
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{usage_provider_bit, AgentProvider, Metric, MobileUsageQuery, UsageFilters};

    #[test]
    fn mobile_usage_reset_keeps_the_period_and_other_report_filters() {
        let mut applied = UsageFilters {
            query: MobileUsageQuery {
                days: 7,
                providers: usage_provider_bit(AgentProvider::Codex)
                    | usage_provider_bit(AgentProvider::Claude),
                environments: Some(vec!["Local".into()]),
            },
            limit_environment: Some("Remote".into()),
            limit_provider: Some("Claude".into()),
        };
        assert_eq!(applied.summary(Metric::Cost), "2 providers · Local");
        let mut draft = applied.clone();
        draft.reset(Metric::Tokens);
        assert!(applied.filtered(Metric::Tokens));
        assert!(!draft.filtered(Metric::Cost));
        assert_eq!(draft.query.days, 7);
        assert_eq!(draft.summary(Metric::Limits), "Claude · Remote");
        assert!(applied.requires_reload(&draft, Metric::Cost));
        applied.reset(Metric::Limits);
        assert!(!applied.filtered(Metric::Limits));
        assert_eq!(applied.summary(Metric::Tokens), "2 providers · Local");
    }

    #[test]
    fn mobile_usage_only_a_new_environment_refetches_limits() {
        let applied = UsageFilters::default();
        let mut draft = applied.clone();
        draft.limit_provider = Some("Codex".into());
        assert!(draft.filtered(Metric::Limits));
        assert!(!applied.requires_reload(&draft, Metric::Limits));
        draft.limit_environment = Some("Local".into());
        assert!(applied.requires_reload(&draft, Metric::Limits));
        assert!(!applied.requires_reload(&draft, Metric::Tokens));
    }
}
