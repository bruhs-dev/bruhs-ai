use super::*;
use bruhs_models::DocumentVersion;
use bruhs_ui::{calendar, clock_format};
use peel::{document, TextBuffer, TextSnapshot, TextStyle};
use std::collections::HashMap;

pub(super) const FIRST: Key = "knowledge-versions";
const PREVIEW: Key = "knowledge-version-preview";
const PROMPT: Key = "knowledge-version-prompt";

#[derive(Clone)]
pub(crate) enum Field {
    Choose(u64),
}

pub(super) struct Panel {
    original: Arc<KnowledgeDocument>,
    rows: Rows,
    restorable: Vec<bool>,
    preview: Option<(usize, TextSnapshot)>,
}

impl Panel {
    pub(super) fn new(document: Arc<KnowledgeDocument>) -> Self {
        let mut counts = HashMap::new();
        for version in &document.versions {
            *counts.entry(version.id.trim()).or_insert(0usize) += 1;
        }
        let mut restorable = Vec::with_capacity(document.versions.len());
        let items = document
            .versions
            .iter()
            .enumerate()
            .map(|(index, version)| {
                let id = version.id.as_str();
                let valid = !id.is_empty()
                    && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
                    && counts.get(id) == Some(&1);
                restorable.push(valid);
                let row = u64::try_from(index).expect("version index fits a row") + 1;
                let number = document.versions.len() - index;
                let date = recorded_at(version.recorded_at_ms);
                let item =
                    Item::new(row, version.title.as_str()).detail(format!("{number} · {date}"));
                if valid {
                    item
                } else {
                    item.trailing("Preview only")
                }
            });
        let rows = Rows::new(items).expect("distinct version positions");
        Self {
            original: document,
            rows,
            restorable,
            preview: None,
        }
    }

    pub(super) fn original(&self) -> &Arc<KnowledgeDocument> {
        &self.original
    }

    pub(super) fn selected(&self) -> Option<&str> {
        let (index, _) = self.preview.as_ref()?;
        self.restorable[*index].then(|| self.original.versions[*index].id.as_str())
    }

    pub(super) fn update(&mut self, Field::Choose(id): Field, cx: &mut Context<Action>) {
        let Some(index) = self.rows.position(id) else {
            return;
        };
        if self
            .preview
            .as_ref()
            .is_none_or(|(prior, _)| *prior != index)
        {
            let version = &self.original.versions[index];
            let detail = self.rows.items()[index]
                .detail
                .as_deref()
                .unwrap_or_default();
            let text = preview(version, detail, self.restorable[index]);
            self.preview = Some((index, text));
        }
        cx.select(FIRST, id);
        cx.focus(FIRST);
    }

    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        let list = list_box(FIRST, "Document versions", self.rows.clone(), |id| {
            command(Command::History(Field::Choose(id)))
        });
        let body = if let Some((_, text)) = &self.preview {
            document(PREVIEW, "Version preview", text.clone())
        } else {
            let hint = if self.rows.items().is_empty() {
                "No earlier versions"
            } else {
                "Choose a version to preview"
            };
            label(PROMPT, hint)
                .fill_height()
                .control_style(ControlStyle {
                    text: appearance::theme().secondary,
                    centered: true,
                    ..Default::default()
                })
        };
        if width >= 540. {
            row([list.width(226), body]).gap(12)
        } else {
            column([list, body]).gap(if height < 260. { 6 } else { 10 })
        }
    }
}

fn recorded_at(ms: i64) -> String {
    calendar::wall_clock_from_instant(ms, calendar::local_offset_minutes_east).map_or_else(
        || "Earlier".into(),
        |date| {
            format!(
                "{}, {}",
                date.format("%b %-d"),
                date.format(clock_format::pattern())
            )
        },
    )
}

fn preview(version: &DocumentVersion, detail: &str, restorable: bool) -> TextSnapshot {
    let mut text = TextBuffer::default();
    let p = appearance::prose();
    let strong = TextStyle {
        font: p.strong,
        ..p.body
    };
    if !restorable {
        text.push_styled("Cannot restore this version.\n", strong);
    }
    text.push_styled(
        &version.title,
        TextStyle {
            font: p.heading,
            size: 17,
            ..p.body
        },
    );
    text.push_styled(&format!("\nVersion {detail}"), appearance::small_label());
    if !version.tags.is_empty() {
        text.push_styled(&format!("\n#{}", version.tags.join(" #")), strong);
    }
    text.push("\n\n");
    text.push_styled(&version.body_markdown, p.body);
    if !version.links.is_empty() {
        text.push_styled("\n\nLinks", strong);
        for link in &version.links {
            text.push_styled(&format!("\n{} · {}", link.kind.label(), link.label), p.body);
        }
    }
    if !version.citations.is_empty() {
        text.push_styled(
            &format!("\n\nCitations ({})", version.citations.len()),
            strong,
        );
        for citation in &version.citations {
            for detail in [&citation.locator, &citation.note] {
                if !detail.is_empty() {
                    text.push("\n");
                    text.push_styled(detail, p.body);
                }
            }
        }
    }
    text.snapshot().start_at_top(true)
}

#[cfg(test)]
mod tests;
