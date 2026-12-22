use super::*;
use bruhs_models::{logic::rich_response::markdown_without_raw_html, normalize_tags};
use bruhs_ui::{text::document::parse_markdown, tokens::APP_INPUT_TEXT_SIZE};
use peel::{document, editor, input, TextSnapshot, TextStyle};

mod page;
pub(crate) use page::Tool;

#[cfg(test)]
mod tests;

pub(super) const FIRST: Key = "knowledge-title";
const BODY: Key = "knowledge-body";
const PREVIEW: Key = "knowledge-document-preview";
const TOGGLE: Key = "knowledge-preview-toggle";
const TAGS: Key = "knowledge-tags";
const UNTITLED: &str = "Untitled";

#[derive(Clone)]
pub(crate) enum Field {
    Title(String),
    Body(String),
    Tags(String),
    FocusBody,
    Preview(bool),
}

fn field(value: Field) -> Action {
    command(Command::Note(value))
}

pub(super) struct Form {
    original: Option<Arc<KnowledgeDocument>>,
    editor_id: u64,
    pub(super) record_id: String,
    project: Option<Arc<bruhs_models::KnowledgeLink>>,
    title: String,
    body: String,
    tags: String,
    rendered: Option<TextSnapshot>,
    previewing: bool,
}

impl Form {
    pub(super) fn new(original: Option<Arc<KnowledgeDocument>>, editor_id: u64) -> Self {
        let (title, body, tags) = match original.as_deref() {
            Some(doc) => (
                doc.title.clone(),
                doc.body_markdown.clone(),
                doc.tags.join(", "),
            ),
            None => (UNTITLED.to_owned(), String::new(), String::new()),
        };
        Self {
            record_id: original.as_ref().map_or_else(
                || bruhs_models::Uuid::new_v4().to_string(),
                |row| row.id.clone(),
            ),
            original,
            project: None,
            editor_id,
            title,
            body,
            tags,
            rendered: None,
            previewing: false,
        }
    }

    pub(super) fn project(project: Arc<bruhs_models::KnowledgeLink>, id: u64) -> Self {
        Self {
            project: Some(project),
            ..Self::new(None, id)
        }
    }

    pub(super) fn update(&mut self, field: Field, cx: &mut Context<Action>) {
        match field {
            Field::Title(title) => self.title = title,
            Field::Body(body) => {
                if !self.previewing && body != self.body {
                    self.body = body;
                    self.rendered = None;
                }
            }
            Field::Tags(tags) => self.tags = tags,
            Field::FocusBody => cx.focus(if self.previewing { PREVIEW } else { BODY }),
            Field::Preview(true) => {
                self.rendered.get_or_insert_with(|| {
                    let mut prose = appearance::prose();
                    prose.body.size = APP_INPUT_TEXT_SIZE;
                    let safe = markdown_without_raw_html(&self.body);
                    prose
                        .render(&parse_markdown(&safe))
                        .snapshot()
                        .start_at_top(true)
                });
                self.previewing = true;
                cx.focus(PREVIEW);
            }
            Field::Preview(false) => self.resume(cx),
        }
    }

    pub(super) fn previewing(&self) -> bool {
        self.previewing
    }

    pub(super) fn resume(&mut self, cx: &mut Context<Action>) {
        self.previewing = false;
        cx.focus(BODY);
    }

    fn split_tags(&self) -> Vec<String> {
        self.tags.split(',').map(str::to_owned).collect()
    }

    pub(super) fn dirty(&self) -> bool {
        let title = match self.title.trim() {
            "" => UNTITLED,
            title => title,
        };
        match self.original.as_deref() {
            Some(doc) => {
                self.body != doc.body_markdown
                    || title != doc.title
                    || normalize_tags(self.split_tags()) != doc.tags
            }
            None => {
                !self.body.is_empty()
                    || title != UNTITLED
                    || !normalize_tags(self.split_tags()).is_empty()
            }
        }
    }

    pub(super) fn change(&self, now: i64) -> Result<Change, (Key, &'static str)> {
        let next = if let Some(original) = self.original.as_deref() {
            let mut next = original.clone();
            next.revise(&self.title, &self.body, self.split_tags(), now);
            next
        } else {
            let mut next = KnowledgeDocument::new(&self.title, &self.body, now);
            next.id.clone_from(&self.record_id);
            next.links.extend(self.project.as_deref().cloned());
            next.tags = normalize_tags(self.split_tags());
            next
        };
        Ok(Change::Document {
            original: self.original.clone(),
            next,
        })
    }

    fn title(&self) -> View<Action> {
        let title = input(FIRST, "Document title", &self.title, |text| {
            field(Field::Title(text))
        })
        .on_submit(field(Field::FocusBody))
        .height(34);
        if self.original.is_none() {
            title.select_on_focus()
        } else {
            title
        }
    }
    fn toggle(&self) -> View<Action> {
        let theme = appearance::theme();
        button(
            TOGGLE,
            if self.previewing { "Edit" } else { "Preview" },
            field(Field::Preview(!self.previewing)),
        )
        .width(84)
        .height(34)
        .control_style(appearance::outline(&theme, theme.surface))
    }
    fn body(&self, compact: bool, inline: bool) -> View<Action> {
        let theme = appearance::theme();
        if let Some(text) = self.rendered.as_ref().filter(|_| self.previewing) {
            document(PREVIEW, "Document preview", text.clone())
        } else {
            editor(BODY, "Document body", self.editor_id, &self.body, |text| {
                field(Field::Body(text))
            })
        }
        .control_style(ControlStyle {
            tab_moves_focus: inline,
            text: TextStyle {
                size: APP_INPUT_TEXT_SIZE,
                ..theme.body
            },
            text_padding: Some(if compact { (8, 6) } else { (12, 10) }),
            fill: Some(theme.surface),
            ..appearance::outline(&theme, theme.surface)
        })
    }
    fn tags(&self) -> View<Action> {
        column([
            label("knowledge-tags-label", "Tags, comma separated")
                .height(18)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                }),
            input(TAGS, "Document tags", &self.tags, |text| {
                field(Field::Tags(text))
            })
            .height(32),
        ])
        .gap(4)
        .height(54)
    }
    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        let compact = width < 360. || height < 260.;
        let title = row([self.title(), self.toggle()]).gap(8).height(34);
        column([title, self.body(compact, false), self.tags()]).gap(if compact { 6 } else { 12 })
    }
}
