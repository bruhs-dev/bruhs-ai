use super::*;
use bruhs_models::{
    agent_extensions::{UsageModelPricing, UsageModelPricingChange},
    logic::usage_prices::{
        self as rules,
        batch::{Attempt, Batch, PriceRows},
        PriceInput, PriceSource, Tier,
    },
};
use std::collections::BTreeSet;
mod view;

type Saved = (
    Option<PriceRows>,
    Result<Vec<UsageModelPricingChange>, String>,
);
type ResultSet = Vec<(usize, Saved)>;
type Reads = Vec<(usize, Result<PriceRows, String>)>;

/// Each index refers to a destination captured at discovery, even if its name later changes.
#[derive(Clone)]
pub struct PriceBook {
    pub names: Vec<String>,
    pub selected: BTreeSet<usize>,
    pub warning: Option<String>,
    pub read: Arc<dyn Fn(usize) -> Result<PriceRows, String> + Send + Sync>,
    pub write: Arc<dyn Fn(Attempt) -> Saved + Send + Sync>,
}

const FETCH: Key = "usage-prices-read";
const WRITE: Key = "usage-prices-write";
const LIST: Key = "usage-price-list";
const ADD: Key = "usage-price-add";
const TARGETS: Key = "usage-price-targets";
const CHOOSE: Key = "usage-price-select";
const SAVE: Key = "usage-price-save";
const BACK: Key = "usage-price-back";
const MODEL: Key = "usage-price-model";
const ALIAS: Key = "usage-price-alias";

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Back,
    Loaded(Arc<PriceBook>, Arc<Reads>),
    Reload,
    Targets,
    Select(u64, Option<bool>),
    ApplyTargets,
    Edit(Option<u64>),
    Model(String),
    Alias(String),
    Rate(usize, usize, String),
    DropFast,
    Source(PriceSource),
    Stage,
    Discard,
    Save,
    Saved(Arc<ResultSet>),
    Resolve(bool),
}

fn send(change: Change) -> Action {
    edit(Edit::Prices(change))
}
pub(super) fn back() -> Action {
    send(Change::Back)
}
pub(super) fn menu(done: View<Action>, show: bool) -> View<Action> {
    if show {
        row([
            button("usage-prices", "Model prices", send(Change::Open)),
            done,
        ])
        .height(34)
    } else {
        done.height(34)
    }
}

struct Form {
    existing: bool,
    entry: PriceInput,
    differences: Vec<String>,
    fast: bool,
}

#[derive(Default)]
pub(super) struct Page {
    pub(super) open: bool,
    pub(super) saving: bool,
    loading: bool,
    dirty: bool,
    next: u64,
    book: Option<Arc<PriceBook>>,
    batch: Batch,
    choices: Option<BTreeSet<usize>>,
    form: Option<Form>,
    rows: Rows,
    models: Vec<(u64, String)>,
    conflict: Option<String>,
    error: Option<String>,
}

impl Usage {
    pub(super) fn price_event(&mut self, event: Change, cx: &mut Context<Action>) {
        if matches!(event, Change::Open) {
            if self.prices.open || self.sources.open || self.filters.is_some() {
                return;
            }
            let Some(host) = self.limits.host.clone() else {
                return;
            };
            let scope = if self.limits.active {
                if !matches!(self.limits.filter, Some(limits::Filter::Environment)) {
                    return;
                }
                self.limits.filter = None;
                self.limits.environment.clone().map(|name| vec![name])
            } else {
                if self.history.chooser.take().is_none() {
                    return;
                }
                self.history.selected.clone()
            };
            self.prices.open = true;
            self.prices.loading = true;
            cx.latest(FETCH, move || {
                let book = Arc::new(host.prices(scope.as_deref()));
                read(&book, &book.selected)
            });
            cx.focus(BACK);
        } else if self.prices.open && self.prices.update(event, cx) {
            let dirty = self.prices.dirty;
            self.prices.close(cx);
            if dirty {
                self.history.clear();
                self.data = None;
                self.rendered = None;
                if !self.limits.active {
                    self.refresh(cx);
                }
            }
            cx.focus(if self.limits.active {
                "usage-limit-environment"
            } else {
                "usage-environments"
            });
        }
    }
}

fn read(book: &Arc<PriceBook>, selected: &BTreeSet<usize>) -> Action {
    let data = selected
        .iter()
        .copied()
        .filter(|&i| i < book.names.len())
        .map(|i| (i, (book.read)(i)))
        .collect();
    send(Change::Loaded(book.clone(), Arc::new(data)))
}
fn summarize(row: &UsageModelPricing) -> String {
    if let Some(alias) = &row.alias {
        return format!("Counts as {alias}");
    }
    let Some(price) = &row.price else {
        return "No price".into();
    };
    let fast = if price.fast.is_some() {
        " · Fast rates"
    } else {
        ""
    };
    format!(
        "Input ${} · Output ${}{fast}",
        price.input_per_million, price.output_per_million
    )
}

