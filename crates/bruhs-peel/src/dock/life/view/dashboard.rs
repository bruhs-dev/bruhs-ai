use super::*;

const CSV: Key = "life-import-rows";
const BUDGET: Key = "life-budget-category";
const INCOME: Key = "life-income-name";
const SYMBOL: Key = "life-holding-symbol";

fn title(key: Key, text: &'static str) -> View<Action> {
    label(key, text).height(18).control_style(ControlStyle {
        text: appearance::small_action(),
        ..Default::default()
    })
}

fn note(key: Key, text: &str) -> View<Action> {
    label(key, text).height(18).control_style(ControlStyle {
        text: appearance::small_label(),
        truncate_tail: true,
        ..Default::default()
    })
}

impl Life {
    pub(in crate::dock::life) fn accepts_entry(&self, kind: Kind) -> bool {
        self.panel == Panel::Entries
            && (kind == self.kind
                || self.peer_kind().is_some()
                    && (kind == self.ledger_kind()
                        || matches!(
                            kind,
                            Kind::Budget | Kind::Income | Kind::Holding | Kind::Csv
                        )))
    }

    pub(in crate::dock::life) fn entry_focus(&self, kind: Kind) -> Key {
        if kind == self.kind {
            return FIRST;
        }
        match kind {
            Kind::Spend if self.kind == Kind::Csv => cards::SPEND[0],
            Kind::Budget => BUDGET,
            Kind::Income => INCOME,
            Kind::Holding => SYMBOL,
            Kind::Csv => CSV,
            _ => FIRST,
        }
    }

    fn finance_row(&self, kind: Kind) -> View<Action> {
        type OnEdit = fn(String) -> Action;
        let (second, add, name_change, amount_change): (Key, Key, OnEdit, OnEdit) = match kind {
            Kind::Budget => (
                "life-budget-limit",
                "life-add-budget",
                |s| edit(Command::CardField(Kind::Budget, 0, s)),
                |s| edit(Command::CardField(Kind::Budget, 1, s)),
            ),
            Kind::Income => (
                "life-income-amount",
                "life-add-income",
                |s| edit(Command::CardField(Kind::Income, 0, s)),
                |s| edit(Command::CardField(Kind::Income, 1, s)),
            ),
            Kind::Holding => (
                "life-holding-value",
                "life-add-holding",
                |s| edit(Command::CardField(Kind::Holding, 0, s)),
                |s| edit(Command::CardField(Kind::Holding, 1, s)),
            ),
            _ => unreachable!("single-row finance form"),
        };
        let form = kind.form();
        let draft = self.drafts.get(&kind);
        let field = |key, i: usize, change, submit| {
            let words = &form.fields[i];
            let value = draft.and_then(|d| d.get(i)).map_or("", String::as_str);
            input(key, words.placeholder, value, change)
                .height(36)
                .control_style(ControlStyle {
                    accessibility_label: Some(words.label.into()),
                    ..Default::default()
                })
                .on_submit(edit(submit))
        };
        let save = Change::Add(kind);
        row([
            field(
                self.entry_focus(kind),
                0,
                name_change,
                Command::Focus(second),
            ),
            field(
                second,
                1,
                amount_change,
                Command::Save(self.binding.clone(), save),
            ),
            self.save_button(add, form.submit, save)
                .height(36)
                .width(if kind == Kind::Holding { 56 } else { 76 }),
        ])
        .gap(8)
        .height(36)
    }

    fn supplements(&self, data: &LifeContext) -> View<Action> {
        let budgets = column([
            title("life-budget-title", "Budgets & income"),
            self.finance_row(Kind::Budget),
            self.finance_row(Kind::Income),
            note(
                "life-budget-count",
                &data.finance.budgets_and_income_summary(),
            ),
        ])
        .gap(10)
        .padding(12);
        let mut holdings = vec![
            title("life-holding-title", "Holdings"),
            self.finance_row(Kind::Holding),
        ];
        if let Some(text) = &self.holdings {
            holdings.push(document(
                "life-holding-values",
                "Current holdings",
                text.clone(),
            ));
        }
        row([
            overview::card(budgets),
            overview::card(column(holdings).gap(10).padding(12)),
        ])
        .gap(12)
        .height(164)
    }

    fn import_card(&self, width: f64) -> View<Action> {
        let form = Kind::Csv.form();
        let field = &form.fields[0];
        let draft = self
            .drafts
            .get(&Kind::Csv)
            .and_then(|d| d.first())
            .map_or("", String::as_str);
        let rows = editor(
            self.entry_focus(Kind::Csv),
            field.placeholder,
            self.first,
            draft,
            |s| edit(Command::CardField(Kind::Csv, 0, s)),
        )
        .control_style(ControlStyle {
            accessibility_label: Some(field.label.into()),
            editor_reveal_below: 54,
            ..appearance::field_style(true, None)
        })
        .height(96);
        let (submit_key, help, help_height) = if self.kind == Kind::Csv {
            let text = self.summary.clone().expect("CSV instructions");
            let height = if single_line(CSV_HELP, width - 68.) {
                36
            } else {
                54
            };
            (
                "life-save",
                document("life-summary", "Summary", text).height(height),
                height,
            )
        } else {
            ("life-import-save", note("life-import-note", CSV_HELP), 18)
        };
        let submit = self
            .save_button(submit_key, form.submit, Change::Add(Kind::Csv))
            .width(116);
        overview::card(
            column([
                title("life-import-title", form.title),
                help,
                rows,
                row([submit, spacer()]).height(32),
            ])
            .gap(8)
            .padding(12),
        )
        .height(196 + help_height)
    }

