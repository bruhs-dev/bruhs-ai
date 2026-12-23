use super::super::Form as EditorForm;
use super::*;
use bruhs_models::logic::knowledge_library::document_copy;
use peel::Rgb;

#[derive(Clone, Copy)]
pub(crate) enum Tool {
    Delete,
    Links,
    Citations,
    Files,
    History,
}

impl Tool {
    pub(in crate::dock::library::editor) fn command(self) -> Command {
        match self {
            Self::Delete => Command::Delete,
            Self::Links => Command::ShowLinks,
            Self::Citations => Command::ShowCitations,
            Self::Files => Command::ShowFiles,
            Self::History => Command::ShowHistory,
        }
    }
}

impl Library {
    pub(crate) fn preview_body(&self) -> Option<(Key, u64)> {
        let editor = self.editor.as_ref().filter(|editor| editor.inline())?;
        match &editor.form {
            EditorForm::Note(form) if form.previewing() => Some((BODY, form.editor_id)),
            _ => None,
        }
    }
}

impl Sidebar {
    pub(in crate::dock::library) fn note_page(
        &self,
        bounds: Rect,
        with_sidebar: bool,
        compact: bool,
    ) -> Option<View<Action>> {
        let library = &self.dock.library;
        let editor = library.editor.as_ref().filter(|e| e.inline())?;
        let EditorForm::Note(form) = &editor.form else {
            return None;
        };
        let original = form.original.as_ref()?;
        let theme = appearance::theme();
        let locked = library.inline_locked();
        let wide = bounds.width >= 1280.;
        let browser = library
            .knowledge
            .detail_browser(wide && !locked, with_sidebar);
        let width = bounds.width
            - if with_sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            }
            - if wide { 320. } else { 0. };
        let narrow = width < 540.;
        let short = bounds.height < 540.;
        let side_tools = width >= 830. && bounds.height >= 620.;
        let horizontal = if narrow || short { 8 } else { 20 };
        let vertical = if short { 4 } else { 10 };
        let files = library.storage.is_some();
        let action = |tool| command(Command::DocumentTool(form.editor_id, tool));
        let mut actions = vec![
            button(
                "knowledge-back",
                "← Knowledge",
                command(Command::Cancel(form.editor_id)),
            )
            .accessibility("Back to Knowledge")
            .width(108),
            spacer(),
        ];
        let ask = button("knowledge-ask", "Ask agent", edit(Edit::Ask))
            .enabled(!locked && self.can_append_workspace_prompt());
        let delete = button("knowledge-delete", "Delete", action(Tool::Delete))
            .enabled(!locked && (files || original.attachments.is_empty()));
        let palette = appearance::prose().palette;
        let save = button(
            "knowledge-save",
            "Save",
            command(Command::Save(form.editor_id)),
        )
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(palette.surface[0])),
                ..appearance::small_action()
            },
            centered: true,
            ..Default::default()
        })
        .background(Rgb::from_hex(palette.accent[4]))
        .corner_radius(7)
        .enabled(form.dirty())
        .width(56);
        let links = button("knowledge-links", "Links", action(Tool::Links)).enabled(!locked);
        let mut tools = vec![
            if narrow { links.width(54) } else { links },
            button("knowledge-citations", "Citations", action(Tool::Citations)).enabled(!locked),
            library
                .knowledge
                .backlinks(Kind::Documents)
                .width(if side_tools { 256 } else { 88 })
                .enabled(!locked),
            button("knowledge-history", "History", action(Tool::History))
                .enabled(!locked && !original.versions.is_empty()),
        ];
        if width < 380. {
            tools = tools
                .into_iter()
                .map(|tool| {
                    tool.control_style(ControlStyle {
                        text: TextStyle {
                            size: 11,
                            ..appearance::small_action()
                        },
                        centered: true,
                        ..Default::default()
                    })
                })
                .collect();
        }
        let mut extra = Vec::new();
        if narrow {
            extra.extend([ask, delete]);
        } else {
            actions.extend([ask.width(94), delete.width(70)]);
        }
        if files {
            let files = button("knowledge-files", "Files", action(Tool::Files)).enabled(!locked);
            if narrow {
                extra.push(files);
            } else {
                tools.push(files);
            }
        }
        actions.extend([form.toggle(), save]);
        let rule = spacer()
            .height(1)
            .background(appearance::card_ring(theme.window));
        let mut page = vec![
            row(actions)
                .gap(6)
                .center_items()
                .height(34 + 2 * vertical)
                .padding_xy(horizontal, vertical),
            rule,
        ];
        let mut fields = vec![form.title(), form.body(narrow || short, true), form.tags()];
        let saving = matches!(editor.stage, super::super::Stage::Saving(_));
        let status = if saving {
            document_copy::SAVING
        } else if editor.error.is_some() {
            "Not saved. Your changes are kept."
        } else if form.dirty() {
            document_copy::UNSAVED
        } else {
            document_copy::SAVED
        };
        fields.push(
            label("knowledge-save-line", status)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .height(18),
        );
        if let Some(message) = editor.error.filter(|_| !saving) {
            fields.push(
                label("knowledge-edit-error", message)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(appearance::danger_text()),
                            ..theme.body
                        },
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(if narrow { 38 } else { 24 }),
            );
        }
        let fields = column(fields).gap(if short { 5 } else { 10 });
        let connection = original.links.first().map(|link| {
            label("knowledge-first-link", &link.label)
                .accessibility(format!("Linked record {}", link.label))
                .control_style(ControlStyle {
                    truncate_tail: true,
                    text: theme.body,
                    ..Default::default()
                })
                .height(24)
        });
        let panel = if side_tools {
            let mut cards = vec![
                label("knowledge-tools-title", "Connections").height(22),
                tools.remove(0).height(32),
            ];
            cards.extend(connection);
            cards.extend(tools.into_iter().map(|tool| tool.height(34)));
            cards.push(spacer());
            row([
                fields,
                column(cards)
                    .gap(10)
                    .width(280)
                    .padding(12)
                    .background(theme.surface)
                    .corner_radius(8),
            ])
            .gap(18)
        } else {
            let mut panels = vec![fields];
            if !short {
                panels.extend(connection);
            }
            panels.push(row(tools).gap(4).height(32));
            if !extra.is_empty() {
                panels.push(row(extra).gap(4).height(32));
            }
            column(panels).gap(if short { 4 } else { 10 })
        };
        page.push(panel.padding_xy(horizontal, if short { 4 } else { 18 }));
        let detail = column(page).gap(0).background(theme.window);
        if !locked {
            let content = if let Some(browser) = browser {
                row([browser, detail]).gap(0)
            } else {
                detail
            };
            return Some(self.knowledge_home(
                compact,
                with_sidebar,
                width,
                bounds.height,
                Some(content),
            ));
        }
        let side = with_sidebar.then(|| {
            column([
                heading("knowledge-pending", "Unsaved changes").height(32),
                label(
                    "knowledge-guidance",
                    "Save the document or go back to discard your changes.",
                )
                .control_style(ControlStyle {
                    wrap_label: true,
                    text: theme.secondary,
                    ..Default::default()
                })
                .height(80),
                spacer(),
            ])
            .padding_xy(18, 48)
            .background(appearance::sidebar())
            .width(bruhs_ui::tokens::SIDEBAR_WIDTH)
        });
        let prior = wide.then(|| {
            column([
                label("knowledge-original-title", &original.title)
                    .control_style(ControlStyle {
                        text: theme.heading,
                        truncate_tail: true,
                        ..Default::default()
                    })
                    .height(32),
                spacer(),
            ])
            .padding_xy(16, 24)
            .width(320)
        });
        let content = column([
            appearance::page_title("library-title", "Knowledge")
                .height(44)
                .padding_xy(16, 12),
            row(prior.into_iter().chain([detail])).gap(0),
        ])
        .gap(0);
        Some(row(side.into_iter().chain([content])).gap(0))
    }
}
