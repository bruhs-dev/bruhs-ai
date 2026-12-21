use super::*;

pub(super) fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(42)
}

pub(super) fn identity(entry: &VaultEntry, data: &VaultListing) -> View<Action> {
    let row = model::vault_row(entry, &data.bruhs);
    let mut text = peel::TextBuffer::default();
    text.push_styled(&row.name, appearance::theme().heading);
    text.push(&format!("\n{}  ·  {}", row.kind, row.scope));
    if let Some(detail) = row.detail {
        text.push(&format!("\n{detail}"));
    }
    peel::document("vault-entry", "Selected entry", text.snapshot()).height(112)
}

impl Page {
    pub(in crate::dock::settings) fn view(&self, state: &State, width: f64) -> View<Action> {
        if self.unavailable {
            return note(
                "vault-unavailable",
                "Open Vault in the main desktop window to manage credentials.",
            );
        }
        if let Some(wait) = model::wait_reason(state.busy, !self.ready) {
            return note("vault-wait", wait);
        }
        if let Some(page) = &self.sources {
            return page.view(width);
        }
        let mut body = Vec::new();
        if let Some(message) = self.notice {
            body.push(note("vault-notice", message));
        }
        if let Some(message) = self.error {
            body.push(note("vault-error", message));
        }
        if let Some(editor) = &self.editor {
            body.push(editor.view(&self.data, width));
        } else if let Some(entry) = self.selected() {
            body.push(identity(entry, &self.data));
            if let Some(id) = self.delete {
                body.push(note("vault-question", model::delete_question(entry)).height(76));
                body.push(
                    row([
                        button("vault-keep", model::KEEP, act(Change::Back)),
                        appearance::destructive(
                            "vault-confirm",
                            model::DELETE,
                            act(Change::Delete(id)),
                        ),
                    ])
                    .gap(8)
                    .height(34),
                );
            } else if let Some(id) = self.selected {
                let info = model::vault_row(entry, &self.data.bruhs);
                body.push(note("vault-state", info.state));
                if let Some(attention) = info.attention {
                    body.push(note("vault-attention", attention));
                }
                if let Some(hint) = info.hint {
                    body.push(note("vault-hint", hint));
                }
                let mut actions = vec![button(BACK, "Back", act(Change::Back))];
                if info.editable {
                    actions.push(button("vault-edit", model::EDIT, act(Change::Edit(id))));
                }
                if info.checkable {
                    actions.push(button("vault-check", model::CHECK, act(Change::Check(id))));
                }
                actions.push(button("vault-delete", model::DELETE, act(Change::Ask(id))));
                if width < 340. {
                    body.extend(actions.into_iter().map(|button| button.height(34)));
                } else {
                    body.push(row(actions).gap(8).height(34));
                }
            }
        } else {
            self.list(&mut body);
        }
        column(body).gap(10)
    }

    fn list(&self, body: &mut Vec<View<Action>>) {
        let mut controls = vec![
            heading("vault-title", model::VAULT_TITLE),
            button(REFRESH, model::REFRESH, act(Change::Refresh)).width(90),
        ];
        if self.ready {
            controls.push(button(NEW, model::NEW_ENTRY, act(Change::New)).width(108));
        }
        body.push(row(controls).center_items().gap(8).height(34));
        body.push(note("vault-description", model::VAULT_DESCRIPTION));
        if !self.ready {
            return;
        }
        body.push(
            button(
                sources::LINK,
                "Secret providers",
                act(Change::Sources(sources::Event::Open)),
            )
            .height(34),
        );
        if self.data.entries.is_empty() {
            body.push(heading("vault-empty", model::EMPTY).height(28));
            body.push(note("vault-empty-hint", model::EMPTY_HINT));
            return;
        }
        let mut search = input(QUERY, model::SEARCH_PLACEHOLDER, &self.query, |value| {
            act(Change::Query(value))
        })
        .height(34);
        let Some((first, _)) = self.visible().next() else {
            body.push(search);
            body.push(note("vault-no-match", model::NO_MATCH));
            return;
        };
        search = search.on_submit(act(Change::Select(first)));
        body.push(search);
        let rows = Rows::new(self.visible().map(|(id, entry)| {
            let row = model::vault_row(entry, &self.data.bruhs);
            Item::new(id, row.name).detail(format!("{}  ·  {}", row.kind, row.scope))
        }))
        .expect("distinct vault rows")
        .with_tooltips()
        .with_cells(52, |item, theme| {
            column([
                label("vault-row-name", item.label.as_ref()).height(20),
                label(
                    "vault-row-scope",
                    item.detail.as_deref().unwrap_or_default(),
                )
                .control_style(ControlStyle {
                    text: theme.secondary,
                    ..Default::default()
                })
                .height(20),
            ])
            .padding_xy(10, 5)
            .gap(2)
        });
        body.push(
            list_box(LIST, "Vault entries", rows, |id| act(Change::Select(id)))
                .initial_selection(first)
                .wrap_navigation()
                .height(312),
        );
    }
}