impl Page {
    pub(super) fn close(&mut self, cx: &mut Context<Action>) {
        cx.cancel(FETCH);
        *self = Self {
            next: self.next,
            ..Self::default()
        };
    }
    fn fail(&mut self, message: String, cx: &mut Context<Action>) {
        cx.announce(&message);
        self.error = Some(message);
    }
    fn load(&mut self, cx: &mut Context<Action>) {
        let Some(book) = self.book.clone() else {
            return;
        };
        self.error = None;
        self.loading = true;
        let selected = self.batch.selected.clone();
        cx.latest(FETCH, move || read(&book, &selected));
        cx.focus(BACK);
    }
    fn rebuild(&mut self) {
        self.models.clear();
        self.conflict = None;
        let mut items = vec![];
        let batch = &self.batch;
        for name in batch.model_ids() {
            self.next += 1;
            let rows = batch.effective_rows(name);
            let label = match rows.first() {
                Some((_, first)) if rows.iter().all(|(_, r)| rules::same_row(r, first)) => {
                    summarize(first)
                }
                Some(_) => "Differs by environment".into(),
                None => "Pending".into(),
            };
            let status = if batch.conflict(name).is_some() {
                self.conflict.get_or_insert_with(|| name.to_owned());
                "Changed elsewhere"
            } else if batch.drafts.contains_key(name) {
                "Staged"
            } else {
                "Edit"
            };
            items.push(
                Item::new(self.next, name.to_owned())
                    .detail(label)
                    .trailing(status),
            );
            self.models.push((self.next, name.to_owned()));
        }
        self.rows = Rows::new(items).expect("distinct model price ids");
    }
    fn edit(&mut self, id: Option<u64>, cx: &mut Context<Action>) {
        if !self.can_edit() {
            return;
        }
        let mut form = Form {
            existing: id.is_some(),
            entry: PriceInput::default(),
            differences: vec![],
            fast: false,
        };
        if let Some(id) = id {
            let Some((_, name)) = self.models.iter().find(|(key, _)| *key == id) else {
                return;
            };
            let data = self.batch.effective_rows(name);
            let rows = data
                .iter()
                .map(|(i, row)| (self.batch.name(*i), row))
                .collect::<Vec<_>>();
            let view = rules::compare(&rows);
            form.entry = PriceInput {
                model: name.clone(),
                source: view.source.same().copied(),
                alias: view.alias.same().cloned().flatten().unwrap_or_default(),
                rates: Tier::ALL.map(|tier| {
                    std::array::from_fn(|i| {
                        view.rate(tier, i)
                            .same()
                            .copied()
                            .flatten()
                            .map_or_else(String::new, |v| v.to_string())
                    })
                }),
                drop_fast: false,
            };
            form.differences = rules::differences(&view);
            form.fast = rows
                .iter()
                .any(|(_, r)| r.price.as_ref().is_some_and(|p| p.fast.is_some()));
        } else {
            form.entry.source = Some(PriceSource::Rates);
        }
        self.error = None;
        self.form = Some(form);
        cx.focus(if id.is_some() { "price-rates" } else { MODEL });
    }
    fn form(&mut self, e: Change, cx: &mut Context<Action>) {
        let Some(form) = &mut self.form else { return };
        self.error = None;
        let entry = &mut form.entry;
        match e {
            Change::Model(v) if !form.existing => entry.model = v,
            Change::Alias(v) if entry.source == Some(PriceSource::Alias) => entry.alias = v,
            Change::Source(source) => entry.source = Some(source),
            Change::Rate(t, i, v)
                if entry.source == Some(PriceSource::Rates)
                    && t < 2
                    && i < 4
                    && (t == 0 || !entry.drop_fast) =>
            {
                entry.rates[t][i] = v
            }
            Change::DropFast if form.fast => entry.drop_fast = !entry.drop_fast,
            Change::Stage => {
                entry.model = entry.model.trim().to_owned();
                if !form.existing && self.batch.model_ids().contains(entry.model.as_str()) {
                    self.fail(
                        "That model already exists. Open its row to change it.".into(),
                        cx,
                    );
                    cx.focus(MODEL);
                    return;
                }
                if let Err(error) = self.batch.stage(entry.clone()) {
                    self.fail(error, cx);
                    return;
                }
                self.form = None;
                self.rebuild();
                cx.announce("Model prices staged. Save changes to apply them.");
                cx.focus(if self.batch.drafts.is_empty() {
                    ADD
                } else {
                    SAVE
                });
            }
            _ => {}
        }
    }
    fn can_edit(&self) -> bool {
        !self.batch.selected.is_empty()
            && !self.batch.is_retry()
            && self.batch.unavailable.is_empty()
            && self.conflict.is_none()
            && !self.loading
            && !self.saving
    }
    fn can_save(&self) -> bool {
        self.conflict.is_none()
            && !self.loading
            && !self.saving
            && !self.batch.drafts.is_empty()
            && self.batch.unavailable.is_empty()
            && self.batch.pending_targets().next().is_some()
    }
    fn write(&mut self, cx: &mut Context<Action>) {
        if !self.can_save() {
            return;
        }
        let Some(book) = self.book.clone() else {
            return;
        };
        let attempts = self.batch.attempts().collect::<Vec<_>>();
        self.saving = true;
        self.error = None;
        cx.latest(WRITE, move || {
            let result = attempts
                .into_iter()
                .map(|attempt| (attempt.index, (book.write)(attempt)))
                .collect();
            send(Change::Saved(Arc::new(result)))
        });
    }
    fn update(&mut self, e: Change, cx: &mut Context<Action>) -> bool {
        if self.saving {
            if let Change::Saved(results) = e {
                self.saving = false;
                for (i, (baseline, result)) in results.iter() {
                    self.dirty |= result.as_ref().is_ok_and(|rows| !rows.is_empty());
                    self.batch.settled(*i, baseline.clone(), result.clone());
                }
                self.rebuild();
                if self.batch.is_retry() {
                    self.fail("Some prices could not be saved. Refresh to check for changes or retry failed destinations.".into(),cx);
                    cx.focus("usage-price-refresh");
                } else {
                    cx.announce("Model prices saved.");
                    cx.focus(BACK);
                }
            }
            return false;
        }
        if matches!(e, Change::Back) {
            if let Some(form) = self.form.take() {
                self.error = None;
                cx.focus(if form.existing { LIST } else { ADD });
            } else if self.choices.take().is_some() {
                cx.focus(TARGETS);
            } else {
                return true;
            }
            return false;
        }
        if self.loading {
            if let Change::Loaded(book, data) = e {
                if self.book.is_none() {
                    self.batch.names.clone_from(&book.names);
                    self.batch.selected.clone_from(&book.selected);
                    self.error.clone_from(&book.warning);
                    self.book = Some(book);
                }
                self.loading = false;
                self.batch.unavailable.clear();
                for (i, result) in data.iter() {
                    match result {
                        Ok(rows) => self.batch.loaded(*i, rows.clone()),
                        Err(message) => {
                            self.batch.unavailable.insert(*i, message.clone());
                        }
                    }
                }
                self.rebuild();
                cx.focus(if self.can_edit() { ADD } else { TARGETS });
            }
            return false;
        }
        if self.form.is_some() {
            self.form(e, cx);
            return false;
        }
        if let Some(choices) = &mut self.choices {
            match e {
                Change::Select(id, checked) => {
                    if let Ok(i) = usize::try_from(id) {
                        if i < self.batch.names.len() {
                            if checked.unwrap_or(!choices.contains(&i)) {
                                choices.insert(i);
                            } else {
                                choices.remove(&i);
                            }
                        }
                    }
                }
                Change::ApplyTargets if !choices.is_empty() => {
                    self.batch.selected = self.choices.take().expect("price choices");
                    self.batch.outcomes.clear();
                    self.load(cx);
                }
                _ => {}
            }
            return false;
        }
        match e {
            Change::Reload => self.load(cx),
            Change::Targets if self.batch.drafts.is_empty() => {
                self.choices = Some(self.batch.selected.clone());
                cx.focus(CHOOSE);
            }
            Change::Edit(id) => self.edit(id, cx),
            Change::Discard => {
                self.batch.drafts.clear();
                self.batch.outcomes.clear();
                self.error = None;
                self.rebuild();
                cx.focus(ADD);
            }
            Change::Save => self.write(cx),
            Change::Resolve(keep) => {
                if let Some(model) = self.conflict.take() {
                    if keep {
                        self.batch.rebase(&model)
                    } else {
                        self.batch.drafts.remove(&model);
                    }
                    self.error = None;
                    self.rebuild();
                    cx.focus(if self.can_save() { SAVE } else { BACK });
                }
            }
            _ => {}
        }
        false
    }
}
