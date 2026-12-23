use super::*;
use bruhs_models::search_copy;
use peel::{document, input};

impl Filter {
    fn info(self) -> (Key, &'static str, &'static str) {
        match self {
            Self::All => ("search-filter-all", "All apps", icons::SEARCH),
            Self::Chat => ("search-filter-chat", "Chat", icons::MESSAGE_SQUARE),
            Self::Inbox => ("search-filter-inbox", "Inbox", icons::INBOX),
            Self::Tasks => ("search-filter-tasks", "Tasks", icons::LIST_CHECKS),
            Self::Calendar => ("search-filter-calendar", "Calendar", icons::CALENDAR),
            Self::Meetings => ("search-filter-meetings", "Meetings", icons::MIC),
            Self::Knowledge => ("search-filter-knowledge", "Knowledge", icons::BOOK_OPEN),
            Self::People => ("search-filter-people", "People", icons::USERS),
            Self::Life => ("search-filter-life", "Life", icons::ACTIVITY),
        }
    }
}

impl Search {
    pub(super) fn results(&self) -> Rows {
        Rows::new(self.visible().enumerate().map(|(n, hit)| {
            let doc = &hit.document;
            let context = if doc.subtitle.is_empty() {
                Filter::of(doc.kind).info().1
            } else {
                doc.subtitle.as_str()
            };
            let preview = if doc.kind == Kind::Thread {
                String::new()
            } else {
                let mut chars = doc.body.trim().chars();
                let mut text = chars
                    .by_ref()
                    .take(120)
                    .map(|ch| if ch.is_whitespace() { ' ' } else { ch })
                    .collect::<String>();
                if chars.next().is_some() {
                    text.push('…');
                }
                text
            };
            let detail = if preview.is_empty() {
                context.to_owned()
            } else {
                format!("{context}  ·  {preview}")
            };
            Item::new(self.first + n as u64, doc.title.as_str())
                .detail(detail)
                .trailing(doc.kind.label())
        }))
        .expect("sequential search results")
        .with_cells(58, |item, theme| {
            let title =
                label("search-result-title", item.label.as_ref()).control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                });
            let kind = label(
                "search-result-kind",
                item.trailing.as_deref().unwrap_or_default(),
            )
            .control_style(ControlStyle {
                text: theme.secondary,
                trailing: true,
                ..Default::default()
            })
            .width(104);
            let detail = label(
                "search-result-context",
                item.detail.as_deref().unwrap_or_default(),
            )
            .control_style(ControlStyle {
                text: theme.secondary,
                ..Default::default()
            });
            column([
                row([title, kind]).gap(8).center_items().height(20),
                detail.height(18),
            ])
            .gap(4)
            .padding_xy(12, 8)
        })
    }

    fn filter(&self, filter: Filter, sidebar: bool) -> View<Action> {
        let theme = appearance::theme();
        let (key, name, icon) = filter.info();
        let count = self.hits.iter().filter(|hit| filter.includes(hit)).count();
        let label = if sidebar && count > 0 {
            format!("{name}   {count}")
        } else {
            name.to_owned()
        };
        let control = button(key, label, edit(Edit::Filter(filter)))
            .toggled(self.filter == filter)
            .height(30)
            .control_style(ControlStyle {
                text: if sidebar {
                    theme.body
                } else {
                    appearance::small_action()
                },
                leading: sidebar,
                centered: !sidebar,
                svg: sidebar.then(|| appearance::icon(icon, "").bytes),
                svg_spacing: 8,
                text_padding: sidebar.then_some((8, 0)),
                ..Default::default()
            });
        if self.filter == filter {
            control.background(theme.selection).corner_radius(7)
        } else {
            control
        }
    }
}

impl Sidebar {
    pub(crate) fn search_sidebar(&self) -> View<Action> {
        column(
            FILTERS
                .into_iter()
                .map(|app| self.dock.search.filter(app, true))
                .chain([spacer()]),
        )
        .padding(8)
        .gap(4)
    }

    pub(in crate::dock) fn search_view(&self, compact: bool) -> View<Action> {
        let search = &self.dock.search;
        let sidebar = self.visible && !compact;
        let bar = row([
            self.dock_back(compact),
            heading("search-title", "Search"),
            button("search-refresh", "Refresh", edit(Edit::Refresh))
                .width(72)
                .enabled(!search.pool.loading),
            button("search-chat", "Chat", action(Event::Chat)).width(48),
        ])
        .height(if compact { 44 } else { 32 })
        .center_items();
        let mut children = vec![
            bar,
            input(QUERY, search_copy::PLACEHOLDER, &search.query, |text| {
                edit(Edit::Query(text))
            })
            .navigates(LIST)
            .on_cancel(edit(Edit::Cancel))
            .height(34),
        ];
        if !sidebar {
            children.extend(FILTERS.chunks(3).map(|group| {
                row(group.iter().map(|&app| search.filter(app, false)))
                    .height(30)
                    .gap(4)
            }));
        }
        let status = if search.pool.failed {
            "Couldn’t read saved records. Refresh to retry.".to_owned()
        } else if search.pool.loading || search.pending {
            "Searching the saved workspace…".to_owned()
        } else if search.query.trim().is_empty() {
            search_copy::HINT.to_owned()
        } else {
            let count = search.rows.items().len();
            let total = search.pool.len();
            format!(
                "{count} result{} · {total} records indexed",
                if count == 1 { "" } else { "s" }
            )
        };
        children.push(
            label("search-status", status)
                .control_style(ControlStyle {
                    text: appearance::theme().secondary,
                    wrap_label: true,
                    ..Default::default()
                })
                .height(if compact { 38 } else { 24 }),
        );
        if let Some((_, detail)) = &search.detail {
            children
                .push(button("search-return", "Back to results", edit(Edit::Cancel)).height(30));
            children.push(document("search-detail", "Saved record", detail.clone()));
        } else if search.rows.items().is_empty() {
            if !search.query.trim().is_empty() && !search.pool.loading && !search.pending {
                children.push(label("search-empty", "No matching records").height(32));
            }
            children.push(spacer());
        } else {
            children.push(
                list_box(LIST, "Search results", search.rows.clone(), |id| {
                    edit(Edit::Open(id))
                })
                .initial_selection(search.first)
                .wrap_navigation(),
            );
        }
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([column(children).gap(8).padding_xy(16, 6)]))
        .gap(0)
    }
}
