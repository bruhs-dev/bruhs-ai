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
pub(super) struct Search {
    open: bool,
    query: String,
    index: usize,
    origin: Option<Key>,
}

impl Search {
    fn hits(&self, messages: &[Message]) -> Vec<TextHit> {
        if self.query.is_empty() {
            return Vec::new();
        }
        let owned: Vec<(String, String)> = messages
            .iter()
            .enumerate()
            .map(|(index, message)| (index.to_string(), searchable_text(message)))
            .collect();
        let pairs: Vec<(&str, &str)> = owned
            .iter()
            .map(|(id, text)| (id.as_str(), text.as_str()))
            .collect();
        search_texts(&self.query, &pairs)
    }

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

pub(super) struct Placed {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) body: Range<usize>,
}

pub(crate) struct Found(Vec<TextHit>);

fn searched_content(message: &Message) -> &str {
    if Role::parse_lossy(&message.role) == Role::Assistant
        && bruhs_models::logic::text::is_legacy_agent_error_text(
            &message.content,
            message.error.as_deref(),
        )
    {
        ""
    } else {
        &message.content
    }
}

pub(super) fn searchable_text(message: &Message) -> String {
    let mut out = String::new();
    let text = searched_content(message);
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
    fn find_range(&self, search: &Search, hits: &[TextHit]) -> Option<Range<usize>> {
        if hits.is_empty() {
            return None;
        }
        let current = search.index % hits.len();
        let hit = &hits[current];
        let index: usize = hit.source_id.parse().ok()?;
        let snapshot = self.text.get()?;
        let text = snapshot.text();
        let placed = self.starts.borrow();
        let turn = placed.get(index)?;
        let end = turn.end;
        let content = self
            .messages
            .get(index)
            .map_or(0, |message| searched_content(message).chars().count());
        let drawn = (hit.end <= content)
            .then(|| {
                let ordinal = hits[..current]
                    .iter()
                    .filter(|h| h.source_id == hit.source_id)
                    .count();
                self.drawn_hits(&text, &search.query, turn.body.clone())
                    .into_iter()
                    .nth(ordinal)
            })
            .flatten();
        drawn.or_else(|| {
            let (first, last) = (scalar_at(&text, turn.start), scalar_at(&text, end));
            (first < last).then_some(first..last)
        })
    }

    fn drawn_hits(&self, text: &str, query: &str, body: Range<usize>) -> Vec<Range<usize>> {
        let first = scalar_at(text, body.start);
        let mut units = body.start;
        let local: String = text
            .chars()
            .skip(first)
            .take_while(|ch| {
                let inside = units < body.end;
                units += ch.len_utf16();
                inside
            })
            .collect();
        let hidden: Vec<_> = self
            .reveals
            .borrow()
            .iter()
            .filter(|r| r.shown.start < body.end && r.shown.end > body.start)
            .map(|r| {
                scalar_at(&local, r.shown.start.saturating_sub(body.start))
                    ..scalar_at(&local, r.shown.end.saturating_sub(body.start))
            })
            .collect();
        search_texts(query, &[("", local.as_str())])
            .into_iter()
            .filter(|h| !hidden.iter().any(|r| r.start <= h.start && h.end <= r.end))
            .map(|h| first + h.start..first + h.end)
            .collect()
    }
}

impl Sidebar {
    pub(crate) fn find_event(&mut self, event: FindEvent, cx: &mut Context<crate::Action>) {
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        let history = &mut thread.reply;
        let search = history.find.get_or_insert_default();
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
                let hits = search.hits(&history.messages).len();
                search.index = cycle(hits, search.index, forward);
                cx.focus(FIND_FIELD);
            }
            FindEvent::Close => {
                search.open = false;
                cx.focus(match search.origin.take() {
                    Some("reply") if history.text.get().is_some() => "reply",
                    _ => "draft",
                });
            }
        }
    }

    pub(crate) fn thread_found(&self) -> Option<Found> {
        let history = &self.threads[&self.current].reply;
        let search = history.find.as_deref()?;
        search.open.then(|| Found(search.hits(&history.messages)))
    }

    pub(crate) fn find_match(&self, found: Option<&Found>) -> Option<Range<usize>> {
        let history = &self.threads[&self.current].reply;
        history.find_range(history.find.as_deref()?, &found?.0)
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn find_outline(&self, found: Option<&Found>) -> Option<peel::SearchOutline> {
        let history = &self.threads[&self.current].reply;
        let hits = &found?.0;
        let current = history.find.as_deref()?.index.checked_rem(hits.len())?;
        let index: usize = hits[current].source_id.parse().ok()?;
        let placed = history.starts.borrow();
        let turn = placed.get(index)?;
        let message = history.messages.get(index)?;
        let compact_gap = message.has_meta()
            && history
                .messages
                .get(index + 1)
                .is_some_and(|next| Role::parse_lossy(&next.role) != Role::User);
        (turn.start < turn.end).then(|| peel::SearchOutline {
            range: turn.start..turn.end,
            ink: peel::Rgb::from_hex(appearance::prose().palette.accent[3]),
            after: if compact_gap {
                0
            } else if message.has_meta() {
                22
            } else {
                16
            },
        })
    }

    pub(crate) fn find_bar(
        &self,
        width: f64,
        found: Option<&Found>,
    ) -> Option<View<crate::Action>> {
        let search = self.threads[&self.current].reply.find.as_deref()?;
        let hits = found?.0.len();
        let action = |event| crate::Action::Find(event);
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
