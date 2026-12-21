use super::*;

pub(super) fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(44)
}

fn swatch(role: Role, title: &str, key: Key, value: &str) -> View<Action> {
    let base = appearance::prose().palette.surface[1];
    let fill = bruhs_models::css_color::parse(value).map_or(base, |color| {
        theme::color::composite(color.to_rgba8(), base)
    });
    let fill = Rgb::from_hex(fill);
    button(picker::trigger(key), "", send(Event::Swatch(role, key)))
        .width(28)
        .height(28)
        .background(fill)
        .corner_radius(14)
        .control_style(ControlStyle {
            radius: 14,
            border: Some(
                appearance::theme()
                    .body
                    .foreground
                    .unwrap_or(appearance::card_ring(fill)),
            ),
            accessibility_label: Some(format!(
                "Choose {title} color, {}",
                if value.is_empty() { "default" } else { value }
            )),
            ..Default::default()
        })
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
            swatch(role, title, key, value),
            label(
                match key {
                    "theme-role-canvas" => "theme-background-title",
                    "theme-role-accent-fill" => "theme-accent-title",
                    _ => "theme-role-title",
                },
                title.to_owned(),
            )
            .control_style(ControlStyle {
                wrap_label: true,
                text: appearance::theme().body,
                ..Default::default()
            }),
            input(key, title, value, callback)
                .select_on_focus()
                .width(130)
                .height(34),
        ])
        .gap(10)
        .height(36)
        .center_items()
    }

    fn fields(&self, width: f64, id: u64) -> Vec<View<Action>> {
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
            cards::preview(width),
            label("theme-name-title", "Name").height(22),
            input(NAME, "Theme name", &self.file.name, |name| {
                send(Event::Name(name))
            })
            .select_on_focus()
            .height(36),
            row([
                label("theme-variant-title", "Variant"),
                mode("theme-edit-light", "Light", Mode::Light).width(84),
                mode("theme-edit-dark", "Dark", Mode::Dark).width(84),
            ])
            .gap(6)
            .height(36),
            row([
                label("theme-colors-title", "Colors"),
                label("theme-advanced-title", "Advanced").width(78),
                appearance::controls().switch(
                    "theme-editor-advanced",
                    "Advanced colors",
                    (self.advanced, true),
                    send(Event::Advanced),
                    appearance::floating(),
                    appearance::theme().surface,
                ),
            ])
            .gap(6)
            .center_items()
            .height(36),
        ];
        if !self.advanced {
            fields.extend([
                self.field(Role::Canvas, "Background", "theme-role-canvas", |s| {
                    send(Event::Color(Some(Role::Canvas), s))
                }),
                self.field(Role::AccentFill, "Accent", "theme-role-accent-fill", |s| {
                    send(Event::Color(Some(Role::AccentFill), s))
                }),
            ]);
        } else {
            let mut search = input(FILTER, "Filter colors", &self.filter, |query| {
                send(Event::Filter(query))
            })
            .height(34);
            let rows = Rows::new(self.roles().map(|(id, role)| {
                let value = self
                    .file
                    .modes
                    .get(&self.mode)
                    .and_then(|colors| colors.get(&role))
                    .map_or("Inherited", String::as_str);
                let row = Item::new(id, format!("{}  ·  {}", role.group().label(), role.label()))
                    .detail(value);
                let Ok(color) = bruhs_models::css_color::parse(value) else {
                    return row;
                };
                let base = appearance::prose().palette.surface[1];
                let color = Rgb::from_hex(theme::color::composite(color.to_rgba8(), base));
                let fill = peel::MarkDot {
                    x: 512,
                    y: 512,
                    radius: 448,
                    stroke: 0,
                    color,
                };
                let border = peel::MarkDot {
                    stroke: 48,
                    color: appearance::card_ring(color),
                    ..fill
                };
                let mark = peel::RowMark::new(String::new(), TextStyle::default(), 0)
                    .with_dots(16, [fill, border].into());
                row.detail_mark(std::sync::Arc::new(mark), None)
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
                        .height(if self.role.is_some() { 144 } else { 200 }),
                );
            }
            if let Some(role) = self.role {
                fields.push(self.field(role, role.label(), "theme-role-value", |s| {
                    send(Event::Color(None, s))
                }));
            }
        }
        self.stylesheet(id, &mut fields);
        fields
    }
}

impl Editor {
    pub(in crate::dock::settings) fn dialog(
        &self,
        bounds: Rect,
        choices: &Choices,
    ) -> Dialog<Action> {
        let width = (bounds.width - 32.).clamp(0., 496.);
        if let Page::Draft(draft) = &self.page {
            if let Some(import) = &draft.import {
                return import.dialog(bounds);
            }
            if let Some(picker) = &draft.picker {
                return picker.dialog(bounds);
            }
        }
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
                            "Choose a theme to duplicate, edit, export or remove.",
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
                }
                if !*builtin {
                    fields.push(
                        button(
                            "theme-export",
                            if self.export.busy() {
                                "Exporting…"
                            } else {
                                "Export…"
                            },
                            send(Event::Export(export::Export::Start(self.nonce))),
                        )
                        .enabled(!self.export.busy())
                        .height(34)
                        .control_style(ControlStyle {
                            accessibility_label: Some(format!("Export {}", file.name)),
                            ..Default::default()
                        }),
                    );
                }
                if !*builtin && !file.managed {
                    fields.push(button("theme-remove", "Remove…", send(Event::Remove)).height(34));
                }
                if self.export == export::Progress::Saved {
                    fields.push(note("theme-exported", "Theme exported."));
                }
                (
                    "Manage theme",
                    fields,
                    None,
                    if self.error.is_some() || self.export == export::Progress::Saved {
                        420.
                    } else {
                        360.
                    },
                )
            }
            Page::Draft(draft) => (
                if draft.original.is_some() {
                    "Edit theme"
                } else {
                    "Create theme"
                },
                draft.fields(width - 40., self.nonce),
                Some(
                    appearance::controls()
                        .button(
                            "theme-editor-save",
                            if draft.original.is_some() {
                                "Save"
                            } else {
                                "Create and apply"
                            },
                            send(Event::Save(self.nonce)),
                            bruhs_ui::controls::ButtonStyle::Primary,
                            appearance::floating(),
                        )
                        .enabled(!draft.file.name.trim().is_empty()),
                ),
                if draft.advanced || draft.css_open {
                    880.
                } else if width < 396. {
                    648.
                } else {
                    596.
                },
            ),
        };
        if let Some(message) = &self.error {
            content.insert(0, note("theme-editor-error", message));
        }
        let height = (bounds.height - 44.).clamp(0., preferred);
        let cancel = send(Event::Back);
        let mut footer = Vec::new();
        if matches!(&self.page, Page::Draft(draft) if draft.original.is_none()) {
            footer.push(
                button(
                    "settings-import-theme",
                    "Import…",
                    send(Event::Import(import::Edit::Open)),
                )
                .width(94),
            );
            if width > 440. {
                footer.push(spacer().width(80));
            }
            footer.push(button(CANCEL, "Cancel", cancel.clone()).width(90));
        } else {
            footer.push(button(CANCEL, "Cancel", cancel.clone()));
        }
        footer.extend(submit);
        let body = column([
            row([heading("theme-editor-title", title)])
                .padding_xy(12, 0)
                .height(32),
            column(content)
                .padding_xy(12, 0)
                .gap(10)
                .scroll_y_fit("theme-editor-scroll")
                .scroll_label(title),
            row(footer).padding_xy(12, 0).gap(8).height(36),
        ])
        .padding_xy(8, 20)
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
