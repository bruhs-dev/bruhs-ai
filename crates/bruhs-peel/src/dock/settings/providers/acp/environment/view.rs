use super::*;

impl Editor {
    pub(in crate::dock::settings::providers::acp) fn environment(
        &self,
        items: &mut Vec<View<Action>>,
    ) {
        let heading = [
            label("acp-environment", "Variables"),
            small(
                ADD,
                "Add variable",
                Event::Variable(Edit::Add(self.session)),
                ButtonStyle::Outline,
            ),
        ];
        items.push(row(heading).center_items().gap(12).height(32));
        let env = &self.draft.environment;
        if self.kiro() && self.device_values && !env.contains_key(KIRO_KEY) {
            items.push(
                small(
                    KIRO_ADD,
                    "Add Kiro API key",
                    Event::Variable(Edit::KiroKey(self.session)),
                    ButtonStyle::Outline,
                )
                .height(32),
            );
        }
        if !env.is_empty() {
            let rows = Rows::new(env.iter().zip(&self.variables.rows).map(
                |((name, value), id)| {
                    let source = match value {
                        AcpVariable::Device { .. } => "Sensitive · This device",
                        AcpVariable::Plain { .. } => "Plain text",
                        AcpVariable::OnePassword { .. } => "1Password",
                    };
                    Item::new(*id, name.as_str()).detail(source)
                },
            ))
            .expect("distinct variable row IDs");
            items.push(
                list_box(
                    LIST,
                    "Environment variables. Open a variable to edit it.",
                    rows,
                    |id| edit(Edit::Open(id)),
                )
                .without_default_selection()
                .height(u16::try_from(env.len().min(3)).unwrap_or(3) * DETAIL_ROW),
            );
        }
    }
    pub(in crate::dock::settings::providers::acp) fn variable_form(&self) -> Option<View<Action>> {
        let f = self.variables.form.as_ref()?;
        let old = f.index.and_then(|i| self.draft.environment.get_index(i));
        let title = if f.removing {
            "Remove variable?"
        } else if old.is_some() {
            "Edit variable"
        } else {
            "Add variable"
        };
        let done = Edit::Done(f.ticket);
        let mut items = vec![label("acp-variable-title", title).height(32)];
        let mut buttons = vec![small(
            "acp-variable-cancel",
            "Cancel",
            Event::Back,
            ButtonStyle::Ghost,
        )];
        if f.removing {
            if let Some((key, _)) = old {
                items.push(
                    label(
                        "acp-variable-confirm",
                        format!("Remove {key} from this provider?"),
                    )
                    .height(44),
                );
            }
        } else {
            if f.shortcut {
                items.push(label("acp-variable-fixed", KIRO_KEY).height(22));
            } else {
                items.push(self.field(
                    NAME,
                    "Variable name",
                    &f.name,
                    |s| edit(Edit::Name(s)),
                    false,
                ));
            }
            let kind = |key, text, kind| {
                let selected = f.kind == kind;
                small(
                    key,
                    text,
                    Event::Variable(Edit::Kind(f.ticket, kind)),
                    if selected {
                        ButtonStyle::Outline
                    } else {
                        ButtonStyle::Ghost
                    },
                )
                .radio_group("acp-variable-kind", selected)
            };
            let mut kinds =
                vec![kind("acp-variable-device", "Sensitive", Kind::Device).enabled(f.device)];
            if !f.shortcut {
                kinds.push(kind("acp-variable-plain", "Plain text", Kind::Plain));
            }
            if f.vault || f.kind == Kind::Reference {
                kinds.push(
                    kind("acp-variable-vault", "1Password", Kind::Reference).enabled(f.vault),
                );
            }
            items.push(row(kinds).height(32).gap(6));
            match f.kind {
                Kind::Device => {
                    if f.device {
                        let name = if matches!(old, Some((_, AcpVariable::Device { .. }))) {
                            "Saved value (type to replace)"
                        } else {
                            "Sensitive value"
                        };
                        items.push(label("acp-variable-secret-label", name).height(22));
                        items.push(
                            peel::secure_input(SECRET, name, f.ticket, |s| edit(Edit::Secret(s)))
                                .on_submit(edit(done.clone()))
                                .on_cancel(action(Event::Back))
                                .height(34),
                        );
                        items.push(hint("acp-variable-storage","Sensitive values are kept in the system credential store on this device."));
                    } else {
                        items.push(hint(
                            "acp-variable-storage",
                            "Sensitive values are unavailable on this device.",
                        ));
                    }
                }
                Kind::Plain => {
                    items.push(self.field(
                        VALUE,
                        "Plain text value",
                        &f.text,
                        |s| edit(Edit::Plain(s)),
                        false,
                    ));
                    items.push(hint("acp-variable-storage","This value is visible in the provider configuration. Use Sensitive for secrets."));
                }
                Kind::Reference => f.references(&mut items),
            }
            if old.is_some() {
                buttons.push(small(
                    "acp-variable-delete",
                    "Remove…",
                    Event::Variable(Edit::Remove(f.ticket)),
                    ButtonStyle::Ghost,
                ));
            }
        }
        if let Some(error) = f.error {
            items.push(hint("acp-variable-error", error));
        }
        buttons.push(
            small(
                "acp-variable-done",
                if f.removing { "Remove" } else { "Done" },
                Event::Variable(done),
                ButtonStyle::Outline,
            )
            .enabled(
                f.removing
                    || (!f.loading
                        && match f.kind {
                            Kind::Reference => f.chosen.is_some(),
                            Kind::Device => f.device,
                            Kind::Plain => true,
                        }),
            ),
        );
        items.push(row(buttons).gap(8).height(32));
        Some(column(items).gap(12).padding(10))
    }
}

fn edit(evt: Edit) -> Action {
    action(Event::Variable(evt))
}

impl Form {
    fn references(&self, items: &mut Vec<View<Action>>) {
        if self.loading {
            items.push(label("acp-accounts-loading", "Loading 1Password accounts…").height(28));
        } else if !self.choices.is_empty() {
            let rows = Rows::new(self.choices.iter().map(|(key, _, source)| {
                Item::new(*key, source.name.as_str()).detail(source.account.as_str())
            }))
            .expect("distinct source IDs");
            let mut list = list_box(SOURCES, "Choose a 1Password account", rows, |key| {
                edit(Edit::Select(key))
            })
            .without_default_selection()
            .height(u16::try_from(self.choices.len().min(3)).unwrap_or(3) * DETAIL_ROW);
            if let Some((key, _, source)) = self
                .choices
                .iter()
                .find(|(_, id, _)| Some(id) == self.chosen.as_ref())
            {
                list = list.active_row(*key);
                items.push(
                    label(
                        "acp-variable-account",
                        format!("1Password · {}", source.name),
                    )
                    .height(22),
                );
            }
            items.push(list);
            if self.chosen.is_some() {
                items.push(
                    label(
                        "acp-variable-reference-label",
                        "Reference · op://vault/item/field",
                    )
                    .height(22),
                );
                items.push(
                    input(REFERENCE, "1Password reference", &self.text, |s| {
                        edit(Edit::Reference(s))
                    })
                    .on_submit(edit(Edit::Done(self.ticket)))
                    .on_cancel(action(Event::Back))
                    .height(34),
                );
            }
        }
    }
}
