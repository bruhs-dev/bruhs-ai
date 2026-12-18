use super::*;
use bruhs_core::agent_extensions::{directory, edit_usage_model_prices_at, usage_model_pricing_at};
use bruhs_core::delivery::writer::desktop_state_file;
use bruhs_core::usage_hubs::linked::{self, PriceDestination};
use bruhs_models::agent_extensions::{TokenPrice, UsageModelPricing, UsageModelPricingChange};
use bruhs_models::logic::usage_prices::{self as price_rules, PriceInput, PriceSource, Tier};
use bruhs_ui::checkbox::Checkbox;
use bruhs_ui::input::{Input, InputState};
use futures_util::{stream, StreamExt};
use std::{cell::Cell, collections::BTreeSet};

mod batch;
use batch::{Attempt, Batch, PriceRows};

const RATE_LABELS: [&str; 4] = ["Input", "Output", "Cache read", "Cache write"];
const SOURCES: [PriceSource; 3] = [PriceSource::Rates, PriceSource::Alias, PriceSource::None];

#[derive(Clone)]
enum PriceTarget {
    Local,
    Linked(PriceDestination),
}

impl PriceTarget {
    fn name(&self) -> &str {
        match self {
            Self::Local => LOCAL,
            Self::Linked(destination) => &destination.name,
        }
    }

    async fn discover() -> (Vec<Self>, Option<String>) {
        let mut targets = vec![Self::Local];
        match linked::price_destinations(desktop_state_file().as_deref()).await {
            Ok(destinations) => {
                let mut seen = BTreeSet::new();
                targets.extend(
                    destinations
                        .into_iter()
                        .filter(|d| seen.insert(d.id))
                        .map(Self::Linked),
                );
                (targets, None)
            }
            Err(_) => (targets, Some("Could not read linked environments.".into())),
        }
    }

    async fn tunnels(
        destination: &PriceDestination,
    ) -> Option<bruhs_models::remote_hosts::RemoteHostSnapshot> {
        if destination.needs_tunnel() {
            ServerClient::workbench_client()
                .remote_hosts(None)
                .await
                .ok()
        } else {
            None
        }
    }

    async fn load(&self) -> Result<PriceRows, String> {
        match self {
            Self::Local => tokio::task::spawn_blocking(|| {
                directory()
                    .and_then(|root| usage_model_pricing_at(&root))
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())?,
            Self::Linked(target) => {
                let path = desktop_state_file().ok_or("The environments store is unavailable.")?;
                let tunnels = Self::tunnels(target).await;
                linked::read_model_prices(&path, target, tunnels.as_ref()).await
            }
        }
    }

    async fn save(&self, changes: Vec<UsageModelPricingChange>) -> Result<(), String> {
        match self {
            Self::Local => tokio::task::spawn_blocking(move || {
                directory()
                    .and_then(|root| edit_usage_model_prices_at(&root, changes))
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())?,
            Self::Linked(target) => {
                let path = desktop_state_file().ok_or("The environments store is unavailable.")?;
                let tunnels = Self::tunnels(target).await;
                linked::save_model_prices(&path, target, tunnels.as_ref(), &changes).await
            }
        }
    }

    async fn apply(
        &self,
        attempt: Attempt,
    ) -> (
        Option<PriceRows>,
        Result<Vec<UsageModelPricingChange>, String>,
    ) {
        let fetched;
        let rows = if let Some(rows) = &attempt.rows {
            rows
        } else {
            fetched = match self.load().await {
                Ok(rows) => rows,
                Err(error) => return (None, Err(error)),
            };
            &fetched
        };
        let result = async {
            let changes = attempt.changes(rows)?;
            if !changes.is_empty() {
                self.save(changes.clone()).await?;
            }
            Ok(changes)
        }
        .await;
        (attempt.rows.is_none().then(|| rows.clone()), result)
    }
}

fn initial_selection(
    targets: &[PriceTarget],
    scope: Option<&[String]>,
) -> (BTreeSet<usize>, Option<String>) {
    let Some(names) = scope else {
        return ((0..targets.len()).collect(), None);
    };
    let mut selected = BTreeSet::new();
    for name in names {
        let mut matches = targets
            .iter()
            .enumerate()
            .filter(|(_, target)| target.name() == name);
        if let Some((index, _)) = matches.next() {
            if name == LOCAL || matches.next().is_none() {
                selected.insert(index);
                continue;
            }
            return (
                BTreeSet::new(),
                Some(
                    "More than one environment has this name. Choose where to apply changes."
                        .into(),
                ),
            );
        }
        return (BTreeSet::new(), Some("Link an environment grant that allows editing model prices, or choose another destination.".into()));
    }
    (selected, None)
}

fn price_summary(row: &UsageModelPricing) -> String {
    if let Some(alias) = &row.alias {
        format!("Counts as {alias}")
    } else if let Some(price) = &row.price {
        format!(
            "${} input / ${} output",
            price.input_per_million, price.output_per_million
        )
    } else {
        "No price".into()
    }
}

fn saved_price_summary(row: &UsageModelPricing) -> String {
    let Some(price) = row.price.as_ref().filter(|_| row.alias.is_none()) else {
        return price_summary(row);
    };
    let rates = |rates: TokenPrice| {
        format!(
            "${} input / ${} output / ${} cache read / ${} cache write",
            rates.input_per_million,
            rates.output_per_million,
            rates.cache_read_per_million,
            rates.cache_write_per_million
        )
    };
    let standard = rates(price.standard());
    match price.fast {
        Some(fast) => format!("Standard {standard}. Fast {}.", rates(fast)),
        None => standard,
    }
}

pub(super) struct PricePage {
    targets: Vec<PriceTarget>,
    batch: Batch,
    back_focus: FocusHandle,
    target_focus: FocusHandle,
    scroll: ScrollHandle,
    request: Option<Task<()>>,
    form: Option<PriceForm>,
    choosing_targets: bool,
    loading: bool,
    saving: bool,
    error: Option<String>,
}

impl PricePage {
    pub(super) fn saving(&self) -> bool {
        self.saving
    }

    fn selection_label(&self) -> String {
        let count = self.batch.selected.len();
        match count {
            0 => "Choose environments".into(),
            1 => self.targets[*self
                .batch
                .selected
                .first()
                .expect("one selected environment")]
            .name()
            .into(),
            _ if count == self.targets.len() => "All environments".into(),
            _ => format!("{count} environments"),
        }
    }

    fn targets_locked(&self) -> bool {
        self.loading || self.saving || !self.batch.drafts.is_empty()
    }
}

/// The Model prices form for one model on every chosen environment
/// (BNLE-123). What it may write, and what blank and differing fields mean,
/// is `bruhs_models::logic::usage_prices`, shared with the server's form.
struct PriceForm {
    model: Entity<InputState>,
    existing_model: Option<String>,
    /// `None` until chosen when the environments price the model differently.
    source: Option<PriceSource>,
    alias: Entity<InputState>,
    /// By tier (standard, fast), then field.
    rates: [[Entity<InputState>; 4]; 2],
    drop_fast: bool,
    has_fast: bool,
    /// One line per field the chosen environments disagree on.
    differences: Vec<String>,
    _input_observers: Vec<Subscription>,
}

fn input(
    value: Option<String>,
    differs: &str,
    window: &mut Window,
    cx: &mut Context<'_, UsageWindow>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let input = InputState::new(window, cx);
        match value {
            Some(value) => input.default_value(value),
            None => input.placeholder(differs.to_owned()),
        }
    })
}

