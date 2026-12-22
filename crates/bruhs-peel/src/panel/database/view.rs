use super::*;
use crate::appearance;
use peel::{
    button, column, editor, heading, input, label, list_box, row, spacer, ControlStyle, View,
};

fn note(key: Key, value: impl Into<String>) -> View<Action> {
    label(key, value.into()).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}
fn primary(view: View<Action>) -> View<Action> {
    view.background(appearance::theme().selection)
        .corner_radius(7)
}

impl Browser {
    pub(super) fn rebuild(&mut self) {
        self.first += self.rows.items().len() as u64 + 1;
        let item = |i: usize, name: &str| Item::new(self.first + i as u64, name);
        let mut rows = Vec::new();
        match self.screen {
            Screen::Connections => {
                for (i, c) in self.connections.iter().enumerate() {
                    rows.push(
                        item(i, &c.name)
                            .detail(form::target_name(&c.target))
                            .trailing(if c.agent_access { "Shared" } else { "Private" }),
                    );
                }
            }
            Screen::Tables => {
                for (i, t) in self.tables.iter().enumerate() {
                    rows.push(item(i, &t.name).detail(format!("{} · {}", t.schema, t.kind)));
                }
            }
            Screen::Results => {
                if let Some(result) = &self.result {
                    for (i, record) in result.rows.iter().enumerate() {
                        let number = self
                            .page
                            .as_ref()
                            .map_or(0, |p| p.offset)
                            .saturating_add(i as u64 + 1);
                        let cells = result
                            .columns
                            .iter()
                            .zip(record)
                            .map(|(column, value)| {
                                let text = match value.as_deref() {
                                    None => "NULL",
                                    Some("") => "\"\"",
                                    Some(s) => s,
                                };
                                format!("{} = {}", column.name, text)
                            })
                            .collect::<Vec<_>>()
                            .join("    ·    ");
                        rows.push(
                            item(i, &format!("Row {number}"))
                                .detail(cells.clone())
                                .trailing(if self.selected.contains(&i) {
                                    "Selected"
                                } else {
                                    "Select"
                                })
                                .tooltip(cells),
                        );
                    }
                }
            }
            _ => {}
        }
        self.rows = Rows::new(rows)
            .expect("unique database row ids")
            .with_tooltips()
            .with_cells(60, |i, t| {
                let text = |key, s: &str, style| {
                    label(key, s).control_style(ControlStyle {
                        text: style,
                        ..Default::default()
                    })
                };
                column([
                    row([
                        text("database-row-name", &i.label, t.body),
                        text(
                            "database-row-state",
                            i.trailing.as_deref().unwrap_or_default(),
                            t.secondary,
                        )
                        .width(74),
                    ])
                    .height(20),
                    text(
                        "database-row-detail",
                        i.detail.as_deref().unwrap_or_default(),
                        t.secondary,
                    )
                    .height(20),
                ])
                .gap(4)
                .padding_xy(10, 8)
            });
    }
    fn list(&self, empty: &'static str) -> View<Action> {
        if self.rows.items().is_empty() {
            note("database-empty", empty)
        } else {
            list_box(
                "database-list",
                match self.screen {
                    Screen::Results => "Select result rows",
                    Screen::Tables => "Tables and views",
                    _ => "Project connections",
                },
                self.rows.clone(),
                |i| edit(Edit::Select(i)),
            )
            .initial_selection(self.first)
            .wrap_navigation()
        }
    }
    fn results(&self, parts: &mut Vec<View<Action>>, writable: bool) {
        let Some(result) = &self.result else { return };
        let meta = format!(
            "{} rows · {} ms{}",
            result.rows.len(),
            result.elapsed_ms,
            if result.truncated {
                " · Truncated"
            } else {
                ""
            }
        );
        parts.push(note("database-meta", meta).height(22));
        let headings = result
            .columns
            .iter()
            .map(|c| {
                if c.data_type.is_empty() {
                    c.name.clone()
                } else {
                    format!("{} ({})", c.name, c.data_type)
                }
            })
            .collect::<Vec<_>>()
            .join("  ·  ");
        parts.push(note("database-columns", headings).height(36));
        if !result.rows.is_empty() {
            parts.push(
                row([
                    button(
                        "database-all",
                        if self.selected.len() == result.rows.len() {
                            "Clear selection"
                        } else {
                            "Select all rows"
                        },
                        edit(Edit::SelectAll),
                    ),
                    button("database-inspect", "View row", edit(Edit::Inspect))
                        .enabled(self.selected.len() == 1),
                ])
                .height(30)
                .gap(6),
            );
        }
        parts.push(self.list("No matching rows."));
        if self.page.is_some() {
            parts.push(
                row([
                    button("database-prev", "Previous", edit(Edit::Browse(-1)))
                        .enabled(!self.previous.is_empty()),
                    button("database-next", "Next", edit(Edit::Browse(1)))
                        .enabled(result.next_offset.is_some()),
                ])
                .height(30)
                .gap(6),
            );
        }
        parts.push(
            primary(button(
                "database-attach",
                format!("Add to draft ({})", self.selected.len()),
                edit(Edit::Attach),
            ))
            .enabled(writable && !self.selected.is_empty())
            .height(34),
        );
    }
    fn browser(&self, writable: bool) -> View<Action> {
        let mut parts = Vec::new();
        let mut header = Vec::new();
        if self.screen != Screen::Connections {
            header.push(
                button("database-back", "Back", edit(Edit::Back))
                    .enabled(!self.busy())
                    .width(54),
            );
        }
        header.push(heading(
            "database-heading",
            self.current
                .as_ref()
                .map_or("Databases", |c| c.name.as_str()),
        ));
        if self.screen == Screen::Connections {
            header.push(
                button("database-refresh", "Refresh", edit(Edit::Refresh))
                    .enabled(!self.busy())
                    .width(72),
            );
        }
        parts.push(row(header).center_items().gap(6).height(32));
        if self.screen == Screen::Connections {
            parts.push(note("database-hint","Read-only queries. Agent access starts off. Only selected rows can be added to chat.").height(60));
        }
        if let Some(error) = &self.error {
            parts.push(note("database-error", error).height(60));
        }
        if let Some(status) = &self.notice {
            parts.push(note("database-notice", status).height(38));
        }
        if self.busy() {
            if self.request.is_some() {
                parts
                    .push(button("database-cancel", "Cancel query", edit(Edit::Cancel)).height(32));
            }
            parts.push(note("database-loading", "Working…"));
        } else {
            match self.screen {
                Screen::Connections => {
                    parts.push(
                        primary(button(
                            "database-connect",
                            "Connect",
                            edit(Edit::Connect(true)),
                        ))
                        .enabled(writable)
                        .height(34),
                    );
                    if self.error.is_none() {
                        parts.push(self.list("No connections saved in this project."));
                    }
                }
                Screen::Tables => {
                    if let Some(c) = &self.current {
                        parts
                            .push(note("database-target", form::target_name(&c.target)).height(44));
                        parts.push(
                            row([
                                button("database-edit", "Edit", edit(Edit::Connect(false)))
                                    .enabled(writable)
                                    .width(62),
                                button(
                                    "database-grant",
                                    if c.agent_access {
                                        "Revoke agent access"
                                    } else {
                                        "Allow agent access"
                                    },
                                    edit(Edit::Grant),
                                )
                                .enabled(writable),
                            ])
                            .height(32)
                            .gap(6),
                        );
                        parts.push(
                            primary(button("database-sql", "Query · Read only", edit(Edit::Sql)))
                                .height(32),
                        );
                        parts.push(note("database-schema", "Tables and views").height(22));
                        if self.error.is_none() {
                            parts.push(self.list("No tables or views."));
                        }
                    }
                }
                Screen::Browse => {
                    if let Some(t) = &self.table {
                        parts.push(
                            label("database-table", format!("{}.{}", t.schema, t.name)).height(26),
                        );
                    }
                    parts.push(
                        button(
                            "database-describe",
                            "Describe columns",
                            edit(Edit::Describe),
                        )
                        .height(32),
                    );
                    parts.push(note("database-filter-label", "Filter column and value").height(22));
                    parts.push(
                        row([
                            input(
                                "database-column",
                                "Filter column",
                                &self.filter.column,
                                |s| edit(Edit::Text(Field::FilterColumn, s)),
                            ),
                            input("database-filter", "Filter value", &self.filter.text, |s| {
                                edit(Edit::Text(Field::Filter, s))
                            }),
                        ])
                        .height(32)
                        .gap(6),
                    );
                    parts.push(note("database-sort-label", "Sort column").height(22));
                    parts.push(
                        row([
                            input("database-sort", "Sort column", &self.filter.sort, |s| {
                                edit(Edit::Text(Field::Sort, s))
                            }),
                            button(
                                "database-order",
                                if self.filter.descending {
                                    "Descending"
                                } else {
                                    "Ascending"
                                },
                                edit(Edit::Descending),
                            )
                            .width(108),
                        ])
                        .height(32)
                        .gap(6),
                    );
                    parts.push(
                        primary(button(
                            "database-browse",
                            "Browse rows",
                            edit(Edit::Browse(0)),
                        ))
                        .height(34),
                    );
                    parts.push(spacer());
                }
                Screen::Query => {
                    parts.push(
                        note("database-query-label", "One read-only SQL statement").height(24),
                    );
                    let theme = appearance::theme();
                    parts.push(
                        editor(
                            "database-query",
                            "Read-only SQL",
                            self.sql_id,
                            &self.sql,
                            |s| edit(Edit::Text(Field::Sql, s)),
                        )
                        .control_style(ControlStyle {
                            text_padding: Some((10, 8)),
                            fill: Some(theme.surface),
                            ..appearance::outline(&theme, theme.surface)
                        }),
                    );
                    parts.push(
                        primary(button("database-run", "Run query", edit(Edit::Run)))
                            .enabled(!self.sql.trim().is_empty())
                            .height(34),
                    );
                }
                Screen::Results => self.results(&mut parts, writable),
            }
        }
        column(parts).gap(8).padding(10)
    }
}

impl Sidebar {
    pub(in crate::panel) fn files_and_data(&self) -> View<Action> {
        let p = &self.panel;
        if p.root.is_none() || !p.service.as_ref().is_some_and(|s| s.supports_databases()) {
            return p.project();
        }
        let db = &p.database;
        let files = button("files-mode", "Files", edit(Edit::Files));
        let databases = button("databases-mode", "Databases", edit(Edit::Open));
        let modes = if db.active {
            [files, primary(databases)]
        } else {
            [primary(files), databases]
        };
        column([
            row(modes).gap(6).padding_xy(10, 6).height(44),
            if db.active {
                db.browser(self.database_write())
            } else {
                p.project()
            },
        ])
        .gap(0)
    }
}
