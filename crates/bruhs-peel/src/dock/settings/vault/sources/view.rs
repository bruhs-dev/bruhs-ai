use super::super::{
    appearance, button, column, heading, input, label, list_box, row, view::note, Item, Rows, View,
};
use super::*;

fn actions(width: f64, buttons: Vec<View<Action>>) -> View<Action> {
    let minimum = match buttons.len() {
        0..=2 => 224.,
        3 => 360.,
        _ => 448.,
    };
    if width < minimum {
        column(buttons.into_iter().map(|b| b.height(34))).gap(8)
    } else {
        row(buttons).gap(8).height(34)
    }
}
fn back() -> View<Action> {
    button(BACK, "Back", act(Change::Back))
}
fn cancel() -> View<Action> {
    button(CANCEL, "Cancel", act(Change::Back))
}
fn refresh() -> View<Action> {
    button("secret-providers-refresh", "Refresh", event(Event::Reload))
}
fn name(data: &Data, id: &str) -> String {
    data.sources
        .get(id)
        .map(|s| s.name.clone())
        .unwrap_or_default()
}
fn target(b: &Binding) -> String {
    format!("{}  ·  {}", b.target, b.variable)
}
impl Page {
    pub(in crate::dock::settings::vault) fn view(&self, width: f64) -> View<Action> {
        let mut body = vec![heading("secret-providers-title", "Secret providers").height(26)];
        if let Some(message) = self.notice {
            body.push(note("secret-providers-notice", message));
        }
        if let Some(e) = self.error {
            body.push(note("secret-providers-unavailable", e.message()));
        }
        if self.loading() {
            body.push(note("secret-providers-wait", "Loading secret providers."));
        }
        if !self.ready {
            body.push(actions(width, vec![back(), refresh()]));
        } else if let Some((id, op)) = &self.review {
            body.push(self.confirm(*id, op, width));
        } else if let Some((id, form)) = &self.editor {
            match form {
                Form::Provider(p) => body.push(p.view(*id, width)),
                Form::Variable(v) => body.push(v.view(*id, self, width)),
            }
        } else if let (Some(n), Some((_, s))) = (self.selected, self.source()) {
            body.push(heading("secret-provider-selected", s.name.clone()).height(28));
            if s.account.is_empty() {
                body.push(note(
                    "secret-provider-default",
                    "1Password  ·  Default account",
                ));
            } else {
                body.push(
                    button(
                        "secret-provider-reveal",
                        if self.revealed {
                            "Hide account"
                        } else {
                            "Show account"
                        },
                        event(Event::Reveal(n)),
                    )
                    .height(34),
                );
                if self.revealed {
                    body.push(note("secret-provider-address", s.account.clone()));
                }
            }
            body.push(actions(
                width,
                vec![
                    back(),
                    button("secret-provider-edit", "Edit", event(Event::Edit(n))),
                    button("secret-provider-remove", "Remove", event(Event::Remove(n))),
                ],
            ));
            body.push(
                button(
                    "secret-provider-new-variable",
                    "Add variable",
                    event(Event::NewBinding(n)),
                )
                .height(34),
            );
            if let Some((first, _)) = self.variables().next() {
                body.push(note(
                    "secret-provider-hint",
                    "Open a variable to edit, check or unset its reference.",
                ));
                let rows = Rows::new(self.variables().map(|(n, b)| Item::new(n, target(b))))
                    .expect("distinct variables")
                    .with_tooltips();
                body.push(
                    list_box(VARS, "Agent variables", rows, |n| {
                        event(Event::EditBinding(n))
                    })
                    .initial_selection(first)
                    .wrap_navigation()
                    .height(190),
                );
            } else {
                body.push(note(
                    "secret-provider-empty",
                    "No agent variables use this provider.",
                ));
            }
        } else {
            body.push(note("secret-providers-hint","Keep secrets in 1Password. Bruhs reads the referenced fields when an agent starts."));
            body.push(actions(
                width,
                vec![
                    back(),
                    refresh(),
                    button(ADD, "Add provider", event(Event::Add)),
                ],
            ));
            if self.data.sources.is_empty() {
                body.push(note(
                    "secret-providers-empty",
                    "No 1Password providers configured on this Mac.",
                ));
            } else {
                let rows = Rows::new(
                    self.data
                        .sources
                        .values()
                        .enumerate()
                        .map(|(i, s)| Item::new(self.first + i as u64, s.name.clone())),
                )
                .expect("distinct providers")
                .with_tooltips();
                body.push(
                    list_box(LIST, "1Password providers", rows, |n| {
                        event(Event::Select(n))
                    })
                    .initial_selection(self.first)
                    .wrap_navigation()
                    .height(240),
                );
            }
        }
        column(body).gap(10)
    }
    fn confirm(&self, id: u64, op: &Op, width: f64) -> View<Action> {
        let mut lines = Vec::new();
        let mut destructive = false;
        let title = match op {
            Op::Remove(key, uses) => {
                destructive = true;
                lines.push(format!(
                    "Remove {} from this Mac? This also unsets its variables and linked keys.",
                    name(&self.data, key)
                ));
                lines.extend(self.variables().map(|(_, b)| target(b)));
                lines.extend(uses.iter().cloned());
                "Remove"
            }
            Op::Save(key, s) => {
                lines.push(format!(
                    "Save {} as a 1Password provider on this Mac?",
                    s.name
                ));
                if self
                    .data
                    .sources
                    .get(key)
                    .is_some_and(|prev| prev.account != s.account)
                {
                    lines.push("This changes the account used by existing references.".into());
                    lines.extend(self.variables().map(|(_, b)| target(b)));
                }
                "Save"
            }
            Op::Bind(b) => {
                if let Some(old) = self.data.existing(b) {
                    lines.push(format!(
                        "Replace the existing reference from {}?",
                        name(&self.data, &old.source)
                    ));
                }
                lines.push(format!(
                    "Use {} for {} on future launches?",
                    name(&self.data, &b.source),
                    target(b)
                ));
                "Save"
            }
            Op::Unbind(b) => {
                destructive = true;
                lines.push(format!("Unset {} on future launches?", target(b)));
                "Unset"
            }
            _ => unreachable!(),
        };
        let mut text = peel::TextBuffer::default();
        text.push(&lines.join("\n\n"));
        let apply = event(Event::Confirm(id));
        let confirm = if destructive {
            appearance::destructive("secret-provider-confirm", title, apply)
        } else {
            button("secret-provider-confirm", title, apply)
        };
        column([
            peel::document("secret-provider-review", "Review changes", text.snapshot()).height(224),
            actions(width, vec![cancel(), confirm]),
        ])
        .gap(10)
    }
}

