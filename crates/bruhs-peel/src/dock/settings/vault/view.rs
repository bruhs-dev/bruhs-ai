use super::*;
use crate::dock::settings::parts::{
    card, caret_button, field, icon_button_sized, lines, page, page_style, small, text, unnamed,
    Style, FIELD_HEIGHT, LINE, SELECT_HEIGHT,
};
use bruhs_ui::controls::ButtonStyle;

const INSET: u16 = 16;
const GAP: u16 = 8;
const SOURCES_GAP: u16 = 19;
const DISCLOSURE: u16 = 40;
const CARET_INSET: u16 = 0;
/// Labels carry this much of the card's padding themselves; other views need it added.
const LABEL_INSET: u16 = 2;
const REFRESH_ICON: u16 = 16;
const NEW_WIDTH: u16 = 88;
const LIST_HEIGHT: u16 = 312;
const ACCOUNT_INDENT: u16 = 24;
const ACCOUNT_GAP: u16 = 12;

fn aligned(view: View<Action>, height: u16) -> View<Action> {
    row([spacer().width(LABEL_INSET), view.height(height)])
        .gap(0)
        .height(height)
}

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
        let wait = model::wait_reason(state.busy, !self.ready);
        let overview = self.sources.is_none() && self.editor.is_none() && self.selected.is_none();
        if let Some(page) = self.sources.as_ref().filter(|page| page.loading()) {
            return page.view(width);
        }
        if let Some(wait) = wait.filter(|_| self.ready || !overview) {
            return note("vault-wait", wait);
        }
        if let Some(page) = &self.sources {
            return page.view(width);
        }
        if overview {
            let s = &page_style(width);
            return page(vec![unnamed(self.list(wait, state.accounts.is_some(), s))]);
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
        }
        column(body).gap(10)
    }

    fn toolbar(&self, wait: Option<&'static str>, s: &Style) -> View<Action> {
        let idle = wait.is_none();
        let lead = if !self.ready || self.data.entries.is_empty() {
            if self.ready {
                text("vault-empty", model::EMPTY, s.title, 1)
            } else {
                spacer()
            }
        } else {
            let search = field(
                QUERY,
                (model::SEARCH_PLACEHOLDER, model::SEARCH_PLACEHOLDER),
                &self.query,
                |value| act(Change::Query(value)),
                s,
            );
            match self.visible().next() {
                Some((first, _)) => {
                    aligned(search.on_submit(act(Change::Select(first))), FIELD_HEIGHT)
                }
                None => aligned(search, FIELD_HEIGHT),
            }
        };
        let refresh = icon_button_sized(
            REFRESH,
            (model::REFRESH, icons::REFRESH),
            (s.icon, REFRESH_ICON),
            act(Change::Refresh),
        )
        .enabled(idle);
        let (new, _) = small(
            NEW,
            model::NEW_ENTRY,
            (act(Change::New), self.ready && idle),
            ButtonStyle::Primary,
            s,
        );
        let mut controls = vec![lead, refresh.width(SELECT_HEIGHT).height(SELECT_HEIGHT)];
        if self.ready || !idle {
            controls.push(new.width(NEW_WIDTH).height(SELECT_HEIGHT));
        }
        row(controls).center_items().gap(GAP).height(FIELD_HEIGHT)
    }

    fn list(&self, wait: Option<&'static str>, accounts: bool, s: &Style) -> (View<Action>, u16) {
        let mut parts = vec![(self.toolbar(wait, s), FIELD_HEIGHT)];
        let mut say = |key, value: &str| {
            let lines = lines(value, s);
            let small = peel::TextStyle {
                foreground: s.muted.foreground,
                ..appearance::small_label()
            };
            parts.push((text(key, value, small, lines), LINE * lines));
        };
        if let Some(wait) = wait {
            say("vault-wait", wait);
        }
        if let Some(message) = self.notice {
            say("vault-notice", message);
        }
        if let Some(message) = self.error {
            say("vault-error", message);
        }
        if self.ready && self.data.entries.is_empty() {
            say("vault-empty-hint", model::EMPTY_HINT);
        } else if self.ready {
            match self.visible().next() {
                Some((first, _)) => {
                    parts.push((aligned(self.entries(first), LIST_HEIGHT), LIST_HEIGHT))
                }
                None => say("vault-no-match", model::NO_MATCH),
            }
        }
        let sources = caret_button(
            (sources::LINK, "Secret providers"),
            (false, "Secret providers"),
            CARET_INSET,
            act(Change::Sources(sources::Event::Open)),
            s,
        )
        .enabled(!self.ready || wait.is_none());
        let gaps = GAP * u16::try_from(parts.len() - 1).unwrap_or(0);
        let above = gaps + parts.iter().map(|(_, height)| height).sum::<u16>();
        let mut content = vec![
            column(parts.into_iter().map(|(view, height)| view.height(height)))
                .gap(GAP)
                .height(above),
        ];
        let mut height = above;
        if self.ready || wait.is_some() {
            content.push(spacer().height(SOURCES_GAP));
            content.push(aligned(sources, DISCLOSURE));
            height += SOURCES_GAP + DISCLOSURE;
        }
        if accounts {
            let open = self.accounts.open();
            let title = "Connected accounts";
            let toggle = act(Change::Accounts(accounts::Event::Toggle));
            content.push(aligned(spacer().background(s.divider), 1));
            let accounts = caret_button(
                (accounts::LINK, title),
                (open, title),
                CARET_INSET,
                toggle,
                s,
            );
            content.push(aligned(accounts.expanded(open), DISCLOSURE));
            height += 1 + DISCLOSURE;
            if open {
                for (part, tall) in self.accounts.body(s) {
                    content.push(
                        row([spacer().width(ACCOUNT_INDENT), part])
                            .gap(0)
                            .height(tall),
                    );
                    content.push(spacer().height(ACCOUNT_GAP));
                    height += tall + ACCOUNT_GAP;
                }
            }
        }
        let content = column(content).gap(0).height(height);
        let outer = height + 2 * INSET + 1;
        card(
            vec![(
                column([
                    spacer().height(INSET + 1),
                    row([
                        spacer().width(INSET - LABEL_INSET),
                        content,
                        spacer().width(INSET),
                    ])
                    .gap(0)
                    .height(height),
                ])
                .gap(0)
                .height(outer),
                outer,
            )],
            s,
        )
    }

    fn entries(&self, first: u64) -> View<Action> {
        let rows = Rows::new(self.visible().map(|(id, entry)| {
            let row = model::vault_row(entry, &self.data.bruhs);
            Item::new(id, row.name).detail(format!("{}  {}", row.kind, row.scope))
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
        list_box(LIST, "Vault entries", rows, |id| act(Change::Select(id)))
            .initial_selection(first)
            .wrap_navigation()
            .height(LIST_HEIGHT)
    }
}
