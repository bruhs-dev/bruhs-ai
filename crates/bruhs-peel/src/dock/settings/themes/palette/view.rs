use super::*;

fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(44)
}

fn swatch(value: &str) -> View<Action> {
    let base = appearance::prose().palette.surface[1];
    let fill = bruhs_models::css_color::parse(value).map_or(base, |color| {
        theme::color::composite(color.to_rgba8(), base)
    });
    spacer()
        .width(34)
        .height(34)
        .background(Rgb::from_hex(fill))
        .corner_radius(9)
}

impl Draft {
    fn field(
        &self,
        role: Role,
        title: &str,
        key: Key,
        callback: fn(String) -> Action,
    ) -> View<Action> {
        let value = self
            .file
            .modes
            .get(&self.mode)
            .and_then(|colors| colors.get(&role))
            .map_or("", String::as_str);
        row([
            label(
                match key {
                    "theme-role-canvas" => "theme-background-title",
                    "theme-role-accent-fill" => "theme-accent-title",
                    _ => "theme-role-title",
                },
                title.to_owned(),
            )
            .width(160),
            swatch(value),
            input(key, title, value, callback)
                .select_on_focus()
                .height(34),
        ])
        .gap(10)
        .height(36)
        .center_items()
    }

    fn fields(&self) -> Vec<View<Action>> {
        let mode = |key, title, mode| {
            button(key, title, send(Event::Mode(mode)))
                .radio_group("theme-editor-mode", self.mode == mode)
                .background(if self.mode == mode {
                    appearance::theme().selection
                } else {
                    appearance::theme().surface
                })
                .corner_radius(8)
        };
        let mut fields = vec![
            label("theme-name-title", "Theme name").height(22),
            input(NAME, "Theme name", &self.file.name, |name| {
                send(Event::Name(name))
            })
            .select_on_focus()
            .height(36),
            row([
                mode("theme-edit-light", "Light", Mode::Light),
                mode("theme-edit-dark", "Dark", Mode::Dark),
            ])
            .gap(6)
            .height(36),
            self.field(Role::Canvas, "Background", "theme-role-canvas", |s| {
                send(Event::Color(Some(Role::Canvas), s))
            }),
            self.field(Role::AccentFill, "Accent", "theme-role-accent-fill", |s| {
                send(Event::Color(Some(Role::AccentFill), s))
            }),
            button(
                "theme-editor-advanced",
                if self.advanced {
                    "Hide advanced colors"
                } else {
                    "Advanced colors"
                },
                send(Event::Advanced),
            )
            .height(34),
        ];
        if self.advanced {
            let mut search = input(FILTER, "Filter colors", &self.filter, |query| {
                send(Event::Filter(query))
            })
            .height(34);
            let rows = Rows::new(self.roles().map(|(id, role)| {
                Item::new(id, format!("{}  ·  {}", role.group().label(), role.label()))
            }))
            .expect("unique roles");
            if let Some((id, _)) = self.roles().next() {
                search = search.on_submit(send(Event::Role(id)));
            }
            fields.push(search);
            if rows.items().is_empty() {
                fields.push(note("theme-no-colors", "No matching colors."));
            } else {
                fields.push(
                    list_box(ROLES, "Colors", rows, |id| send(Event::Role(id)))
                        .wrap_navigation()
                        .height(120),
                );
            }
            if let Some(role) = self.role {
                fields.push(self.field(role, role.label(), "theme-role-value", |s| {
                    send(Event::Color(None, s))
                }));
            }
        }
        fields.push(note(
            "theme-editor-hint",
            "Use a CSS color or hex value. Clear a field to use its default.",
        ));
        fields
    }
}

impl Editor {
    pub(in crate::dock::settings) fn dialog(
        &self,
        bounds: Rect,
        choices: &Choices,
    ) -> Dialog<Action> {
        let (title, mut content, submit, preferred) = match &self.page {
            Page::Library => {
                let names = ThemeFamily::ALL
                    .iter()
                    .map(|family| format!("{}  ·  Built-in", family.label()))
                    .chain(choices.installed().iter().map(|file| file.name.clone()));
                let rows = Rows::new((0u64..).zip(names).map(|(id, name)| Item::new(id, name)))
                    .expect("unique theme rows");
                (
                    "Manage themes",
                    vec![
                        list_box(LIBRARY, "Themes", rows, |id| send(Event::Pick(id)))
                            .wrap_navigation()
                            .height(260),
                        note(
                            "theme-library-hint",
                            "Choose a theme to duplicate, edit or remove.",
                        ),
                    ],
                    None,
                    478.,
                )
            }
            Page::Detail {
                file,
                confirm: true,
                ..
            } => (
                "Remove theme?",
                vec![note(
                    "theme-remove-warning",
                    format!(
                        "Remove “{}” from your library? This cannot be undone.",
                        file.name
                    ),
                )],
                Some(button(
                    "theme-confirm-remove",
                    "Remove",
                    send(Event::Confirm(self.nonce)),
                )),
                246.,
            ),
            Page::Detail { file, builtin, .. } => {
                let mut fields = vec![
                    label("theme-detail-name", file.name.clone()).height(32),
                    button("theme-duplicate", "Duplicate", send(Event::Duplicate)).height(34),
                ];
                if !*builtin && !file.managed {
                    fields.push(button("theme-edit", "Edit", send(Event::Edit)).height(34));
                    fields.push(button("theme-remove", "Remove…", send(Event::Remove)).height(34));
                }
                ("Manage theme", fields, None, 346.)
            }
            Page::Draft(draft) => (
                if draft.original.is_some() {
                    "Edit theme"
                } else {
                    "Add theme"
                },
                draft.fields(),
                Some(button(
                    "theme-editor-save",
                    "Save theme",
                    send(Event::Save(self.nonce)),
                )),
                if draft.advanced { 756. } else { 504. },
            ),
        };
        if let Some(message) = &self.error {
            content.insert(0, note("theme-editor-error", message));
        }
        let width = (bounds.width - 32.).clamp(0., 560.);
        let height = (bounds.height - 44.).clamp(0., preferred);
        let cancel = send(Event::Back);
        let mut footer = vec![button(CANCEL, "Cancel", cancel.clone())];
        footer.extend(submit);
        let body = column([
            heading("theme-editor-title", title).height(32),
            column(content)
                .gap(10)
                .scroll_y_fit("theme-editor-scroll")
                .scroll_label(title),
            row(footer).gap(8).height(36),
        ])
        .padding(20)
        .gap(14)
        .background(appearance::floating())
        .corner_radius(16);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body,
            dismiss: cancel,
        }
    }
}