impl PriceForm {
    fn new(
        model: Option<String>,
        rows: &[(&str, &UsageModelPricing)],
        scroll: &ScrollHandle,
        window: &mut Window,
        cx: &mut Context<'_, UsageWindow>,
    ) -> Self {
        let view = price_rules::compare(rows);
        let rates = Tier::ALL.map(|tier| {
            std::array::from_fn(|field| {
                let value = view
                    .rate(tier, field)
                    .same()
                    .map(|value| value.map_or_else(String::new, |value| value.to_string()));
                input(value, "Differs", window, cx)
            })
        });
        let alias = input(
            view.alias
                .same()
                .map(|alias| alias.clone().unwrap_or_default()),
            "Differs, leave blank to keep",
            window,
            cx,
        );
        let model_input = input(Some(model.clone().unwrap_or_default()), "", window, cx);
        // The scroll container's children: ID, source, alias or help, then the
        // Standard and Fast rate sections.
        let input_observers = [(&model_input, 0), (&alias, 2)]
            .into_iter()
            .chain(rates[0].iter().map(|field| (field, 3)))
            .chain(rates[1].iter().map(|field| (field, 4)))
            .map(|(field, row)| {
                let scroll = scroll.clone();
                let focus = field.focus_handle(cx);
                cx.on_focus(&focus, window, move |_, _, cx| {
                    let scroll = scroll.clone();
                    let view = cx.entity_id();
                    cx.defer(move |cx| {
                        scroll.scroll_to_item(row);
                        cx.notify(view);
                    });
                })
            })
            .collect::<Vec<_>>();
        Self {
            model: model_input,
            existing_model: model,
            source: view.source.same().copied(),
            alias,
            rates,
            drop_fast: false,
            has_fast: rows
                .iter()
                .any(|(_, row)| row.price.as_ref().is_some_and(|price| price.fast.is_some())),
            differences: price_rules::differences(&view),
            _input_observers: input_observers,
        }
    }

    /// What the form holds now.
    fn input(&self, cx: &App) -> PriceInput {
        let text = |field: &Entity<InputState>| field.read(cx).value().to_string();
        PriceInput {
            model: self.model.read(cx).value().trim().to_owned(),
            source: self.source,
            alias: text(&self.alias),
            drop_fast: self.drop_fast,
            rates: self
                .rates
                .each_ref()
                .map(|tier| tier.each_ref().map(|field| text(field))),
        }
    }
}

impl UsageWindow {
    fn pricing_scope(&self, local_model: bool) -> Option<Vec<String>> {
        if local_model {
            return Some(vec![LOCAL.into()]);
        }
        if self.view == View::Limits {
            self.environment
                .clone()
                .map(|environment| vec![environment])
        } else {
            self.selected_environments.clone()
        }
    }

