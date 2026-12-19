use super::{appearance, icons, History, Message, Role, Sidebar};
use bruhs_models::logic::find::{cycle, search_texts, TextHit};
use peel::{button, label, row, spacer, Context, ControlStyle, Key, View};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FindEvent {
    Open(Option<Key>),
    Query(String),
    Step(bool),
    Close,
}

#[derive(Default)]
pub(crate) struct Search {
    open: bool,
    query: String,
    index: usize,
    origin: Option<Key>,
}

impl Search {
    fn count(&self, hits: usize) -> String {
        if self.query.is_empty() {
            String::new()
        } else if hits == 0 {
            "No matches".into()
        } else {
            format!("{} of {hits}", self.index % hits + 1)
        }
    }
}

const BAR_HEIGHT: u16 = 35;
const BAR_PADDING: u16 = 12;
const STEP: u16 = 24;
const CLOSE: u16 = 32;

pub(super) fn searchable_text(message: &Message) -> String {
    let mut out = String::new();
    let text = if Role::parse_lossy(&message.role) == Role::Assistant
        && bruhs_models::logic::text::is_legacy_agent_error_text(
            &message.content,
            message.error.as_deref(),
        ) {
        ""
    } else {
        &message.content
    };
    push_block(&mut out, text);
    push_block(&mut out, &message.thinking);
    if let Some(error) = &message.error {
        push_block(&mut out, error);
    }
    for call in &message.tool_calls {
        push_block(&mut out, &call.tool);
        push_json_strings(&mut out, &call.input);
        if let Some(output) = &call.output {
            push_block(&mut out, output);
        }
    }
    out
}

fn push_block(out: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(text);
}

fn push_json_strings(out: &mut String, value: &serde_json::Value) {
    match value {
        serde_json::Value::String(text) => push_block(out, text),
        serde_json::Value::Array(items) => items.iter().for_each(|i| push_json_strings(out, i)),
        serde_json::Value::Object(map) => map.values().for_each(|i| push_json_strings(out, i)),
        _ => {}
    }
}

fn scalar_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, ch) in text.chars().enumerate() {
        if seen >= units {
            return at;
        }
        seen += ch.len_utf16();
    }
    text.chars().count()
}

impl History {
    fn find_hits(&self, query: &str) -> Vec<TextHit> {
        if query.is_empty() {
            return Vec::new();
        }
        let owned: Vec<(String, String)> = self
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| (index.to_string(), searchable_text(message)))
            .collect();
        let pairs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(id, text)| (id.as_str(), text.as_str()))
            .collect();
        search_texts(query, &pairs)
    }

    fn find_range(&self, search: &Search) -> Option<Range<usize>> {
        let hits = self.find_hits(&search.query);
        if hits.is_empty() {
            return None;
        }
        let current = search.index % hits.len();
        let hit = &hits[current];
        let ordinal = hits[..current]
            .iter()
            .filter(|h| h.source_id == hit.source_id)
            .count();
        let message: usize = hit.source_id.parse().ok()?;
        let snapshot = self.text.get()?;
        let text = snapshot.text();
        let starts = self.starts.borrow();
        let start = *starts.get(message)?;
        let end = starts
            .get(message + 1)
            .copied()
            .unwrap_or(snapshot.utf16_len());
        let (first, last) = (scalar_at(&text, start), scalar_at(&text, end));
        let hidden: Vec<_> = self
            .reveals
            .borrow()
            .iter()
            .map(|r| scalar_at(&text, r.shown.start)..scalar_at(&text, r.shown.end))
            .collect();
        let body: String = text.chars().skip(first).take(last - first).collect();
        let drawn: Vec<_> = search_texts(&search.query, &[("", body.as_str())])
            .into_iter()
            .map(|h| first + h.start..first + h.end)
            .filter(|r| !hidden.iter().any(|h| h.start <= r.start && r.end <= h.end))
            .collect();
        drawn
            .get(ordinal)
            .cloned()
            .or_else(|| (first < last).then(|| first..last.max(first + 1)))
    }
}

