use super::*;
use peel::input;

const ROWS: [[Key; 4]; 2] = [
    [
        "standard-input",
        "standard-output",
        "standard-read",
        "standard-write",
    ],
    ["fast-input", "fast-output", "fast-read", "fast-write"],
];
const CAPTIONS: [[Key; 4]; 2] = [
    [
        "standard-input-name",
        "standard-output-name",
        "standard-read-name",
        "standard-write-name",
    ],
    [
        "fast-input-name",
        "fast-output-name",
        "fast-read-name",
        "fast-write-name",
    ],
];
fn rate<const T: usize, const I: usize>(v: String) -> Action {
    send(Change::Rate(T, I, v))
}
type Field = fn(String) -> Action;
const RATE_ACTIONS: [[Field; 4]; 2] = [
    [rate::<0, 0>, rate::<0, 1>, rate::<0, 2>, rate::<0, 3>],
    [rate::<1, 0>, rate::<1, 1>, rate::<1, 2>, rate::<1, 3>],
];
fn note(key: Key, name: &str, message: &str) -> View<Action> {
    let mut text = TextBuffer::default();
    text.push(message);
    document(key, name, text.snapshot().start_at_top(true)).height(72)
}
impl Form {
    fn view(&self, error: Option<&str>) -> View<Action> {
        let draft = &self.entry;
        let mut fields = vec![
            heading(
                "price-heading",
                if self.existing {
                    "Edit model price"
                } else {
                    "Add model price"
                },
            )
            .height(30),
            label("price-model-label", "Model ID").height(22),
            input(MODEL, "Model ID", draft.model.clone(), |v| {
                send(Change::Model(v))
            })
            .enabled(!self.existing)
            .height(34),
            label("price-source-label", "Price it with").height(22),
        ];
        let source = |key, kind: PriceSource| {
            tab(
                key,
                kind.choice(),
                send(Change::Source(kind)),
                draft.source == Some(kind),
            )
            .height(34)
        };
        fields.push(
            row([
                source("price-rates", PriceSource::Rates),
                source("price-none", PriceSource::None),
            ])
            .height(34),
        );
        fields.push(source("price-alias", PriceSource::Alias));
        if !self.differences.is_empty() {
            fields.push(note(
                "price-differences",
                "Differences by environment",
                &self.differences.join("\n"),
            ));
        }
        match draft.source {
            None => fields.push(label("price-method", "Choose a pricing method.").height(24)),
            Some(PriceSource::Alias) => {
                fields.push(label("price-alias-label", "Count as model ID").height(22));
                fields.push(
                    input(ALIAS, "Count as model ID", draft.alias.clone(), |v| {
                        send(Change::Alias(v))
                    })
                    .height(34),
                );
            }
            Some(PriceSource::None) => {
                fields.push(label("price-remove", "Remove the saved price or alias.").height(28))
            }
            Some(PriceSource::Rates) => {
                for (t, name) in ["Standard", "Fast"].into_iter().enumerate() {
                    let title = if t == 0 {
                        "Standard · USD per 1M tokens"
                    } else {
                        "Fast · optional"
                    };
                    fields.push(
                        label(
                            if t == 0 {
                                "price-standard"
                            } else {
                                "price-fast"
                            },
                            title,
                        )
                        .height(26),
                    );
                    if t == 1 && self.fast {
                        fields.push(
                            button(
                                "price-drop-fast",
                                "Remove fast rates",
                                send(Change::DropFast),
                            )
                            .toggled(draft.drop_fast)
                            .height(34),
                        );
                    }
                    if t == 1 && draft.drop_fast {
                        continue;
                    }
                    let field = |i: usize| {
                        let title = ["Input", "Output", "Cache read", "Cache write"][i];
                        column([
                            label(CAPTIONS[t][i], title).height(22),
                            input(
                                ROWS[t][i],
                                "",
                                draft.rates[t][i].clone(),
                                RATE_ACTIONS[t][i],
                            )
                            .control_style(ControlStyle {
                                accessibility_label: Some(format!(
                                    "{name} {title} per million tokens"
                                )),
                                ..Default::default()
                            })
                            .height(34),
                        ])
                        .gap(2)
                    };
                    fields.push(row([field(0), field(1)]).height(58));
                    fields.push(row([field(2), field(3)]).height(58));
                }
                fields.push(note("price-help","Rate instructions","Enter all four rates for a new tier. Use 0 for no charge. Leave fields blank to keep existing values on each computer."));
            }
        }
        let mut content = vec![column(fields)
            .gap(6)
            .scroll_y_fit("usage-price-form")
            .scroll_label("Model price fields")];
        if let Some(error) = error {
            content.push(note("price-invalid", "Check price", error));
        }
        content.push(
            row([
                button(BACK, "Cancel", back()),
                button("usage-price-stage", "Stage changes", send(Change::Stage)),
            ])
            .height(36),
        );
        column(content)
    }
}
impl Page {
    pub(in crate::dock::usage) fn view(&self) -> View<Action> {
        if let Some(form) = &self.form {
            return form.view(self.error.as_deref());
        }
        let batch = &self.batch;
        if let Some(choices) = &self.choices {
            let rows = Rows::new(batch.names.iter().enumerate().map(|(i, name)| {
                Item::new(u64::try_from(i).expect("destination"), name.clone())
                    .checked(choices.contains(&i))
            }))
            .expect("distinct price targets");
            return column([
                heading("price-destination-title", "Apply prices to").height(30),
                list_box(CHOOSE, "Price destinations", rows, |id| {
                    send(Change::Select(id, None))
                })
                .on_check(|id, state| send(Change::Select(id, Some(state)))),
                row([
                    button(BACK, "Cancel", back()),
                    button("price-select-done", "Done", send(Change::ApplyTargets))
                        .enabled(!choices.is_empty()),
                ])
                .height(36),
            ]);
        }
        let mut items = vec![heading("price-heading", "Model prices").height(30)];
        let close = button(BACK, "Back", back()).enabled(!self.saving);
        if self.loading || self.saving {
            let title = if self.loading {
                "Loading prices…"
            } else {
                "Saving prices…"
            };
            items.push(label("price-progress", title));
            items.push(close.height(36));
            return column(items);
        }
        let dest = match batch.selected.len() {
            0 => "Choose environments".into(),
            1 => batch
                .name(*batch.selected.first().expect("single price destination"))
                .to_owned(),
            n => format!("{n} environments"),
        };
        items.push(
            row([
                button(TARGETS, dest, send(Change::Targets)).enabled(batch.drafts.is_empty()),
                button("usage-price-refresh", "Refresh", send(Change::Reload)).width(110),
            ])
            .height(36),
        );
        let mut status = Vec::new();
        if let Some(error) = &self.error {
            status.push(error.clone());
        }
        for (&i, error) in &batch.unavailable {
            status.push(format!("{} — {error}", batch.name(i)));
        }
        for (&i, outcome) in &batch.outcomes {
            status.push(format!(
                "{} — {}",
                batch.name(i),
                outcome.as_ref().map_or_else(|e| e.as_str(), |()| "Saved")
            ));
        }
        if let Some(model) = &self.conflict {
            if let Some((i, saved)) = batch.conflict(model) {
                status.push(format!(
                    "{} changed {model}. Saved value is {}.",
                    batch.name(i),
                    summarize(&saved)
                ));
            }
        }
        if !status.is_empty() {
            items.push(note(
                "price-status",
                "Model price status",
                &status.join("\n"),
            ));
        }
        if self.conflict.is_some() {
            items.push(
                row([
                    button("price-use-saved", "Use saved", send(Change::Resolve(false))),
                    button(
                        "price-keep-draft",
                        "Keep my edits",
                        send(Change::Resolve(true)),
                    ),
                ])
                .height(34),
            );
        }
        if self.models.is_empty() {
            items.push(label(
                "price-empty",
                if batch.selected.is_empty() {
                    "Select a destination to edit prices."
                } else if !batch.unavailable.is_empty() {
                    "Refresh to check unavailable environments."
                } else {
                    "No model prices saved."
                },
            ));
        } else {
            items.push(
                list_box(LIST, "Model prices", self.rows.clone(), |id| {
                    send(Change::Edit(Some(id)))
                })
                .without_default_selection(),
            );
        }
        let mut actions =
            vec![button(ADD, "Add model", send(Change::Edit(None))).enabled(self.can_edit())];
        if !batch.drafts.is_empty() {
            actions.push(button(
                "price-discard",
                "Discard edits",
                send(Change::Discard),
            ));
        }
        items.push(row(actions).height(34));
        items.push(
            row([
                close,
                button(
                    SAVE,
                    if batch.is_retry() {
                        "Retry failed"
                    } else {
                        "Save changes"
                    },
                    send(Change::Save),
                )
                .enabled(self.can_save()),
            ])
            .height(36),
        );
        column(items)
    }
}
