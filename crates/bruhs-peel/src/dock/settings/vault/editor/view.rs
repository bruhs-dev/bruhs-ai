use super::super::view::note;
use super::*;
use peel::secure_input;

fn choice(menu: Menu, current: &str) -> View<Action> {
    button(
        menu.key(),
        format!("{}  ·  {current}  ⌄", menu.label()),
        form(Event::Menu(menu)),
    )
    .height(34)
}

impl Editor {
    fn options(&self, menu: Menu, first: u64, data: &VaultListing) -> View<Action> {
        let entries: Vec<(String, bool)> = match menu {
            Menu::Kind => model::KIND_OPTIONS
                .iter()
                .map(|&(k, _, label)| (label.into(), self.draft.kind == k))
                .collect(),
            Menu::Scope => model::SCOPE_OPTIONS
                .iter()
                .take(menu.count(data))
                .map(|&(s, _, label)| (label.into(), self.draft.scope == s))
                .collect(),
            Menu::Source => model::SOURCE_OPTIONS
                .iter()
                .map(|&(s, _, label)| (label.into(), self.draft.source == s))
                .collect(),
            Menu::Bruh => data
                .bruhs
                .iter()
                .map(|b| (model::bruh_choice_label(b), self.draft.bruh == b.agent_id))
                .collect(),
        };
        let selected = entries.iter().position(|(_, set)| *set).unwrap_or_default();
        let rows = Rows::new(entries.into_iter().enumerate().map(|(i, (label, set))| {
            Item::new(
                first + i as u64,
                if set { format!("✓  {label}") } else { label },
            )
        }))
        .expect("distinct vault options");
        let mut parts = vec![
            heading("vault-options-label", menu.label()).height(26),
            list_box(OPTIONS, menu.label(), rows, |id| form(Event::Choose(id)))
                .initial_selection(first + selected as u64)
                .wrap_navigation()
                .height(186),
        ];
        if menu == Menu::Scope && data.bruhs.is_empty() {
            parts.push(note("vault-no-bruhs", model::NO_BRUHS));
        }
        parts.push(button("vault-options-cancel", model::CANCEL, act(Change::Back)).height(34));
        column(parts).gap(12)
    }
    fn text_field(&self, field: Field) -> View<Action> {
        let title = field.label();
        let draft = &self.draft;
        let input = match field {
            Field::Name => input(NAME, title, &draft.name, |s| form(Event::Name(s))),
            Field::SignIn => input("vault-url", title, &draft.url, |s| form(Event::Url(s))),
            Field::Username => input("vault-username", title, &draft.username, |s| {
                form(Event::Username(s))
            }),
            Field::UsernameRef => input("vault-username-ref", title, &draft.username_ref, |s| {
                form(Event::UserRef(s))
            }),
            Field::PasswordRef => input("vault-password-ref", title, &draft.password_ref, |s| {
                form(Event::PasswordRef(s))
            }),
            Field::TotpRef => input("vault-totp-ref", title, &draft.totp_ref, |s| {
                form(Event::TotpRef(s))
            }),
            Field::Reference => input("vault-reference", title, &draft.reference, |s| {
                form(Event::Reference(s))
            }),
            Field::Value => {
                secure_input("vault-value", title, self.clear, |s| form(Event::Value(s)))
            }
            Field::Password => secure_input("vault-password", title, self.clear, |s| {
                form(Event::Password(s))
            }),
            Field::Totp => secure_input("vault-totp", title, self.clear, |s| form(Event::Totp(s))),
            _ => unreachable!(),
        };
        input.on_submit(act(Change::Save(self.id))).height(34)
    }
    fn scope(&self, parts: &mut Vec<View<Action>>, data: &VaultListing) {
        let scope = self.draft.scope;
        let current = model::SCOPE_OPTIONS
            .iter()
            .find(|(s, ..)| *s == scope)
            .map_or("", |(_, _, label)| *label);
        parts.push(choice(Menu::Scope, current));
        match scope {
            Scope::Global => {}
            Scope::Project => parts.push(
                input(
                    "vault-project",
                    model::FIELD_PROJECT,
                    &self.draft.project,
                    |s| form(Event::Project(s)),
                )
                .on_submit(act(Change::Save(self.id)))
                .height(34),
            ),
            Scope::Bruh => {
                let chosen = data
                    .bruhs
                    .iter()
                    .find(|b| b.agent_id == self.draft.bruh)
                    .map(model::bruh_choice_label);
                parts.push(choice(
                    Menu::Bruh,
                    chosen.as_deref().unwrap_or(model::CHOOSE_BRUH),
                ));
            }
        }
    }
    pub(in crate::dock::settings::vault) fn view(
        &self,
        data: &VaultListing,
        width: f64,
    ) -> View<Action> {
        if let Some((menu, first)) = self.menu {
            return self.options(menu, first, data);
        }
        let old = self.old.as_ref();
        let mut parts = vec![heading(
            "vault-form-title",
            if old.is_some() {
                "Edit entry"
            } else {
                model::NEW_ENTRY
            },
        )
        .height(28)];
        if let Some(old) = old {
            parts.push(super::super::view::identity(old, data));
            parts.push(note("vault-fixed", model::FIXED_HINT));
        }
        for field in self.fields() {
            if old.is_some() && field.fixed_on_edit() {
                continue;
            }
            match field {
                Field::Kind => parts.push(choice(Menu::Kind, model::kind_label(self.draft.kind))),
                Field::UsedBy => self.scope(&mut parts, data),
                Field::StoredIn => {
                    let source = model::SOURCE_OPTIONS
                        .iter()
                        .find(|(source, ..)| *source == self.draft.source)
                        .map_or("", |(_, _, name)| *name);
                    parts.push(choice(Menu::Source, source));
                }
                Field::Totp => {
                    if self.can_remove() {
                        parts.push(
                            button(
                                "vault-remove-code",
                                if self.draft.remove_totp {
                                    "Keep one-time code"
                                } else {
                                    model::FIELD_REMOVE_TOTP
                                },
                                form(Event::Remove),
                            )
                            .height(34),
                        );
                    }
                    if !self.draft.remove_totp {
                        parts.push(self.text_field(field));
                        parts.push(note("vault-totp-hint", model::TOTP_HINT));
                    } else {
                        parts.push(note(
                            "vault-remove-warning",
                            "Saving will remove the existing one-time code.",
                        ));
                    }
                }
                _ => parts.push(self.text_field(field)),
            }
        }
        let source = match self.draft.kind {
            Kind::OnePassword => Source::OnePassword,
            Kind::Bitwarden => Source::Bitwarden,
            Kind::Login => self.draft.source,
            Kind::Value => Source::Saved,
        };
        match source {
            Source::Saved if old.is_some() => parts.push(note("vault-keep-hint", model::KEEP_HINT)),
            Source::OnePassword | Source::Bitwarden => {
                let hint = if source == Source::OnePassword {
                    model::REFERENCE_HINT
                } else {
                    model::BITWARDEN_REFERENCE_HINT
                };
                parts.push(note("vault-reference-hint", hint));
                if source == Source::OnePassword && !data.one_password {
                    parts.push(
                        note("vault-op-missing", model::OP_MISSING_HINT).height(if width < 400. {
                            74
                        } else {
                            46
                        }),
                    );
                }
            }
            _ => {}
        }
        parts.push(
            row([
                button(CANCEL, model::CANCEL, act(Change::Back)),
                button(SAVE, model::SAVE_ENTRY, act(Change::Save(self.id))),
            ])
            .gap(8)
            .height(34),
        );
        column(parts).gap(9)
    }
}
