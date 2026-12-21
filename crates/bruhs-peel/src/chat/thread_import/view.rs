use super::*;
use peel::{
    button, column, document, heading, input, label, list_box, row, spacer, ControlStyle, Dialog,
    Item, Rect,
};

impl Form {
    pub(super) fn results(&self) -> Rows {
        Rows::new(self.visible.iter().enumerate().map(|(index, &n)| {
            let c = &self.candidates[n];
            Item::new(
                self.first + index as u64,
                if c.title.is_empty() {
                    "Untitled conversation"
                } else {
                    &c.title
                },
            )
            .detail(c.cwd.as_deref().unwrap_or_else(|| c.source.label()))
        }))
        .expect("unique result IDs")
    }
}

impl Picker {
    pub(crate) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let form = self.form.as_ref()?;
        let width = (bounds.width - 24.).clamp(0., 700.);
        let height = (bounds.height - 24.).clamp(0., 560.);
        let theme = appearance::theme();
        let mut body = vec![heading("thread-import-title", "Import thread").height(30)];
        let cancel = button("thread-import-cancel", "Cancel", edit(Edit::Cancel)).width(78);
        let hint = |text: String| {
            label("thread-import-status", text)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(44)
        };
        if let Some(review) = &form.review {
            let text = match &review.project {
                Some(path) => format!(
                    "Resume this {} session in {path}.",
                    review.thread.candidate.source.label()
                ),
                None => {
                    "Add a new chat. Its first message will include the transcript shown below."
                        .into()
                }
            };
            let mut preview = peel::TextBuffer::default();
            for line in review.preview.lines() {
                if let Some(title) = line.strip_prefix("# ") {
                    preview.push_styled(title, theme.heading);
                } else if let Some(speaker) = line.strip_prefix("## ") {
                    preview.push_styled(speaker, theme.heading);
                } else if let Some(source) = line
                    .strip_prefix("_Conversation from ")
                    .and_then(|line| line.strip_suffix("._"))
                {
                    preview.push_styled(source, theme.secondary);
                } else {
                    preview.push_styled(line, theme.body);
                }
                preview.push("\n");
            }
            body.push(hint(text));
            body.push(document(
                "thread-import-preview",
                "Review conversation",
                preview.snapshot(),
            ));
            body.push(
                row([
                    button("thread-import-back", "Back", edit(Edit::Back)).width(76),
                    spacer(),
                    cancel,
                    button(
                        "thread-import-save",
                        "Import",
                        edit(Edit::Import(review.id)),
                    )
                    .width(90)
                    .background(theme.selection)
                    .corner_radius(8),
                ])
                .gap(8)
                .height(34),
            );
        } else {
            let sources = [
                ("thread-import-claude", Some(ImportSource::ClaudeCode)),
                ("thread-import-codex", Some(ImportSource::Codex)),
                ("thread-import-cursor", Some(ImportSource::Cursor)),
                ("thread-import-exports", None),
            ];
            for group in sources.chunks(if width < 480. { 2 } else { 4 }) {
                body.push(
                    row(group.iter().map(|&(key, source)| {
                        let selected = form.source == source;
                        let tab = button(
                            key,
                            source.map_or("Export files", |s| s.label()),
                            edit(Edit::Source(source)),
                        )
                        .radio_group("thread-import-tab", selected);
                        if selected {
                            tab.background(theme.selection).corner_radius(8)
                        } else {
                            tab
                        }
                    }))
                    .gap(4)
                    .height(32),
                );
            }
            if form.source.is_none() {
                body.push(
                    row([
                        button(
                            "thread-import-files",
                            "Choose files…",
                            edit(Edit::Pick(false)),
                        )
                        .enabled(!form.loading),
                        button(
                            "thread-import-folder",
                            "Choose folder…",
                            edit(Edit::Pick(true)),
                        )
                        .enabled(!form.loading),
                    ])
                    .gap(8)
                    .height(34),
                );
            }
            body.push(
                input(QUERY, "Search conversations", &form.query, |text| {
                    edit(Edit::Query(text))
                })
                .enabled(form.source.is_some() || !form.loading)
                .navigates(LIST)
                .on_cancel(edit(Edit::Cancel))
                .height(34),
            );
            body.push(hint(if !form.notice.is_empty() {
                form.notice.clone()
            } else if form.source.is_none() && form.batch.is_none() {
                "Choose an export from ChatGPT, Claude.ai or Grok.".into()
            } else if form.visible.is_empty() {
                "No new conversations found.".into()
            } else {
                "Choose a thread to review before importing.".into()
            }));
            if let Some(memory) = form.memory.front().filter(|_| !form.loading) {
                use bruhs_models::imports::{memory_found_line, USE_AS_MEMORY};
                let mut controls = vec![label(
                    "thread-import-memory-found",
                    memory_found_line(memory.source),
                )];
                if form.memory.len() > 1 {
                    controls.push(
                        button("thread-import-memory-next", "Next", edit(Edit::NextMemory))
                            .width(60),
                    );
                }
                controls.push(
                    button(
                        "thread-import-memory",
                        USE_AS_MEMORY,
                        edit(Edit::Memory(form.first)),
                    )
                    .width(230),
                );
                body.push(row(controls).gap(6).height(34).center_items());
            }
            if !form.rows.items().is_empty() && !form.loading {
                body.push(
                    list_box(LIST, "Conversations", form.rows.clone(), |id| {
                        edit(Edit::Review(id))
                    })
                    .initial_selection(form.first)
                    .wrap_navigation(),
                );
            } else {
                body.push(spacer());
            }
            let mut controls = vec![spacer()];
            if form.source.is_some() {
                controls.push(
                    button("thread-import-refresh", "Refresh", edit(Edit::Refresh))
                        .enabled(!form.loading)
                        .width(82),
                );
            }
            controls.push(cancel);
            body.push(row(controls).gap(8).height(34));
        }
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .gap(8)
                .padding(18)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        })
    }
}