    fn observations_card(&self) -> View<Action> {
        let (contents, height) = if let Some(observations) = &self.observations {
            let binding = self.binding.clone();
            let count = u16::try_from(observations.rows.items().len().min(3))
                .expect("bounded observations");
            let list = list_box(
                observations::LIST,
                "Observations with evidence",
                observations.rows.clone(),
                |id| edit(Command::ReviewObservation(id)),
            )
            .without_default_selection()
            .on_context_menu(move |id, key| edit(Command::Row(binding.clone(), id, key)));
            (list, count * observations::HEIGHT + 4)
        } else {
            (
                note(
                    "life-observation-empty",
                    "Add consistent records to reveal observations supported by evidence.",
                ),
                18,
            )
        };
        overview::card(column([
            title("life-observation-title", "Observations with evidence"),
            note("life-observation-warning", "Local comparisons do not provide diagnoses, causal claims, or autonomous transactions."),
            contents.height(height),
        ]).gap(6).padding(12)).height(74 + height)
    }

    pub(super) fn dashboard_navigation(&self, pages: [View<Action>; 4]) -> View<Action> {
        let size = appearance::small_action().size;
        let sections = self.sections().iter().map(|entry| {
            self.section(entry)
                .flex_basis(appearance::small_action_width(entry.1.form().title, size))
        });
        row([row(pages).gap(3).width(332), row(sections).gap(3)])
            .gap(14)
            .height(34)
    }

    pub(super) fn dashboard(
        &self,
        data: &LifeContext,
        navigation: View<Action>,
        width: f64,
    ) -> View<Action> {
        let primary = self.ledger_kind();
        let (purchases, accounts) = if primary == Kind::Spend {
            (self.records.len(), self.peer.records.len())
        } else {
            (self.peer.records.len(), self.records.len())
        };
        let rows = |count: usize| {
            u16::try_from(count.min(8))
                .expect("bounded ledger rows")
                .max(1)
                * 52
        };
        let extra = if self.detail.is_some() { 128 } else { 0 };
        let spend = 228 + rows(purchases) + if primary == Kind::Spend { extra } else { 0 };
        let accounts = 118 + rows(accounts) + if primary == Kind::Account { extra } else { 0 };
        column([
            navigation,
            self.overview(data, true),
            self.finance_cards(true).height(spend.max(accounts)),
            self.supplements(data),
            self.import_card(width),
            finance_sources(),
            self.observations_card(),
        ])
        .gap(12)
        .scroll_y_fit("life-dashboard")
        .scroll_label("Finance")
    }
}

fn finance_sources() -> View<Action> {
    use bruhs_models::{LifeProviderAdapter, ProviderStatus};
    use std::sync::LazyLock;

    static SOURCES: LazyLock<Vec<LifeProviderAdapter>> =
        LazyLock::new(bruhs_models::finance_provider_adapters);
    let links = SOURCES.iter().filter_map(|source| {
        let (name, state, detail) = match source.id.as_str() {
            "manual" => (
                "life-manual-name",
                "life-manual-status",
                "life-manual-privacy",
            ),
            "csv" => (
                "life-import-name",
                "life-import-status",
                "life-import-privacy",
            ),
            "financial-sync" => ("life-bank-name", "life-bank-status", "life-bank-privacy"),
            _ => return None,
        };
        let muted = appearance::small_label();
        let green = Some(appearance::fruit(0x7fcc6e, 0x245521));
        let (status, foreground) = match source.status {
            ProviderStatus::Local => ("Local", green),
            ProviderStatus::Available => ("Available", Some(appearance::fruit(0x6faeed, 0x3a7fcb))),
            ProviderStatus::Disconnected => ("Disconnected", muted.foreground),
            ProviderStatus::Connected => ("Connected", green),
            ProviderStatus::Error => (
                "Needs attention",
                Some(appearance::fruit(0xf8a09c, 0xdf3f37)),
            ),
        };
        let header = row([
            label(name, source.name.as_str()).control_style(ControlStyle {
                text: peel::TextStyle {
                    size: 11,
                    foreground: appearance::theme().body.foreground,
                    ..muted
                },
                ..Default::default()
            }),
            label(state, status)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        size: 12,
                        foreground,
                        ..muted
                    },
                    ..Default::default()
                })
                .width(appearance::small_action_width(status, 12)),
        ])
        .gap(4)
        .height(18);
        let privacy = label(detail, source.privacy_note.as_str())
            .fill_height()
            .control_style(ControlStyle {
                text: peel::TextStyle { size: 12, ..muted },
                wrap_label: true,
                ..Default::default()
            });
        Some(
            column([header, privacy])
                .gap(4)
                .padding(8)
                .background(appearance::theme().window)
                .corner_radius(4),
        )
    });
    overview::card(
        column([
            title("life-source-title", "Finance sources"),
            row(links).gap(8),
        ])
        .gap(8)
        .padding(12),
    )
    .height(144)
}