impl Sidebar {
    pub(crate) fn find_event(&mut self, event: FindEvent, cx: &mut Context<crate::Action>) {
        let search = &mut self.layout.find;
        match event {
            FindEvent::Open(origin) => {
                if !search.open {
                    search.origin = origin.filter(|key| *key != FIND_FIELD);
                }
                search.open = true;
                cx.focus(FIND_FIELD);
            }
            _ if !search.open => {}
            FindEvent::Query(query) => {
                search.query = query;
                search.index = 0;
            }
            FindEvent::Step(forward) => {
                let hits = self.threads[&self.current]
                    .reply
                    .find_hits(&search.query)
                    .len();
                search.index = cycle(hits, search.index, forward);
                cx.focus(FIND_FIELD);
            }
            FindEvent::Close => {
                search.open = false;
                cx.focus(match search.origin.take() {
                    Some("reply") if self.threads[&self.current].reply.text.get().is_some() => {
                        "reply"
                    }
                    _ => "draft",
                });
            }
        }
    }

    pub(crate) fn find_match(&self) -> Option<Range<usize>> {
        let search = &self.layout.find;
        search
            .open
            .then(|| self.threads[&self.current].reply.find_range(search))
            .flatten()
    }

    pub(crate) fn find_bar(&self, width: f64) -> Option<View<crate::Action>> {
        let search = &self.layout.find;
        if !search.open {
            return None;
        }
        let action = |event| crate::Action::Find(event);
        let hits = self.threads[&self.current]
            .reply
            .find_hits(&search.query)
            .len();
        let count = search.count(hits);
        let theme = appearance::theme();
        let field = peel::input(FIND_FIELD, "Find in thread", search.query.clone(), |q| {
            crate::Action::Find(FindEvent::Query(q))
        })
        .on_submit(action(FindEvent::Step(true)))
        .on_shift_submit(action(FindEvent::Step(false)))
        .on_cancel(action(FindEvent::Close));
        let field = if cfg!(target_os = "macos") {
            field.plain_field().height(20)
        } else {
            field
        };
        let named = |view: View<crate::Action>, name: &str| {
            view.control_style(ControlStyle {
                accessibility_label: Some(name.into()),
                ..Default::default()
            })
        };
        let room = bruhs_models::num::ToIntSaturating::to_u16_saturating(width)
            .saturating_sub(2 * BAR_PADDING + 2 * STEP + CLOSE + 4 * 8 + 80);
        let count_width =
            (u16::try_from(count.chars().count()).unwrap_or(u16::MAX) * 8 + 6).min(room);
        let bar = row([
            field,
            label("thread-find-count", count)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    trailing: true,
                    ..Default::default()
                })
                .width(count_width)
                .height(22),
            named(
                button("thread-find-prev", "↑", action(FindEvent::Step(false))),
                "Previous match",
            )
            .width(STEP)
            .height(STEP),
            named(
                button("thread-find-next", "↓", action(FindEvent::Step(true))),
                "Next match",
            )
            .width(STEP)
            .height(STEP),
            named(
                button("thread-find-close", "Close find", action(FindEvent::Close)),
                "Close find",
            )
            .width(CLOSE)
            .height(CLOSE)
            .icon(appearance::icon(icons::CLOSE, "").bytes),
        ])
        .gap(8)
        .padding_xy(BAR_PADDING, 0)
        .center_items()
        .height(BAR_HEIGHT)
        .background(theme.surface);
        Some(
            peel::column([
                bar,
                spacer()
                    .height(1)
                    .background(appearance::pane_border(theme.surface)),
            ])
            .gap(0)
            .height(BAR_HEIGHT + 1),
        )
    }

    pub(crate) fn thread_find_action(&self, focus: Option<Key>) -> Option<crate::Action> {
        (self.dock.page == crate::dock::Page::Chat)
            .then_some(crate::Action::Find(FindEvent::Open(focus)))
    }
}

pub(crate) const FIND_FIELD: Key = "thread-find";

#[cfg(test)]
mod tests;
