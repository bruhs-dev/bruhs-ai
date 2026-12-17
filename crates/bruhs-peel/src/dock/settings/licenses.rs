use super::*;
use peel::{document, TextBuffer, TextSnapshot};
use std::sync::Arc;

#[cfg(test)]
mod tests;

const SEARCH: Key = "licenses-search";
const LIST: Key = "licenses-list";
const NOTICE: Key = "licenses-notice";

#[derive(Clone)]
pub(crate) enum Change {
    Query(String),
    Clear,
    Open(u64),
    Back,
}

fn change(event: Change) -> Action {
    edit(Edit::Licenses(event))
}

struct Entry {
    row: Item,
    keywords: String,
    source: Option<String>,
    texts: Vec<Arc<str>>,
}

impl Entry {
    fn new((index, component): (usize, Component)) -> Self {
        let name = match component.version {
            Some(version) => format!("{}  {version}", component.name),
            None => component.name,
        };
        let detail = format!("{} · {}", component.license, component.bundle);
        let keywords = format!("{name} {} {}", component.bundle, component.license).to_lowercase();
        Self {
            row: Item::new(u64::try_from(index).expect("catalog row index"), name).detail(detail),
            keywords,
            source: component.source,
            texts: component.texts,
        }
    }
}

fn snapshot<'a>(parts: impl Iterator<Item = &'a str>) -> TextSnapshot {
    let mut text = TextBuffer::default();
    let style = appearance::prose().body;
    for (index, part) in parts.enumerate() {
        if index != 0 {
            text.push("\n\n");
        }
        text.push_styled(part, style);
    }
    text.snapshot().start_at_top(true)
}

#[derive(Default)]
pub(super) struct Browser {
    catalog: Option<Result<Vec<Entry>, TextSnapshot>>,
    query: String,
    rows: Rows,
    detail: Option<(u64, TextSnapshot)>,
}

impl Browser {
    pub(super) fn loaded(
        &mut self,
        result: Result<Vec<Component>, String>,
        focus: bool,
        cx: &mut Context<Action>,
    ) {
        self.detail = None;
        self.query.clear();
        self.catalog = Some(
            result
                .map(|items| items.into_iter().enumerate().map(Entry::new).collect())
                .map_err(|reason| snapshot(std::iter::once(reason.as_str()))),
        );
        self.filter(cx);
        if focus {
            cx.focus(if matches!(self.catalog, Some(Ok(_))) {
                SEARCH
            } else {
                "licenses-retry"
            });
        }
    }

    fn filter(&mut self, cx: &mut Context<Action>) {
        let Some(Ok(entries)) = &self.catalog else {
            self.rows = Rows::default();
            return;
        };
        let query = self.query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        self.rows = Rows::new(
            entries
                .iter()
                .filter(|entry| words.iter().all(|word| entry.keywords.contains(*word)))
                .map(|entry| entry.row.clone()),
        )
        .expect("unique catalog indices");
        if let Some(first) = self.rows.items().first() {
            cx.select(LIST, first.id);
        }
    }

    pub(super) fn escape(&mut self, cx: &mut Context<Action>) -> bool {
        if let Some((id, _)) = self.detail.take() {
            cx.select(LIST, id);
            cx.focus(LIST);
        } else if !self.query.is_empty() {
            self.query.clear();
            self.filter(cx);
            cx.focus(SEARCH);
        } else {
            return false;
        }
        true
    }

    pub(super) fn update(&mut self, change: Change, cx: &mut Context<Action>) {
        let Some(Ok(entries)) = &self.catalog else {
            return;
        };
        match change {
            Change::Query(value) if self.detail.is_none() => {
                self.query = value;
                self.filter(cx);
            }
            Change::Open(id) if self.detail.is_none() && self.rows.position(id).is_some() => {
                let Some(entry) = usize::try_from(id)
                    .ok()
                    .and_then(|index| entries.get(index))
                else {
                    return;
                };
                self.detail = Some((id, snapshot(entry.texts.iter().map(AsRef::as_ref))));
                cx.focus(NOTICE);
            }
            Change::Back if self.detail.is_some() => {
                self.escape(cx);
            }
            Change::Clear if self.detail.is_none() => {
                self.escape(cx);
            }
            _ => {}
        }
    }

    pub(super) fn view(&self, compact: bool) -> View<Action> {
        if let (Some(Ok(entries)), Some((id, text))) = (&self.catalog, &self.detail) {
            let entry = &entries[usize::try_from(*id).expect("catalog index")];
            return notice(entry, text);
        }
        let about = button("licenses-about", "Back to About", edit(Edit::AboutBack))
            .width(118)
            .height(32);
        let entries = match &self.catalog {
            None => {
                return column([
                    about,
                    label("licenses-loading", "Loading open-source notices…").height(32),
                    spacer(),
                ])
                .gap(8)
            }
            Some(Err(error)) => {
                return column([
                    row([
                        about,
                        button("licenses-retry", "Retry", edit(Edit::RetryLicenses)),
                    ])
                    .gap(6)
                    .height(32),
                    label("licenses-error-title", "Could not load open-source notices").height(26),
                    document(
                        "licenses-error",
                        "Could not load open-source notices",
                        error.clone(),
                    ),
                ])
                .gap(8)
            }
            Some(Ok(entries)) => entries,
        };
        let count = self.rows.items().len();
        let total = entries.len();
        let count = if compact && count != total {
            format!("{count} / {total}")
        } else if count != total {
            format!("{count} of {total}")
        } else if compact {
            count.to_string()
        } else if total == 1 {
            "1 notice".into()
        } else {
            format!("{count} notices")
        };
        let header = row([
            about,
            label("licenses-count", count).control_style(ControlStyle {
                text: appearance::theme().secondary,
                ..Default::default()
            }),
        ])
        .height(32)
        .gap(8)
        .center_items();
        let mut field = input(SEARCH, "Search licenses", &self.query, |query| {
            change(Change::Query(query))
        })
        .select_on_focus();
        if !self.rows.items().is_empty() {
            field = field.navigates(LIST);
        }
        let search = if self.query.is_empty() {
            field
        } else {
            row([
                field.on_cancel(change(Change::Clear)),
                button("licenses-clear", "Clear", change(Change::Clear)).width(60),
            ])
            .gap(6)
        };
        let results = if self.rows.items().is_empty() {
            let message = if entries.is_empty() {
                "No notices available."
            } else {
                "No licenses match that search."
            };
            column([label("licenses-empty", message).height(30), spacer()])
        } else {
            list_box(LIST, "Third-party notices", self.rows.clone(), |id| {
                change(Change::Open(id))
            })
            .wrap_navigation()
        };
        column([header, search.height(32), results]).gap(if compact { 6 } else { 10 })
    }
}

fn notice(entry: &Entry, text: &TextSnapshot) -> View<Action> {
    let mut controls = vec![button(
        "licenses-back",
        "Back to list",
        change(Change::Back),
    )];
    if let Some(url) = &entry.source {
        controls.push(button(
            "licenses-source",
            "Source",
            edit(Edit::Web(url.clone())),
        ));
    }
    let title = entry.row.label.as_ref();
    column([
        row(controls).gap(6).height(32),
        heading("licenses-title", title).height(24),
        label(
            "licenses-license",
            entry.row.detail.as_deref().unwrap_or_default(),
        )
        .height(20)
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            ..Default::default()
        }),
        document(NOTICE, format!("License notice for {title}"), text.clone()),
    ])
    .gap(6)
}
