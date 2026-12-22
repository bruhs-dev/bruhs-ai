use super::super::Form as EditorForm;
use super::*;
use peel::{Rgb, TextStyle};

impl Library {
    pub(in crate::dock::library) fn sync_clip(&mut self, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") || !self.writable || self.editing() {
            return;
        }
        if !matches!(self.status, Status::Ready) {
            self.editor = None;
            return;
        }
        let Some(id) = self.knowledge.source_id() else {
            self.editor = None;
            return;
        };
        if self.editor.as_ref().is_some_and(
            |editor| matches!(&editor.form, EditorForm::Clip(form) if form.record_id == id),
        ) {
            return;
        }
        self.editor = Editor::open(Command::Edit, self, cx);
    }

    pub(crate) fn clip_locked(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::inline) && self.editing()
    }

    #[cfg(target_os = "macos")]
    pub(in crate::dock) fn clip_escape(&self) -> Option<Action> {
        self.editor
            .as_ref()
            .filter(|editor| editor.inline() && matches!(editor.stage, Stage::Editing))
            .map(|_| command(Command::Cancel(self.editor_id)))
    }
}

impl Sidebar {
    pub(in crate::dock::library) fn clip_page(
        &self,
        bounds: Rect,
        with_sidebar: bool,
        compact: bool,
    ) -> Option<View<Action>> {
        let library = &self.dock.library;
        let editor = library.editor.as_ref().filter(|e| e.inline())?;
        let EditorForm::Clip(form) = &editor.form else {
            return None;
        };
        let locked = library.clip_locked();
        let wide = bounds.width >= 1280.;
        let browser = library
            .knowledge
            .source_browser(wide && !locked, with_sidebar);
        let width = bounds.width
            - if wide { 320. } else { 0. }
            - if with_sidebar {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        let theme = appearance::theme();
        let narrow = width < 610.;
        let short = bounds.height < 500.;
        let back = button(
            "knowledge-back",
            "← Knowledge",
            command(Command::Cancel(form.editor_id)),
        )
        .control_style(ControlStyle {
            text: appearance::small_action(),
            leading: true,
            ..Default::default()
        })
        .accessibility("Back to Knowledge")
        .width(120);
        let ask = button("knowledge-ask", "Ask agent", edit(Edit::Ask))
            .enabled(!locked && self.can_append_workspace_prompt());
        let original = library
            .knowledge
            .original()
            .filter(|_| self.panel.service.is_some())
            .map(|url| {
                button(
                    "knowledge-original",
                    "Open original",
                    edit(Edit::VisitOriginal(url)),
                )
            });
        let delete = button(
            "knowledge-delete",
            "Delete",
            command(Command::DeleteSource(form.editor_id)),
        )
        .enabled(!locked);
        let palette = appearance::prose().palette;
        let save = button(
            "knowledge-save",
            "Save source",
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
        .width(116);
        let cited = library.knowledge.cited_by().enabled(!locked);
        let title = row([
            if locked {
                spacer().width(32)
            } else {
                self.dock_back(compact)
            },
            spacer(),
            button("library-reload", "Refresh", edit(Edit::Reload))
                .enabled(!locked)
                .width(76),
            button("library-chat", "Chat", action(Event::Chat))
                .enabled(!locked)
                .width(52),
        ])
        .gap(6)
        .padding_xy(10, 4)
        .center_items()
        .height(if short { 38 } else { 44 });
        let rule = || {
            spacer()
                .height(1)
                .background(appearance::card_ring(theme.window))
        };
        let mut page = Vec::new();
        if browser.is_none() {
            page.extend([title, rule()]);
            if !with_sidebar {
                page.extend(self.compact_knowledge_navigation());
            }
        }
        let actions = if narrow {
            page.push(row([back, spacer(), save]).padding_xy(10, 3).height(38));
            let mut buttons = vec![cited, ask];
            if let Some(link) = original {
                buttons.push(link);
            }
            buttons.push(delete);
            if width < 424. {
                let bottom = buttons.split_off(2);
                page.push(row(buttons).gap(4).height(34).padding_xy(10, 1));
                row(bottom).gap(4).height(36).padding_xy(10, 2)
            } else {
                row(buttons).gap(4).height(38).padding_xy(10, 3)
            }
        } else {
            let mut buttons = vec![back, spacer(), cited, ask.width(88)];
            if let Some(link) = original {
                buttons.push(link.width(122));
            }
            buttons.extend([delete.width(68), save]);
            let pad = if short { 4 } else { 10 };
            row(buttons)
                .gap(6)
                .height(32 + 2 * pad)
                .padding_xy(if width > 700. { 24 } else { 8 }, pad)
        };
        page.extend([actions, rule()]);
        for (key, text) in [
            ("knowledge-edit-error", editor.error),
            ("knowledge-open-error", library.knowledge.link_error()),
        ] {
            if let Some(message) = text {
                page.push(
                    label(key, message)
                        .control_style(ControlStyle {
                            wrap_label: true,
                            ..Default::default()
                        })
                        .height(if width < 400. { 40 } else { 26 }),
                );
            }
        }
        let panel = form.page(width, short);
        page.push(if width > 760. {
            row([spacer(), panel.width(760), spacer()]).gap(0)
        } else {
            panel
        });
        let detail = column(page).gap(0).background(theme.window);
        if let Some(browser) = browser {
            return Some(self.knowledge_home(
                compact,
                with_sidebar,
                width,
                bounds.height,
                Some(row([browser, detail]).gap(0)),
            ));
        }
        let side = with_sidebar.then(|| {
            if locked {
                column([
                    heading("clip-unsaved", "Unsaved changes").height(32),
                    label(
                        "clip-guidance",
                        "Save the source or go back to discard your changes.",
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
            } else {
                self.sidebar(false)
            }
        });
        let browser = (wide && locked).then(|| {
            let title = form
                .original
                .as_ref()
                .map_or("", |source| source.title.as_str());
            column([
                label("clip-original-title", "Editing source")
                    .control_style(ControlStyle {
                        text: theme.secondary,
                        ..Default::default()
                    })
                    .height(24),
                label("clip-original", title)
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
            .background(theme.window)
        });
        Some(row(side.into_iter().chain(browser).chain([detail])).gap(0))
    }
}

impl Form {
    fn page(&self, width: f64, short: bool) -> View<Action> {
        let theme = appearance::theme();
        let stack = width < 440.;
        let draft = &self.draft;
        let caption = |key, name: &'static str| {
            label(key, name)
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: appearance::neon(),
                        size: 11,
                        ..theme.secondary
                    },
                    ..Default::default()
                })
                .height(18)
        };
        let line = |key, title, control: View<Action>| {
            let mut style = appearance::field_style(false, Some(theme.surface));
            style.accessibility_label = match key {
                "clip-published-label" => Some("Publication date".into()),
                "clip-tags-label" => Some("Source tags, comma separated".into()),
                _ => None,
            };
            column([caption(key, title), control.control_style(style).height(32)])
                .gap(8)
                .height(58)
        };
        let mut fields = vec![
            line(
                "clip-title-label",
                "Title",
                input(FIRST, "Source title, required", &draft.title, |s| {
                    field(Field::Title(s))
                }),
            ),
            line(
                "clip-url-label",
                "Source URL",
                input(URL, "Source URL, required", &draft.url, |s| {
                    field(Field::Url(s))
                }),
            ),
        ];
        for pair in [
            [
                line(
                    "clip-source-label",
                    "Publication",
                    input(SOURCE, "Publication", &draft.source, |s| {
                        field(Field::Source(s))
                    }),
                ),
                line(
                    "clip-author-label",
                    "Author",
                    input(AUTHOR, "Author", &draft.author, |s| field(Field::Author(s))),
                ),
            ],
            [
                line(
                    "clip-published-label",
                    "Published",
                    input(PUBLISHED, "YYYY-MM-DD", &draft.published, |s| {
                        field(Field::Published(s))
                    }),
                ),
                line(
                    "clip-tags-label",
                    "Tags",
                    input(TAGS, "research, product", &draft.tags, |s| {
                        field(Field::Tags(s))
                    }),
                ),
            ],
        ] {
            if stack {
                fields.extend(pair)
            } else {
                fields.push(row(pair).gap(12).height(58))
            }
        }
        fields.push(caption("clip-excerpt-label", "Excerpt or note"));
        fields.push(
            peel::editor(
                EXCERPT,
                "Source excerpt",
                self.editor_id,
                &draft.excerpt,
                |s| field(Field::Excerpt(s)),
            )
            .control_style(ControlStyle {
                tab_moves_focus: true,
                ..appearance::field_style(true, Some(theme.surface))
            }),
        );
        let padding = if stack || short { 10 } else { 20 };
        let panel = column(fields)
            .gap(12)
            .padding(16)
            .background(theme.surface)
            .corner_radius(8);
        let ring = column([panel])
            .padding(1)
            .background(appearance::card_ring(theme.surface))
            .corner_radius(9);
        let minimum = if stack { 612 } else { 478 };
        column([ring])
            .padding(padding)
            .scroll_y("clip-page-scroll", minimum + 2 * padding)
            .scroll_label("Saved source")
    }
}