    pub(super) fn open_model_prices(
        &mut self,
        model: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.credit.pending {
            return;
        }
        self.open_filter = None;
        let scope = self.pricing_scope(model.is_some());
        let back_focus = cx.focus_handle().tab_stop(true);
        window.focus(&back_focus, cx);
        let mut page = PricePage {
            targets: Vec::new(),
            batch: Batch::default(),
            back_focus,
            target_focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            request: None,
            form: None,
            choosing_targets: false,
            loading: false,
            saving: false,
            error: None,
        };
        if cx.try_global::<DesktopState>().is_none() {
            page.error = Some("The desktop pricing service is unavailable.".into());
            self.prices = Some(page);
            cx.notify();
            return;
        }
        page.loading = true;
        let task = crate::app_state::spawn_tokio(cx, PriceTarget::discover());
        page.request = Some(cx.spawn_in(window, async move |this, cx| {
            let (targets, problem) = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(page) = &mut this.prices else { return };
                let (selected, hint) = initial_selection(&targets, scope.as_deref());
                page.batch.names = targets
                    .iter()
                    .map(|target| target.name().to_owned())
                    .collect();
                page.targets = targets;
                page.batch.selected = selected;
                page.error = hint.or(problem);
                page.loading = false;
                this.refresh_price_rows(model, window, cx);
                cx.notify();
            });
        }));
        self.prices = Some(page);
        cx.notify();
    }

    fn refresh_price_rows(
        &mut self,
        model: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = &mut self.prices else { return };
        if page.loading || page.saving || page.batch.selected.is_empty() {
            return;
        }
        let targets = page
            .batch
            .pending_targets()
            .map(|index| (index, page.targets[index].clone()))
            .collect::<Vec<_>>();
        // A completed batch can still be refreshed to inspect current values.
        let targets = if targets.is_empty() {
            page.batch
                .selected
                .iter()
                .map(|&index| (index, page.targets[index].clone()))
                .collect()
        } else {
            targets
        };
        page.loading = true;
        let (send, receive) = async_channel::unbounded();
        let task = crate::app_state::spawn_tokio(cx, async move {
            let mut reads = stream::iter(
                targets
                    .into_iter()
                    .map(|(index, target)| async move { (index, target.load().await) }),
            )
            .buffer_unordered(4);
            while let Some(result) = reads.next().await {
                if send.send(result).await.is_err() {
                    break;
                }
            }
        });
        page.request = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok((index, result)) = receive.recv().await {
                let _ = this.update_in(cx, |this, _, cx| {
                    let Some(page) = &mut this.prices else { return };
                    match result {
                        Ok(rows) => page.batch.loaded(index, rows),
                        Err(error) => {
                            page.batch.unavailable.insert(index, error);
                        }
                    }
                    cx.notify();
                });
            }
            task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(page) = &mut this.prices else { return };
                page.loading = false;
                if model.is_some() {
                    this.edit_price_row(model, window, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn change_price_targets(
        &mut self,
        index: Option<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = &mut self.prices else { return };
        if page.targets_locked() {
            return;
        }
        match (index, checked) {
            (Some(index), true) => {
                page.batch.selected.insert(index);
            }
            (Some(index), false) => {
                page.batch.selected.remove(&index);
            }
            (None, true) => {
                page.batch.selected = (0..page.targets.len()).collect();
            }
            (None, false) => {
                page.batch.selected.clear();
            }
        }
        page.batch.outcomes.clear();
        page.error = None;
        if page.batch.selected.iter().any(|index| {
            !page.batch.rows.contains_key(index) && !page.batch.unavailable.contains_key(index)
        }) {
            self.refresh_price_rows(None, window, cx);
        }
        cx.notify();
    }

    pub(super) fn back_from_model_prices(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = &mut self.prices else { return };
        if page.saving {
            return;
        }
        if page.choosing_targets {
            page.choosing_targets = false;
            window.focus(&page.target_focus, cx);
            cx.notify();
            return;
        }
        if page.form.take().is_some() {
            page.error = None;
            page.scroll.set_offset(Point::default());
            window.focus(&page.back_focus, cx);
        } else {
            self.prices = None;
            window.focus(&self.usage_focus, cx);
            self.reconcile_visible_history(cx);
        }
        cx.notify();
    }

    fn edit_price_row(
        &mut self,
        model: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = &mut self.prices else { return };
        if page.batch.selected.is_empty() || page.loading || page.saving || page.batch.is_retry() {
            return;
        }
        let rows = model
            .as_ref()
            .map_or_else(Vec::new, |id| page.batch.effective_rows(id));
        let named = rows
            .iter()
            .map(|(index, row)| (page.targets[*index].name(), row))
            .collect::<Vec<_>>();
        let form = PriceForm::new(model, &named, &page.scroll, window, cx);
        let focus = match (form.source, form.existing_model.is_some()) {
            (_, false) => &form.model,
            (Some(PriceSource::Alias), true) => &form.alias,
            (Some(PriceSource::Rates), true) => &form.rates[0][0],
            _ => &form.model,
        };
        focus.update(cx, |field, cx| field.focus(window, cx));
        page.choosing_targets = false;
        page.form = Some(form);
        page.scroll.set_offset(Point::default());
        page.error = None;
        cx.notify();
    }

    fn choose_price_source(&mut self, source: PriceSource, cx: &mut Context<'_, Self>) {
        let Some(page) = &mut self.prices else { return };
        if page.saving {
            return;
        }
        if let Some(form) = &mut page.form {
            form.source = Some(source);
            cx.notify();
        }
    }

    fn stage_price_row(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(page) = &mut self.prices else { return };
        let Some(form) = &page.form else { return };
        if page.saving || page.loading || page.batch.is_retry() {
            return;
        }
        let input = form.input(cx);
        let result = if form.existing_model.is_none()
            && page.batch.model_ids().contains(input.model.as_str())
        {
            Err("This model already has settings. Open its row to edit it.".to_owned())
        } else {
            page.batch.stage(input)
        };
        if let Err(error) = result {
            page.error = Some(error);
            cx.notify();
            return;
        }
        self.back_from_model_prices(window, cx);
    }

    fn save_price_rows(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(page) = &mut self.prices else { return };
        if page.saving
            || page.loading
            || page.form.is_some()
            || page.batch.drafts.is_empty()
            || page
                .batch
                .drafts
                .keys()
                .any(|id| page.batch.conflict(id).is_some())
        {
            return;
        }
        let work = page
            .batch
            .attempts()
            .map(|attempt| (page.targets[attempt.index].clone(), attempt))
            .collect::<Vec<_>>();
        if work.is_empty() {
            return;
        }
        page.saving = true;
        page.choosing_targets = false;
        page.error = None;
        let (send, receive) = async_channel::unbounded();
        let task = crate::app_state::spawn_tokio(cx, async move {
            let mut writes = stream::iter(work.into_iter().map(|(target, attempt)| async move {
                let index = attempt.index;
                let (rows, result) = target.apply(attempt).await;
                (index, rows, result)
            }))
            .buffer_unordered(4);
            while let Some(result) = writes.next().await {
                if send.send(result).await.is_err() {
                    break;
                }
            }
        });
        page.request = Some(cx.spawn_in(window, async move |this, cx| {
            let mut wrote = false;
            while let Ok((index, rows, result)) = receive.recv().await {
                wrote |= result.as_ref().is_ok_and(|changes| !changes.is_empty());
                let _ = this.update_in(cx, |this, _, cx| {
                    if let Some(page) = &mut this.prices {
                        page.batch.settled(index, rows, result);
                        cx.notify();
                    }
                });
            }
            task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(page) = &mut this.prices else { return };
                page.saving = false;
                window.focus(&page.back_focus, cx);
                if wrote {
                    // Keep the settled chart visible until the replacement arrives.
                    this.invalidate_history_requests();
                    this.refresh_history(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn resolve_price_draft(&mut self, model: &str, keep: bool, cx: &mut Context<'_, Self>) {
        let Some(page) = &mut self.prices else { return };
        if page.saving || page.loading {
            return;
        }
        if keep {
            page.batch.rebase(model);
        } else {
            page.batch.drafts.remove(model);
        }
        if page.batch.drafts.is_empty() && page.batch.is_retry() {
            page.batch.outcomes.clear();
        }
        page.error = None;
        cx.notify();
    }

    pub(super) fn render_model_prices(
        &self,
        page: &PricePage,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let content = if let Some(form) = &page.form {
            self.render_price_form(form, page.saving, window, cx)
        } else {
            self.render_price_rows(page, cx)
        };
        let pending = page.batch.drafts.len();
        let back_label = if page.form.is_some() {
            "Back to model prices"
        } else {
            "Back to Usage"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(theme::rambutan_100())
            .font_family(theme::UI_FONT_FAMILY)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .border_b_1()
                    .border_color(theme::longan_800())
                    .child(
                        Self::button(
                            "usage-prices-back",
                            "Back",
                            WebButtonVariant::Ghost,
                            page.saving,
                            cx,
                            |this, window, cx| this.back_from_model_prices(window, cx),
                        )
                        .aria_label(back_label)
                        .track_focus(&page.back_focus),
                    )
                    .child(title("Model prices").flex_1())
                    .when(page.form.is_some(), |el| {
                        el.child(muted(page.selection_label()).truncate())
                    }),
            )
            .child(
                content
                    .id("usage-prices-scroll")
                    .track_scroll(&page.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .w_full()
                    .max_w(px(780.))
                    .mx_auto()
                    .p_4(),
            )
            .when_some(page.error.as_ref(), |el, error| {
                el.child(
                    muted(error.clone())
                        .id("usage-price-error")
                        .role(Role::Alert)
                        .aria_label(error.clone())
                        .text_color(theme::lychee_400())
                        .px_4()
                        .py_2(),
                )
            })
            .when(page.form.is_some() || pending > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .p_3()
                        .border_t_1()
                        .border_color(theme::longan_800())
                        .when(page.form.is_some(), |el| {
                            el.child(Self::button(
                                "usage-price-cancel",
                                "Cancel",
                                WebButtonVariant::Ghost,
                                page.saving,
                                cx,
                                |this, window, cx| this.back_from_model_prices(window, cx),
                            ))
                        })
                        .when(page.form.is_none(), |el| {
                            el.child(muted(format!("{pending} pending")).flex_1())
                                .child(Self::button(
                                    "usage-prices-refresh",
                                    "Refresh saved values",
                                    WebButtonVariant::Ghost,
                                    page.loading || page.saving,
                                    cx,
                                    |this, window, cx| this.refresh_price_rows(None, window, cx),
                                ))
                                .child(Self::button(
                                    "usage-prices-discard",
                                    "Discard pending changes",
                                    WebButtonVariant::Ghost,
                                    page.loading || page.saving,
                                    cx,
                                    |this, window, cx| {
                                        let Some(page) = &mut this.prices else { return };
                                        if page.saving || page.loading {
                                            return;
                                        }
                                        page.batch.drafts.clear();
                                        page.batch.outcomes.clear();
                                        page.error = None;
                                        window.focus(&page.back_focus, cx);
                                        cx.notify();
                                    },
                                ))
                        })
                        .child(if page.form.is_some() {
                            Self::button(
                                "usage-price-stage",
                                "Stage change",
                                WebButtonVariant::Primary,
                                false,
                                cx,
                                |this, window, cx| this.stage_price_row(window, cx),
                            )
                            .debug_selector(|| "usage-price-stage".into())
                        } else {
                            Self::button(
                                "usage-price-save",
                                if page.saving {
                                    "Saving…"
                                } else if page.batch.is_retry() {
                                    "Retry failed saves"
                                } else {
                                    "Save changes"
                                },
                                WebButtonVariant::Primary,
                                page.saving
                                    || page.loading
                                    || page
                                        .batch
                                        .drafts
                                        .keys()
                                        .any(|id| page.batch.conflict(id).is_some()),
                                cx,
                                |this, window, cx| this.save_price_rows(window, cx),
                            )
                            .debug_selector(|| "usage-price-save".into())
                        }),
                )
            })
    }

    fn render_price_targets(&self, page: &PricePage, cx: &Context<'_, Self>) -> Div {
        let selection = page.selection_label();
        let selectable = page.targets.len() > 1 || page.batch.selected.is_empty();
        let target_checkbox = |index: Option<usize>, name: String, checked: bool| {
            let id = index.map_or_else(
                || "usage-price-all-targets".into(),
                |index| format!("usage-price-target-{index}"),
            );
            let view = cx.entity().downgrade();
            Checkbox::new(SharedString::from(id.clone()))
                .debug_selector(id)
                .label(name)
                .checked(checked)
                .disabled(page.targets_locked())
                .on_click(move |checked, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.change_price_targets(index, *checked, window, cx)
                    });
                })
        };
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let observed = bounds.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(muted("Apply to"))
                    .when_else(
                        selectable,
                        |el| {
                            let available = !page.loading && !page.saving;
                            let toggle = Self::button(
                                "usage-price-targets",
                                selection.clone(),
                                WebButtonVariant::Outline,
                                !available,
                                cx,
                                |this, _, cx| {
                                    if let Some(page) = &mut this.prices {
                                        page.choosing_targets = !page.choosing_targets;
                                        cx.notify();
                                    }
                                },
                            )
                            .max_w(px(260.))
                            .aria_label(format!("Apply to {selection}"))
                            .aria_expanded(page.choosing_targets)
                            .track_focus(&page.target_focus)
                            .debug_selector(|| "usage-price-targets".into())
                            .child(
                                svg()
                                    .path(bruhs_ui::icons::CHEVRON_DOWN)
                                    .size(px(12.))
                                    .text_color(theme::rambutan_400()),
                            );
                            let chooser = div()
                                .relative()
                                .min_w_0()
                                .on_children_prepainted(move |children, _, _| {
                                    if let Some(first) = children.first() {
                                        observed.set(*first);
                                    }
                                })
                                .child(toggle)
                                .when(page.choosing_targets, |el| {
                                    let menu =
                                        bruhs_ui::card::popover_card("usage-price-target-menu")
                                            .role(Role::Group)
                                            .aria_label("Pricing environments")
                                            .min_w(px(184.))
                                            .max_w(px(328.))
                                            .max_h(px(220.))
                                            .p_2()
                                            .gap_2()
                                            .overflow_y_scroll()
                                            .when(page.targets.len() > 1, |el| {
                                                el.child(
                                                    div()
                                                        .pb_2()
                                                        .border_b_1()
                                                        .border_color(theme::longan_800())
                                                        .child(target_checkbox(
                                                            None,
                                                            "All environments".into(),
                                                            page.batch.selected.len()
                                                                == page.targets.len(),
                                                        )),
                                                )
                                            })
                                            .children(page.targets.iter().enumerate().map(
                                                |(index, target)| {
                                                    target_checkbox(
                                                        Some(index),
                                                        target.name().into(),
                                                        page.batch.selected.contains(&index),
                                                    )
                                                },
                                            ))
                                            .on_mouse_down_out(cx.listener(
                                                move |this, event: &MouseDownEvent, _, cx| {
                                                    if !bounds.get().contains(&event.position) {
                                                        if let Some(page) = &mut this.prices {
                                                            page.choosing_targets = false;
                                                            cx.notify();
                                                        }
                                                    }
                                                },
                                            ));
                                    el.child(div().absolute().top_0().left_0().child(
                                        bruhs_ui::menu_popover::menu_popover(
                                            size(px(184.), px(theme::CONTROL_SM_PX)),
                                            menu.into_any_element(),
                                        ),
                                    ))
                                });
                            el.child(chooser)
                        },
                        |el| el.child(title(selection.clone())),
                    ),
            )
            .children(page.batch.selected.iter().filter_map(|index| {
                let outcome = page.batch.outcomes.get(index);
                let (status, error) = match outcome {
                    Some(Ok(())) => ("Saved", None),
                    _ if page.saving => ("Saving…", None),
                    Some(Err(error)) => ("Not saved", Some(error.as_str())),
                    None => (
                        "Unavailable",
                        Some(page.batch.unavailable.get(index)?.as_str()),
                    ),
                };
                let name = page.targets[*index].name();
                Some(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(title(name.to_owned()))
                        .child(
                            muted(status)
                                .when(error.is_some(), |el| el.text_color(theme::lychee_400())),
                        )
                        .when_some(error, |el, error| el.child(muted(error.to_owned()))),
                )
            }))
    }

    fn render_price_rows(&self, page: &PricePage, cx: &Context<'_, Self>) -> Div {
        let ids = page.batch.model_ids();
        let busy = page.loading || page.saving;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(!page.targets.is_empty(), |el| {
                el.child(self.render_price_targets(page, cx))
            })
            .when(page.loading, |el| el.child(muted("Loading model prices…")))
            .when(!page.batch.selected.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(muted(
                            "USD per million tokens. Bruhs estimates the cost of measured turns from them.",
                        ))
                        .when(
                            page.batch.drafts.is_empty() && !page.batch.unavailable.is_empty(),
                            |el| {
                                el.child(Self::button(
                                    "usage-prices-retry",
                                    "Refresh saved values",
                                    WebButtonVariant::Ghost,
                                    busy,
                                    cx,
                                    |this, window, cx| this.refresh_price_rows(None, window, cx),
                                ))
                            },
                        )
                        .child(
                            Self::button(
                                "usage-price-add",
                                "Add model",
                                WebButtonVariant::Outline,
                                busy || page.batch.is_retry(),
                                cx,
                                |this, window, cx| this.edit_price_row(None, window, cx),
                            )
                            .debug_selector(|| "usage-price-add".into()),
                        ),
                )
            })
            .when(
                ids.is_empty() && !busy && !page.batch.rows.is_empty(),
                |el| el.child(muted("No model prices set.")),
            )
            .children(ids.into_iter().map(|id| {
                let pending = page.batch.drafts.contains_key(id);
                let conflict = page.batch.conflict(id);
                let rows = page.batch.effective_rows(id);
                let summary = rows.first().map_or_else(String::new, |(_, first)| {
                    if rows
                        .iter()
                        .all(|(_, row)| price_rules::same_row(row, first))
                    {
                        price_summary(first)
                    } else {
                        "Differs by environment".into()
                    }
                });
                let model = id.to_owned();
                let discard = model.clone();
                let keep = model.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded(px(8.))
                    .bg(theme::longan_900())
                    .child(
                        Self::button(
                            SharedString::from(format!("usage-price-row-{id}")),
                            id.to_owned(),
                            WebButtonVariant::Ghost,
                            busy || conflict.is_some() || page.batch.is_retry(),
                            cx,
                            move |this, window, cx| {
                                this.edit_price_row(Some(model.clone()), window, cx)
                            },
                        )
                        .aria_label(format!("Edit model price for {id}"))
                        .w_full()
                        .justify_between()
                        .gap_3()
                        .child(muted(summary).truncate()),
                    )
                    .when_some(conflict.as_ref(), |el, (index, saved)| {
                        el.child(
                            muted(format!(
                                "Saved on {}. {}",
                                page.targets[*index].name(),
                                saved_price_summary(saved)
                            ))
                            .text_color(theme::lychee_400()),
                        )
                    })
                    .when(pending, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(muted("Pending").flex_1())
                                .when(conflict.is_some(), |el| {
                                    el.child(
                                        Self::button(
                                            SharedString::from(format!("usage-price-keep-{id}")),
                                            "Keep draft",
                                            WebButtonVariant::Outline,
                                            busy,
                                            cx,
                                            move |this, _, cx| {
                                                this.resolve_price_draft(&keep, true, cx)
                                            },
                                        )
                                        .aria_label(format!("Keep draft for {id}")),
                                    )
                                })
                                .child(
                                    Self::button(
                                        SharedString::from(format!("usage-price-discard-{id}")),
                                        "Discard draft",
                                        WebButtonVariant::Ghost,
                                        busy,
                                        cx,
                                        move |this, _, cx| {
                                            this.resolve_price_draft(&discard, false, cx)
                                        },
                                    )
                                    .aria_label(format!("Discard draft for {id}")),
                                ),
                        )
                    })
            }))
    }

    fn render_price_form(
        &self,
        form: &PriceForm,
        saving: bool,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Div {
        let field = |label: &str, aria_label: &str, state: &Entity<InputState>, read_only: bool| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(muted(label.to_owned()))
                .child(
                    Input::new(state)
                        .aria_label(aria_label.to_owned())
                        .readonly(read_only)
                        .disabled(saving),
                )
        };
        let compact = bruhs_ui::zoom::css_px(window.viewport_size().width) < 760.;
        let rates = |tier: Tier| {
            let name = match tier {
                Tier::Standard => "Standard",
                Tier::Fast => "Fast",
            };
            let states = &form.rates[usize::from(tier == Tier::Fast)];
            let pair = |start: usize| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_3()
                    .children((start..start + 2).map(|index| {
                        field(
                            RATE_LABELS[index],
                            &format!(
                                "{name} {}, USD per million tokens",
                                RATE_LABELS[index].to_lowercase()
                            ),
                            &states[index],
                            false,
                        )
                    }))
            };
            let view = cx.entity().downgrade();
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(title(if tier == Tier::Fast {
                            "Fast (optional)".to_owned()
                        } else {
                            name.to_owned()
                        }))
                        .when(tier == Tier::Fast && form.has_fast, |el| {
                            el.child(
                                Checkbox::new("usage-price-drop-fast")
                                    .debug_selector("usage-price-drop-fast")
                                    .label("Remove fast rates")
                                    .checked(form.drop_fast)
                                    .disabled(saving)
                                    .on_click(move |checked, _, cx| {
                                        let _ = view.update(cx, |this, cx| {
                                            if let Some(form) = this
                                                .prices
                                                .as_mut()
                                                .and_then(|page| page.form.as_mut())
                                            {
                                                form.drop_fast = *checked;
                                                cx.notify();
                                            }
                                        });
                                    }),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .when(compact, |el| el.flex_col())
                        .child(pair(0))
                        .child(pair(2)),
                )
        };
        let view = cx.entity().downgrade();
        let choices = bruhs_ui::tabs::Tabs::new(
            "usage-price-source",
            "Price it with",
            bruhs_ui::tabs::TabStyle::Segmented,
            form.source
                .and_then(|source| SOURCES.iter().position(|choice| *choice == source))
                .unwrap_or(SOURCES.len()),
        )
        .radio()
        .self_start()
        .items(SOURCES.map(|source| {
            let id = format!("usage-price-source-{source:?}").to_lowercase();
            bruhs_ui::tabs::TabItem::new(SharedString::from(id.clone()), source.choice())
                .debug_selector(id)
                .disabled(saving)
                .child(source.choice())
        }))
        .on_select(move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                if let Some(source) = SOURCES.get(index) {
                    this.choose_price_source(*source, cx);
                }
            });
        });
        let rates_shown = form.source == Some(PriceSource::Rates);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                field(
                    "Model ID",
                    "Model ID",
                    &form.model,
                    form.existing_model.is_some(),
                )
                .flex_none(),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(muted("Price it with"))
                    .child(choices),
            )
            .child(match form.source {
                Some(PriceSource::Alias) => field(
                    "Model to count it as",
                    "Model to count it as",
                    &form.alias,
                    false,
                )
                .flex_none(),
                Some(PriceSource::Rates) => div().flex_none().child(muted(
                    "USD per million tokens. A blank field keeps each environment’s value. Use 0 when there is no charge.",
                )),
                Some(PriceSource::None) => div()
                    .flex_none()
                    .child(muted("Turns with this model show as unpriced.")),
                None => div()
                    .flex_none()
                    .child(muted("These environments price this model differently. Choose how to price it.")),
            })
            .child(if rates_shown {
                rates(Tier::Standard)
            } else {
                div()
            })
            .child(if rates_shown { rates(Tier::Fast) } else { div() })
            .when(!form.differences.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .id("usage-price-differences")
                        .debug_selector(|| "usage-price-differences".into())
                        .role(Role::List)
                        .aria_label("Where environments differ")
                        .children(form.differences.iter().map(|line| muted(line.clone()))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::core::prelude::v1::test;

    fn with_empty_prices(_: &mut Window, cx: &mut Context<'_, UsageWindow>) -> UsageWindow {
        let mut usage = UsageWindow::new(cx);
        let mut batch = Batch {
            names: vec![LOCAL.into(), "studio".into()],
            selected: BTreeSet::from([0]),
            ..Default::default()
        };
        batch.loaded(0, PriceRows::new());
        usage.prices = Some(PricePage {
            targets: vec![PriceTarget::Local],
            batch,
            back_focus: cx.focus_handle().tab_stop(true),
            target_focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            request: None,
            form: None,
            choosing_targets: false,
            loading: false,
            saving: false,
            error: None,
        });
        usage
    }

    #[gpui::test]
    fn pricing_follows_the_environment_filter_and_keeps_set_price_local(cx: &mut TestAppContext) {
        let usage = cx.update(|cx| {
            cx.new(|cx| {
                let mut view = UsageWindow::new(cx);
                view.view = View::Cost;
                view.selected_environments = Some(vec!["Fixture environment".into()]);
                view
            })
        });
        usage.read_with(cx, |view, _| {
            assert_eq!(
                view.pricing_scope(false),
                Some(vec!["Fixture environment".into()])
            );
            assert_eq!(view.pricing_scope(true), Some(vec![LOCAL.into()]));
        });
        let (selection, error) =
            initial_selection(&[PriceTarget::Local], Some(&["Fixture environment".into()]));
        assert!(selection.is_empty());
        assert!(error.is_some());
        let (selection, error) = initial_selection(&[PriceTarget::Local], Some(&[]));
        assert!(selection.is_empty());
        assert!(error.is_none());
    }

    #[gpui::test]
    fn pricing_reveals_a_focused_rate_in_a_short_window(cx: &mut TestAppContext) {
        cx.update(bruhs_ui::init);
        let (usage, visual) = cx.add_window_view(with_empty_prices);
        visual.simulate_resize(size(px(640.), px(480.)));
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        usage.update_in(visual, |view, window, cx| {
            view.edit_price_row(Some("codex/fixture".into()), window, cx);
            view.choose_price_source(PriceSource::Rates, cx);
        });
        visual.run_until_parked();
        usage.read_with(visual, |view, _| {
            let scroll = &view.prices.as_ref().unwrap().scroll;
            let section = scroll.bounds_for_item(4).expect("Fast rate section");
            assert!(
                section.bottom() > scroll.bounds().bottom(),
                "the fixture should overflow: {section:?} in {:?}",
                scroll.bounds()
            );
        });
        usage.update_in(visual, |view, window, cx| {
            let page = view.prices.as_ref().unwrap();
            let field = &page.form.as_ref().unwrap().rates[1][3];
            field.update(cx, |state, cx| state.focus(window, cx));
        });
        visual.run_until_parked();
        assert!(usage.read_with(visual, |view, _| {
            view.prices.as_ref().unwrap().scroll.offset().y < Pixels::ZERO
        }));
    }

    #[gpui::test]
    fn pricing_keeps_multiple_staged_models_separate_from_saved_rows(cx: &mut TestAppContext) {
        cx.update(bruhs_ui::init);
        let (usage, visual) = cx.add_window_view(with_empty_prices);
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        for (id, source, alias) in [
            ("codex/canonical", "usage-price-source-rates", ""),
            (
                "codex/preview",
                "usage-price-source-alias",
                "codex/canonical",
            ),
        ] {
            let add = visual.debug_bounds("usage-price-add").unwrap().center();
            visual.simulate_click(add, Modifiers::default());
            visual.run_until_parked();
            let choice = visual.debug_bounds(source).expect(source).center();
            visual.simulate_click(choice, Modifiers::default());
            visual.run_until_parked();
            usage.update_in(visual, |view, window, cx| {
                let form = view.prices.as_ref().unwrap().form.as_ref().unwrap();
                for (field, value) in [
                    (&form.model, id),
                    (&form.rates[0][0], "3"),
                    (&form.rates[0][1], "4"),
                    (&form.rates[0][2], "0.3"),
                    (&form.rates[0][3], "0"),
                    (&form.alias, alias),
                ] {
                    field.update(cx, |state, cx| state.set_value(value, window, cx));
                }
            });
            visual.run_until_parked();
            let stage = visual.debug_bounds("usage-price-stage").unwrap().center();
            visual.simulate_click(stage, Modifiers::default());
            visual.run_until_parked();
        }
        usage.read_with(visual, |view, _| {
            let page = view.prices.as_ref().unwrap();
            assert_eq!(page.error, None);
            assert!(page.form.is_none());
            assert!(page.batch.rows[&0].is_empty());
            assert_eq!(page.batch.drafts.len(), 2);
            let attempt = page.batch.attempts().next().unwrap();
            let changes = attempt.changes(&page.batch.rows[&0]).unwrap();
            assert!(changes[0].edit.price.is_some());
            // Counting as another model stores only the other model.
            assert_eq!(
                changes[1].edit,
                UsageModelPricing {
                    price: None,
                    alias: Some("codex/canonical".into())
                }
            );
        });
        assert!(visual.debug_bounds("usage-price-save").is_some());
    }

    fn two_environments(
        visual: &mut VisualTestContext,
        usage: &Entity<UsageWindow>,
        rows: [UsageModelPricing; 2],
    ) {
        usage.update_in(visual, |view, _, cx| {
            let page = view.prices.as_mut().unwrap();
            page.targets.push(PriceTarget::Local);
            for (index, row) in rows.into_iter().enumerate() {
                page.batch
                    .loaded(index, PriceRows::from([(FIXTURE.into(), row)]));
            }
            cx.notify();
        });
        visual.run_until_parked();
        for selector in ["usage-price-targets", "usage-price-target-1"] {
            let control = visual.debug_bounds(selector).unwrap().center();
            visual.simulate_click(control, Modifiers::default());
            visual.run_until_parked();
        }
        usage.update_in(visual, |view, window, cx| {
            assert_eq!(view.prices.as_ref().unwrap().batch.selected.len(), 2);
            view.edit_price_row(Some(FIXTURE.into()), window, cx);
        });
        visual.run_until_parked();
    }

    const FIXTURE: &str = "codex/fixture";

    fn priced(input: f64, cache: f64) -> UsageModelPricing {
        use bruhs_models::agent_extensions::ModelPrice;
        UsageModelPricing {
            price: Some(ModelPrice {
                input_per_million: input,
                output_per_million: 4.,
                cache_read_per_million: cache,
                cache_write_per_million: 0.,
                fast: None,
            }),
            alias: None,
        }
    }

    #[gpui::test]
    fn differing_rates_start_blank_list_each_environment_and_a_blank_never_writes(
        cx: &mut TestAppContext,
    ) {
        cx.update(bruhs_ui::init);
        let (usage, visual) = cx.add_window_view(with_empty_prices);
        visual.update(|window, _| window.activate_window());
        two_environments(visual, &usage, [priced(2., 0.5), priced(3., 1.)]);
        assert!(visual.debug_bounds("usage-price-differences").is_some());
        usage.update_in(visual, |view, window, cx| {
            let form = view.prices.as_ref().unwrap().form.as_ref().unwrap();
            assert_eq!(form.source, Some(PriceSource::Rates));
            assert_eq!(
                form.differences,
                [
                    "Input differs: This computer $2, This computer $3",
                    "Cache read differs: This computer $0.5, This computer $1",
                ]
            );
            assert_eq!(form.rates[0][0].read(cx).value().as_ref(), "");
            assert_eq!(form.rates[0][1].read(cx).value().as_ref(), "4");
            assert_eq!(form.rates[0][2].read(cx).value().as_ref(), "");
            form.rates[0][1].update(cx, |state, cx| state.set_value("9", window, cx));
            view.stage_price_row(window, cx);
            let page = view.prices.as_ref().unwrap();
            assert_eq!(page.error, None);
            let mut written = Vec::new();
            for attempt in page.batch.attempts() {
                let rows = attempt.rows.as_ref().unwrap();
                let changes = attempt.changes(rows).unwrap();
                let price = changes[0].edit.price.as_ref().unwrap();
                written.push([
                    price.input_per_million,
                    price.output_per_million,
                    price.cache_read_per_million,
                ]);
            }
            // Each environment keeps its own input and cache rates; the cache
            // rate never takes the input rate.
            assert_eq!(written, [[2., 9., 0.5], [3., 9., 1.]]);
        });
    }

    #[gpui::test]
    fn a_conflict_in_pricing_method_forces_a_choice(cx: &mut TestAppContext) {
        cx.update(bruhs_ui::init);
        let (usage, visual) = cx.add_window_view(with_empty_prices);
        visual.update(|window, _| window.activate_window());
        let counted = UsageModelPricing {
            price: None,
            alias: Some("codex/other".into()),
        };
        two_environments(visual, &usage, [priced(2., 0.5), counted]);
        usage.update_in(visual, |view, window, cx| {
            assert_eq!(
                view.prices.as_ref().unwrap().form.as_ref().unwrap().source,
                None
            );
            view.stage_price_row(window, cx);
            let page = view.prices.as_ref().unwrap();
            assert_eq!(
                page.error.as_deref(),
                Some("These environments price codex/fixture differently. Choose how to price it.")
            );
            assert!(page.form.is_some() && page.batch.drafts.is_empty());
        });
        let none = visual
            .debug_bounds("usage-price-source-none")
            .expect("No price choice")
            .center();
        visual.simulate_click(none, Modifiers::default());
        visual.run_until_parked();
        usage.update_in(visual, |view, window, cx| {
            view.stage_price_row(window, cx);
            let page = view.prices.as_ref().unwrap();
            assert_eq!(page.error, None);
            for attempt in page.batch.attempts() {
                let changes = attempt.changes(attempt.rows.as_ref().unwrap()).unwrap();
                assert_eq!(changes[0].edit, UsageModelPricing::default());
            }
        });
    }
}