impl Provider {
    fn view(&self, n: u64, width: f64) -> View<Action> {
        let mut body = vec![
            label("secret-provider-name-label", "1Password provider name").height(24),
            input(NAME, "Provider name", &self.source.name, |v| {
                event(Event::Name(v))
            })
            .height(34),
            button(
                "secret-provider-use-default",
                if self.default_account {
                    "Choose a specific account"
                } else {
                    "Use the default account"
                },
                event(Event::DefaultAccount),
            )
            .height(34),
        ];
        if self.default_account {
            body.push(note(
                "secret-provider-default",
                "Uses the default account in the 1Password CLI.",
            ));
        } else {
            body.push(note(
                "secret-provider-account-hint",
                "Enter a sign-in address without https://, an account shorthand or an ID.",
            ));
            body.push(
                input(ACCOUNT, "1Password account", &self.source.account, |v| {
                    event(Event::Account(v))
                })
                .height(34),
            );
        }
        body.push(actions(
            width,
            vec![cancel(), button(SAVE, "Review", event(Event::Save(n)))],
        ));
        column(body).gap(10)
    }
}

impl Variable {
    fn view(&self, n: u64, page: &Page, width: f64) -> View<Action> {
        if let Some((first, picker)) = page.picker {
            let (title, choices): (&str, Vec<(String, bool)>) = match picker {
                Picker::Source => (
                    "1Password provider",
                    page.data
                        .sources
                        .iter()
                        .map(|(id, s)| (s.name.clone(), id == &self.binding.source))
                        .collect(),
                ),
                Picker::Target => (
                    "Agent",
                    AgentProvider::ALL
                        .into_iter()
                        .map(|r| (r.label().into(), r == self.runtime))
                        .collect(),
                ),
            };
            let index = choices.iter().position(|(_, set)| *set).unwrap_or_default();
            let rows = Rows::new(choices.into_iter().enumerate().map(|(i, (label, set))| {
                Item::new(
                    first + i as u64,
                    if set { format!("✓  {label}") } else { label },
                )
            }))
            .expect("distinct options");
            return column([
                heading("secret-provider-choose", title).height(26),
                list_box(OPTIONS, title, rows, |n| event(Event::Pick(n)))
                    .initial_selection(first + index as u64)
                    .wrap_navigation()
                    .height(236),
                cancel().height(34),
            ])
            .gap(10);
        }
        let mut body = Vec::new();
        if self.original.is_some() {
            body.push(heading("secret-provider-existing", target(&self.binding)).height(26));
        } else {
            body.push(
                button(
                    TARGET,
                    format!("Agent  ·  {}  ⌄", self.runtime.label()),
                    event(Event::Choose(Picker::Target)),
                )
                .height(34),
            );
            if self.runtime == AgentProvider::Acp {
                body.push(
                    input(
                        "secret-provider-instance",
                        "ACP instance ID",
                        &self.instance,
                        |v| event(Event::Instance(v)),
                    )
                    .height(34),
                );
            }
            body.push(
                input(VARIABLE, "Variable name", &self.binding.variable, |v| {
                    event(Event::Variable(v))
                })
                .height(34),
            );
        }
        body.push(
            button(
                SOURCE,
                format!("Provider  ·  {}  ⌄", name(&page.data, &self.binding.source)),
                event(Event::Choose(Picker::Source)),
            )
            .height(34),
        );
        body.push(note("secret-provider-ref-hint","Enter a 1Password reference, such as op://vault/item/field. Keep the secret in 1Password."));
        body.push(
            input(FIELD, "1Password reference", &self.binding.reference, |v| {
                event(Event::Reference(v))
            })
            .height(34),
        );
        body.push(note(
            "secret-provider-check-hint",
            "Check reads this field once with the 1Password CLI and discards its value.",
        ));
        let mut buttons = vec![
            cancel(),
            button("secret-provider-check", "Check", event(Event::Check(n))),
            button(SAVE, "Review", event(Event::Save(n))),
        ];
        if self.original.is_some() {
            buttons.push(button(
                "secret-provider-unset",
                "Unset",
                event(Event::Unbind(n)),
            ));
        }
        body.push(actions(width, buttons));
        column(body).gap(10)
    }
}
