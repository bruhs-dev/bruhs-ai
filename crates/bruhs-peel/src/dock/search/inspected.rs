use super::*;
use bruhs_models::{RecordDetail, SchedulingLink, SearchDocument};
use std::path::{Path, PathBuf};

pub(super) struct Selected {
    doc: Arc<SearchDocument>,
    from_search: bool,
    source: Option<PathBuf>,
    label: String,
    text: TextSnapshot,
}

fn schedule(link: &SchedulingLink) -> RecordDetail {
    RecordDetail {
        title: link.title.clone(),
        kind: "Scheduling link",
        fields: vec![
            ("Booking route", format!("#/book/{}", link.slug)),
            ("Duration", format!("{} minutes", link.duration_minutes)),
            (
                "Buffer before",
                format!("{} minutes", link.buffer_before_minutes),
            ),
            (
                "Buffer after",
                format!("{} minutes", link.buffer_after_minutes),
            ),
            (
                "Minimum notice",
                format!("{} hours", link.minimum_notice_hours),
            ),
            (
                "Booking window",
                format!("{} days", link.booking_window_days),
            ),
            (
                "Status",
                if link.enabled { "Enabled" } else { "Disabled" }.into(),
            ),
        ],
    }
}

impl Selected {
    fn display(&mut self, data: Option<RecordDetail>) {
        let mut text = TextBuffer::default();
        if let Some(data) = data {
            self.label = format!("{}: {}", data.kind, data.title);
            let theme = appearance::theme();
            text.push_styled(data.kind, theme.secondary);
            text.push("\n");
            text.push_styled(&data.title, theme.heading);
            for (label, value) in data.fields {
                text.push("\n\n");
                text.push_styled(label, theme.secondary);
                text.push("\n");
                text.push(&value);
            }
            text.push("\n\n");
            text.push_styled(&format!("Record ID: {}", self.doc.id), theme.secondary);
        } else {
            self.label = "Record unavailable".into();
            text.push("This record is unavailable. Search again or return to the overview.");
        }
        self.text = text.snapshot().start_at_top(true);
    }
}

impl Search {
    pub(in crate::dock) fn inspecting(&self) -> bool {
        self.selected.is_some()
    }

    pub(in crate::dock) fn resolve_life(&mut self, path: &Path, life: &mut life::Life) {
        let Some(item) = self.selected.as_mut().filter(|s| s.source.is_some()) else {
            return;
        };
        let detail = if item.source.as_deref() == Some(path) {
            life.search_detail(&item.doc)
        } else {
            None
        };
        if detail.is_none() {
            life.reject_search_record();
        }
        item.display(detail);
    }

    pub(in crate::dock) fn record_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let item = self.selected.as_ref()?;
        let width = (bounds.width - 24.).clamp(0., 536.);
        let height = (bounds.height - 24.).clamp(0., 528.);
        let theme = appearance::theme();
        let close = edit(Edit::CloseRecord { overview: false });
        let mut actions = Vec::new();
        if item.from_search {
            actions.push(
                button("search-return", "Back to search", close.clone())
                    .accessibility("Back to search"),
            );
        }
        actions.push(
            button(
                "record-overview",
                "Back to overview",
                edit(Edit::CloseRecord { overview: true }),
            )
            .accessibility("Back to overview")
            .background(theme.selection)
            .corner_radius(7),
        );
        let buttons = if item.from_search && width < 330. {
            column(actions).gap(4).height(68)
        } else {
            row(actions).gap(8).height(34)
        };
        let label = match item.doc.kind {
            Kind::SchedulingLink => "Calendar",
            Kind::Finance => "Finance",
            _ => "Health",
        };
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column([
                heading("record-section", label).height(26),
                peel::document("search-detail", item.label.clone(), item.text.clone()),
                buttons,
            ])
            .padding(16)
            .gap(12)
            .background(theme.surface)
            .corner_radius(12),
            dismiss: close,
        })
    }
}

impl Sidebar {
    pub(super) fn inspect_record(
        &mut self,
        doc: Arc<SearchDocument>,
        pool: &Pool,
        from_search: bool,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        let mut loading = TextBuffer::default();
        loading.push("Reading Life…");
        let mut item = Selected {
            doc,
            from_search,
            source: None,
            label: "Reading Life".into(),
            text: loading.snapshot(),
        };
        if item.doc.kind == Kind::SchedulingLink {
            let mut links = self
                .dock
                .agenda
                .preferences
                .links
                .iter()
                .filter(|l| l.id == item.doc.id);
            let record = links
                .next()
                .filter(|l| l.title == item.doc.title && links.next().is_none())
                .map(schedule);
            item.display(record);
            self.dock.search.selected = Some(item);
            self.show_agenda(false, false, cx);
        } else {
            if self.dock.library.source.as_deref() != Some(pool.source()) {
                return Err("This workspace changed. Search again to open the record.".into());
            }
            self.open_life_search(pool.source(), cx)?;
            item.source = Some(pool.source().to_owned());
            self.dock.search.selected = Some(item);
        }
        cx.focus(if from_search {
            "search-return"
        } else {
            "record-overview"
        });
        Ok(())
    }

    pub(super) fn close_record(&mut self, overview: bool, cx: &mut Context<Action>) {
        let search = &mut self.dock.search;
        let Some(item) = search.selected.take() else {
            return;
        };
        if item.from_search && !overview {
            self.dock.page = Page::Search;
            if let Some(index) = search.visible().position(|hit| {
                hit.document.kind == item.doc.kind && hit.document.id == item.doc.id
            }) {
                cx.select(LIST, search.first + index as u64);
            }
            cx.focus(QUERY);
        } else {
            search.leave(cx);
            if self.dock.page == Page::Life {
                cx.focus_first_available(vec!["life-refresh", "life-chat"]);
            } else {
                cx.focus("agenda-new");
            }
        }
    }
}
