use super::*;

impl Editor {
    pub(in crate::dock::settings::providers::acp) fn registry_fields(
        &self,
        items: &mut Vec<View<Action>>,
        origin: &RegistryOrigin,
        inline: bool,
    ) {
        items.push(
            label(
                "acp-registry-origin",
                format!(
                    "{}  ·  v{}  ·  {}",
                    origin.agent_id, origin.version, origin.distribution
                ),
            )
            .height(24),
        );
        items.push(hint(
            "acp-managed-command",
            &format!("Managed launcher   {}", self.draft.command),
        ));
        items.push(self.field(
            EXEC,
            "Executable override",
            origin.executable_override.as_deref().unwrap_or_default(),
            |s| choose(Choice::Override(s)),
            inline,
        ));
        items.push(self.field(
            AUTH,
            "Authentication method ID",
            origin.auth_method_id.as_deref().unwrap_or_default(),
            |s| choose(Choice::Auth(s)),
            inline,
        ));
        items.push(hint(
            "acp-registry-defaults",
            "Leave these fields blank to use the registry launcher and default sign-in method.",
        ));
    }

    pub(in crate::dock::settings::providers::acp) fn registry_button(&self) -> View<Action> {
        small(
            BROWSE,
            "ACP Registry",
            Event::Registry(Choice::Browse(self.session)),
            ButtonStyle::Outline,
        )
    }
}

impl Picker {
    pub(super) fn status(&self) -> String {
        match self.matches.len() {
            0 => "No compatible agents found.".into(),
            1 => "1 compatible agent found.".into(),
            n if n > 20 => {
                format!("Showing 20 of {n} compatible agents. Refine your search to see more.")
            }
            n => format!("{n} compatible agents found."),
        }
    }

    pub(in crate::dock::settings::providers::acp) fn body(&self, inline: bool) -> Parts {
        let mut items = vec![label("acp-registry-heading", "ACP Registry").height(24)];
        let cancel = small(
            "acp-registry-cancel",
            "Cancel",
            Event::Back,
            ButtonStyle::Outline,
        );
        let back = small("acp-registry-back", "Back", Event::Back, ButtonStyle::Ghost);
        if let Some(entry) = self.selected() {
            let origin = &entry.origin;
            items.push(label("acp-agent-name", entry.agent.name()).height(26));
            items.push(hint(
                "acp-agent-version",
                &format!(
                    "{}   ·   v{}   ·   {}",
                    origin.agent_id, origin.version, origin.distribution
                ),
            ));
            if !entry.agent.description().is_empty() {
                items.push(hint("acp-agent-description", entry.agent.description()).height(68));
            }
            if self.pending.is_some() {
                items.push(label("acp-registry-busy", "Preparing this release…").height(32));
                return (items, vec![cancel]);
            }
            let reuse = self
                .prepared
                .as_ref()
                .is_some_and(|(key, _)| *key == entry.key);
            let warning = if reuse {
                "Continue editing the prepared release. Your changes have not been saved."
            } else {
                "Only prepare software you trust. This downloads a release or uses a package manager on this Mac. Package installation may run code."
            };
            items.push(hint("acp-registry-trust", warning).height(if inline { 52 } else { 80 }));
            let confirm = small(
                PREPARE_BUTTON,
                if reuse {
                    "Continue editing"
                } else {
                    "Prepare release"
                },
                Event::Registry(Choice::Install(self.ticket)),
                ButtonStyle::Primary,
            );
            return (items, vec![back, confirm]);
        }
        let toggle = small(
            if self.manual {
                "acp-source-browse"
            } else {
                "acp-source-id"
            },
            if self.manual {
                "Browse registry"
            } else {
                "Enter manually"
            },
            Event::Registry(Choice::Manual(self.ticket, !self.manual)),
            ButtonStyle::Ghost,
        )
        .enabled(!self.loading);
        let refresh = small(
            "acp-registry-refresh",
            "Refresh",
            Event::Registry(Choice::Refresh(self.ticket)),
            ButtonStyle::Outline,
        )
        .enabled(!self.loading);
        let has_rows = !self.loading && !self.matches.is_empty();
        let query = if self.manual {
            input(IDENTIFIER, "Official registry agent ID", &self.id, |text| {
                choose(Choice::Id(text))
            })
            .on_submit(choose(Choice::Find(self.ticket)))
        } else {
            let field = input(SEARCH, "Search ACP Registry", &self.query, |text| {
                choose(Choice::Search(text))
            });
            if has_rows {
                field.navigates(RESULTS)
            } else {
                field
            }
        }
        .height(34)
        .on_cancel(action(Event::Back));
        items.push(if inline {
            row([query, toggle, refresh])
                .gap(8)
                .center_items()
                .height(34)
        } else {
            column([query, row([toggle, refresh]).gap(8).height(32)])
                .gap(8)
                .height(74)
        });
        if self.loading {
            items.push(label("acp-registry-loading", "Searching the ACP Registry…").height(24));
        } else if self.cached {
            items.push(
                label(
                    "acp-registry-cached",
                    "Showing the last available registry index.",
                )
                .height(24),
            );
        }
        if self.manual {
            items.push(hint(
                "acp-registry-manual",
                "Use the exact ID of a compatible agent in the official registry.",
            ));
            let review = small(
                "acp-registry-review",
                "Review",
                Event::Registry(Choice::Find(self.ticket)),
                ButtonStyle::Primary,
            )
            .enabled(!self.loading);
            return (items, vec![back, review]);
        }
        if !self.loading {
            items.push(
                label("acp-registry-count", self.status())
                    .height(if inline { 22 } else { 40 })
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        if has_rows {
            let rows = Rows::new(self.matches.iter().take(20).filter_map(|key| {
                let e = self.entries.iter().find(|e| e.key == *key)?;
                let origin = &e.origin;
                let added = if e.added { "  ·  Added" } else { "" };
                Some(
                    Item::new(*key, format!("{}{added}", e.agent.name())).detail(format!(
                        "{}  ·  v{}  ·  {}",
                        origin.agent_id, origin.version, origin.distribution
                    )),
                )
            }))
            .expect("distinct agent tickets");
            let height = u16::try_from(self.matches.len().min(4)).unwrap_or(4) * DETAIL_ROW;
            items.push(
                list_box(
                    RESULTS,
                    "ACP Registry results. Open an agent to review its release.",
                    rows,
                    |key| choose(Choice::Review(key)),
                )
                .height(height),
            );
        }
        (items, vec![back])
    }
}
