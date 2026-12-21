use super::*;
use crate::appearance;
use peel::{
    button, column, document, heading, input, label, row, spacer, ControlStyle, Dialog, Rect,
    SecretText, TextBuffer, View,
};

#[derive(Default)]
pub(super) struct Form {
    id: Uuid,
    previous: Option<DatabaseConnection>,
    name: String,
    postgres: bool,
    path: String,
    host: String,
    port: String,
    user: String,
    database: String,
    password: SecretText,
    clear: u64,
    dirty: bool,
}

pub(super) enum Review {
    Details(peel::TextSnapshot),
    Save(DatabaseTarget),
    Grant(DatabaseGrant),
    Attach(String),
    Discard,
}

pub(super) fn target_name(target: &DatabaseTarget) -> String {
    match target {
        DatabaseTarget::Sqlite { path } => format!("SQLite · {path}"),
        DatabaseTarget::Postgres {
            host,
            port,
            database,
            user,
        } => format!("PostgreSQL · {user}@{host}:{port}/{database}"),
    }
}

impl Form {
    fn start(previous: Option<DatabaseConnection>) -> Self {
        let mut f = Self {
            id: Uuid::new_v4(),
            port: "5432".into(),
            ..Default::default()
        };
        if let Some(c) = previous {
            f.id = c.id;
            f.name.clone_from(&c.name);
            match &c.target {
                DatabaseTarget::Sqlite { path } => f.path.clone_from(path),
                DatabaseTarget::Postgres {
                    host,
                    port,
                    database,
                    user,
                } => {
                    f.postgres = true;
                    f.host.clone_from(host);
                    f.port = port.to_string();
                    f.database.clone_from(database);
                    f.user.clone_from(user);
                }
            }
            f.previous = Some(c);
        }
        f
    }
    fn target(&self) -> Result<DatabaseTarget, &'static str> {
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            return Err("Enter a connection name.");
        }
        if self.postgres {
            if self.host.trim().is_empty()
                || self.database.trim().is_empty()
                || self.user.trim().is_empty()
            {
                return Err("Enter a host, database and user.");
            }
            Ok(DatabaseTarget::Postgres {
                host: self.host.trim().into(),
                port: self
                    .port
                    .trim()
                    .parse()
                    .ok()
                    .filter(|p| *p != 0)
                    .ok_or("Enter a valid PostgreSQL port.")?,
                database: self.database.trim().into(),
                user: self.user.trim().into(),
            })
        } else {
            let path = self.path.trim();
            if !std::path::Path::new(path).is_absolute() {
                return Err("Enter the full path to an existing SQLite file.");
            }
            Ok(DatabaseTarget::Sqlite { path: path.into() })
        }
    }
    fn credential(&self, target: &DatabaseTarget) -> &'static str {
        if !self.password.is_empty() {
            "A new password will be saved in the OS credential store."
        } else if self
            .previous
            .as_ref()
            .is_some_and(|c| c.password_saved && c.target == *target)
        {
            "The saved password will be kept."
        } else {
            ""
        }
    }
    fn fields(&self) -> Vec<View<Action>> {
        let mut parts = vec![
            heading(
                "database-title",
                if self.previous.is_some() {
                    "Edit connection"
                } else {
                    "Connect to a database"
                },
            )
            .height(28),
            button(
                "database-provider",
                if self.postgres {
                    "PostgreSQL · Switch to SQLite"
                } else {
                    "SQLite · Switch to PostgreSQL"
                },
                edit(Edit::Provider),
            )
            .height(32),
            label("database-name-label", "Connection name").height(18),
            input("database-name", "Connection name", &self.name, |s| {
                edit(Edit::Text(Field::Name, s))
            })
            .height(32),
        ];
        if self.postgres {
            parts.extend([
                label("database-host-label", "Host and port").height(18),
                row([
                    input("database-host", "Host", &self.host, |s| {
                        edit(Edit::Text(Field::Host, s))
                    }),
                    input("database-port", "Port", &self.port, |s| {
                        edit(Edit::Text(Field::Port, s))
                    })
                    .width(86),
                ])
                .height(32)
                .gap(6),
                label("database-db-label", "Database and user").height(18),
                row([
                    input("database-db", "Database", &self.database, |s| {
                        edit(Edit::Text(Field::Database, s))
                    }),
                    input("database-user", "User", &self.user, |s| {
                        edit(Edit::Text(Field::User, s))
                    }),
                ])
                .height(32)
                .gap(6),
                label("database-password-label", "Password · Optional").height(18),
                peel::secure_input("database-password", "Database password", self.clear, |s| {
                    edit(Edit::Password(s))
                })
                .height(32),
            ]);
        } else {
            parts.extend([
                label("database-path-label", "Full path to the SQLite file").height(18),
                input("database-path", "SQLite file path", &self.path, |s| {
                    edit(Edit::Text(Field::Path, s))
                })
                .height(32),
            ]);
        }
        parts
    }
}
impl Browser {
    pub(super) fn connect(&mut self, new: bool, cx: &mut Context<Action>) {
        if (new && self.screen == Screen::Connections) || (!new && self.screen == Screen::Tables) {
            self.form = Some(Form::start(self.current.clone()));
            self.error = None;
            cx.focus("database-name");
        }
    }
    pub(super) fn saved_matches(&self, c: &DatabaseConnection) -> bool {
        match &self.review {
            Some(Review::Grant(g)) => {
                g.id == c.id
                    && g.expected_revision < c.revision
                    && g.enabled == c.agent_access
                    && self
                        .current
                        .as_ref()
                        .is_some_and(|old| old.target == c.target)
            }
            Some(Review::Save(_)) => self.form.as_ref().is_some_and(|f| {
                f.id == c.id
                    && f.previous
                        .as_ref()
                        .is_none_or(|old| old.revision < c.revision)
            }),
            _ => false,
        }
    }
    pub(super) fn modal(
        &mut self,
        event: Edit,
        writable: bool,
        cx: &mut Context<Action>,
    ) -> Option<Command> {
        let return_key = match self.screen {
            Screen::Connections => "database-connect",
            Screen::Results if matches!(self.review, Some(Review::Details(_))) => {
                "database-inspect"
            }
            Screen::Results => "database-attach",
            _ => "database-edit",
        };
        match event {
            Edit::Dismiss => {
                self.error = None;
                if self.review.take().is_some() {
                    if let Some(f) = &mut self.form {
                        if !f.password.is_empty() {
                            f.password = SecretText::default();
                            f.clear += 1;
                            self.error = Some("Re-enter the password before saving.".into());
                        }
                        cx.focus("database-name");
                    } else {
                        cx.focus(return_key);
                    }
                } else if self.form.as_ref().is_some_and(|f| f.dirty) {
                    self.review = Some(Review::Discard);
                    cx.focus("database-dismiss");
                } else {
                    self.form = None;
                    cx.focus(return_key);
                }
            }
            Edit::Discard if matches!(self.review, Some(Review::Discard)) => {
                self.form = None;
                self.review = None;
                self.error = None;
                cx.focus(return_key);
            }
            _ if !writable => {}
            Edit::Confirm => {
                return match self.review.as_ref()? {
                    Review::Attach(_) => Some(Command::List),
                    Review::Grant(g) => Some(Command::Grant(g.clone())),
                    Review::Save(target) => {
                        let f = self.form.as_mut()?;
                        let value = std::mem::take(&mut f.password);
                        f.clear += 1;
                        Some(Command::Save(SaveDatabase {
                            id: f.id,
                            project_path: self.project.clone(),
                            expected_revision: f.previous.as_ref().map(|c| c.revision),
                            name: f.name.trim().into(),
                            target: target.clone(),
                            password: (!value.is_empty()).then(|| value.into_unprotected()),
                        }))
                    }
                    Review::Details(_) | Review::Discard => None,
                }
            }
            _ if self.review.is_some() => {}
            Edit::Review => match self.form.as_ref()?.target() {
                Ok(target) => {
                    self.review = Some(Review::Save(target));
                    self.error = None;
                    cx.focus("database-dismiss");
                }
                Err(reason) => self.error = Some(reason.into()),
            },
            _ => {
                let f = self.form.as_mut()?;
                match event {
                    Edit::Provider => {
                        f.postgres = !f.postgres;
                        f.password = SecretText::default();
                        f.clear += 1;
                    }
                    Edit::Password(value) if f.postgres => f.password = value,
                    Edit::Text(field, value) => match field {
                        Field::Name => f.name = value,
                        Field::Host => f.host = value,
                        Field::Port => f.port = value,
                        Field::Database => f.database = value,
                        Field::User => f.user = value,
                        Field::Path => f.path = value,
                        _ => return None,
                    },
                    _ => return None,
                }
                self.error = None;
                f.dirty = true;
            }
        }
        None
    }
    fn review_body(&self, review: &Review) -> Option<(&'static str, &'static str, String)> {
        Some(match review {
            Review::Details(_) => return None,
            Review::Discard => (
                "Discard changes?",
                "Discard",
                "The connection hasn’t been saved.".into(),
            ),
            Review::Grant(g) => {
                let c = self.current.as_ref()?;
                let (title, yes, change) = if g.enabled {
                    (
                        "Allow agent access?",
                        "Allow access",
                        "Agents in this project will be able to run read-only queries.",
                    )
                } else {
                    ("Revoke agent access?","Revoke access","Agents in this project will lose access. Active queries will be cancelled.")
                };
                (
                    title,
                    yes,
                    format!(
                        "{}\n{}\n\n{}\n\n{}",
                        c.name,
                        target_name(&c.target),
                        self.project,
                        change
                    ),
                )
            }
            Review::Attach(text) => (
                "Add selected rows to chat?",
                "Add to draft",
                format!("Nothing will be sent until you send the draft.\n\n{text}"),
            ),
            Review::Save(target) => {
                let f = self.form.as_ref()?;
                let grant = if f
                    .previous
                    .as_ref()
                    .is_some_and(|c| c.target == *target && c.agent_access)
                {
                    "Agent access stays on."
                } else {
                    "Agent access will be off."
                };
                (
                    "Save this connection?",
                    "Save",
                    format!(
                        "{}\n{}\n\nProject\n{}\n\nRead-only · {grant}\n{}",
                        f.name,
                        target_name(target),
                        self.project,
                        f.credential(target)
                    ),
                )
            }
        })
    }
    pub(in crate::panel) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let theme = appearance::theme();
        let discard = matches!(self.review, Some(Review::Discard));
        let width = (bounds.width - 24.).clamp(0., 510.);
        let mut height = if self.form.as_ref().is_some_and(|f| !f.postgres) && self.review.is_none()
        {
            360.
        } else {
            520.
        };
        if discard {
            height = 200.;
        }
        let height = (bounds.height - 24.).clamp(0., height);
        if let Some(Review::Details(text)) = &self.review {
            return Some(Dialog {
                bounds: Rect {
                    x: (bounds.width - width) * 0.5,
                    y: (bounds.height - height) * 0.5,
                    width,
                    height,
                },
                body: column([
                    heading("database-detail-title", "Row details").height(28),
                    document("database-detail", "Column values", text.clone()),
                    row([
                        spacer(),
                        button("database-dismiss", "Close", edit(Edit::Dismiss)).width(80),
                    ])
                    .height(32),
                ])
                .padding(16)
                .gap(8)
                .background(theme.surface)
                .corner_radius(14),
                dismiss: edit(Edit::Dismiss),
            });
        }
        let (mut parts, caption, submit, key, event) = if let Some(review) = &self.review {
            let (title, submit, text) = self.review_body(review)?;
            let mut detail = TextBuffer::default();
            detail.push(&text);
            let parts = vec![
                heading("database-title", title).height(27),
                document(
                    "database-review-text",
                    "Review database changes",
                    detail.snapshot().start_at_top(true),
                ),
            ];
            let caption = if discard {
                "Keep editing"
            } else if self.form.is_some() {
                "Back"
            } else {
                "Cancel"
            };
            (
                parts,
                caption,
                submit,
                "database-confirm",
                if discard {
                    Edit::Discard
                } else {
                    Edit::Confirm
                },
            )
        } else {
            let f = self.form.as_ref()?;
            let parts = f.fields();
            (parts, "Cancel", "Review", "database-review", Edit::Review)
        };
        if let Some(error) = &self.error {
            parts.push(
                label("database-form-error", error)
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(48),
            );
        }
        parts.push(spacer().height(if self.review.is_some() { 0 } else { 8 }));
        parts.push(
            row([
                spacer(),
                button("database-dismiss", caption, edit(Edit::Dismiss))
                    .width(108)
                    .enabled(!self.busy()),
                button(
                    key,
                    if self.busy() { "Working…" } else { submit },
                    edit(event),
                )
                .width(118)
                .enabled(!self.busy())
                .background(theme.selection)
                .corner_radius(7),
            ])
            .gap(6)
            .height(33),
        );
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(parts)
                .padding(16)
                .gap(8)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: edit(Edit::Dismiss),
        })
    }
}
