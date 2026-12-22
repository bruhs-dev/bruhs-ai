use super::*;
use peel::input;

mod page;

#[cfg(test)]
mod tests;

pub(super) const FIRST: Key = "clip-title";
const URL: Key = "clip-url";
const SOURCE: Key = "clip-source-name";
const AUTHOR: Key = "clip-author";
const PUBLISHED: Key = "clip-published";
const TAGS: Key = "clip-tags";
const EXCERPT: Key = "clip-excerpt";
const METADATA: Key = "clip-metadata";
const REQUIRED: &str = "A source title and URL are required.";

#[derive(Clone)]
pub(crate) enum Field {
    Title(String),
    Url(String),
    Source(String),
    Author(String),
    Published(String),
    Tags(String),
    Excerpt(String),
    Details(bool),
}

fn field(value: Field) -> Action {
    command(Command::Clip(value))
}

#[derive(Default, PartialEq, Eq)]
struct Draft {
    title: String,
    url: String,
    source: String,
    author: String,
    published: String,
    tags: String,
    excerpt: String,
}

pub(super) struct Form {
    original: Option<Arc<SourceClip>>,
    editor_id: u64,
    pub(super) record_id: String,
    initial_tags: String,
    draft: Draft,
    details: bool,
}

impl Form {
    pub(super) fn new(original: Option<Arc<SourceClip>>, editor_id: u64) -> Self {
        let draft = original
            .as_ref()
            .map(|clip| Draft {
                title: clip.title.clone(),
                url: clip.source_url.clone(),
                source: clip.source_name.clone(),
                author: clip.author.clone(),
                published: clip.published_on.clone().unwrap_or_default(),
                tags: clip.tags.join(", "),
                excerpt: clip.excerpt.clone(),
            })
            .unwrap_or_default();
        Self {
            record_id: original.as_ref().map_or_else(
                || bruhs_models::Uuid::new_v4().to_string(),
                |row| row.id.clone(),
            ),
            original,
            editor_id,
            initial_tags: draft.tags.clone(),
            draft,
            details: false,
        }
    }

    pub(super) fn dirty(&self) -> bool {
        let draft = &self.draft;
        let Some(original) = &self.original else {
            return *draft != Draft::default();
        };
        draft.title != original.title
            || draft.url != original.source_url
            || draft.source != original.source_name
            || draft.author != original.author
            || draft.published != original.published_on.as_deref().unwrap_or_default()
            || draft.tags != self.initial_tags
            || draft.excerpt != original.excerpt
    }

    pub(super) fn update(&mut self, field: Field, cx: &mut Context<Action>) {
        self.details = match &field {
            Field::Source(_) | Field::Author(_) | Field::Published(_) | Field::Tags(_) => true,
            Field::Excerpt(_) => false,
            _ => self.details,
        };
        match field {
            Field::Title(value) => self.draft.title = value,
            Field::Url(value) => self.draft.url = value,
            Field::Source(value) => self.draft.source = value,
            Field::Author(value) => self.draft.author = value,
            Field::Published(value) => self.draft.published = value,
            Field::Tags(value) => self.draft.tags = value,
            Field::Excerpt(value) => self.draft.excerpt = value,
            Field::Details(show) => {
                self.details = show;
                cx.focus(if show { SOURCE } else { EXCERPT });
            }
        }
    }

    pub(super) fn change(&self, now: i64) -> Result<Change, (Key, &'static str)> {
        let draft = &self.draft;
        let title = draft.title.trim();
        let url = draft.url.trim();
        if title.is_empty() {
            return Err((FIRST, REQUIRED));
        }
        if url.is_empty() {
            return Err((URL, REQUIRED));
        }
        let published = draft.published.trim();
        let next = SourceClip {
            id: self.record_id.clone(),
            captured_at_ms: self
                .original
                .as_ref()
                .map_or(now, |original| original.captured_at_ms),
            updated_at_ms: now,
            title: title.to_owned(),
            source_url: url.to_owned(),
            excerpt: draft.excerpt.clone(),
            source_name: draft.source.trim().to_owned(),
            author: draft.author.trim().to_owned(),
            published_on: (!published.is_empty()).then(|| published.to_owned()),
            tags: bruhs_models::normalize_tags(draft.tags.split(',').map(str::to_owned).collect()),
        };
        Ok(Change::Source {
            original: self.original.clone(),
            next,
        })
    }

    pub(super) fn view(&self, width: f64, height: f64) -> View<Action> {
        let draft = &self.draft;
        let compact = height < 220.;
        let stacked = width < 440. && height >= 300.;
        let captions = height >= if stacked { 448. } else { 328. };
        let line = if captions { 54 } else { 32 };
        let labeled = |key, title: &'static str, control: View<Action>| {
            if captions {
                column([label(key, title).height(18), control])
                    .gap(4)
                    .height(line)
            } else {
                control.height(line)
            }
        };
        let mut parts = vec![
            labeled(
                "clip-title-label",
                "Source title",
                input(FIRST, "Source title, required", &draft.title, |s| {
                    field(Field::Title(s))
                }),
            ),
            labeled(
                "clip-url-label",
                "Source URL",
                input(URL, "Source URL, required", &draft.url, |s| {
                    field(Field::Url(s))
                }),
            ),
        ];
        if compact {
            parts.push(
                button(
                    METADATA,
                    if self.details {
                        "Show excerpt"
                    } else {
                        "Edit source details"
                    },
                    field(Field::Details(!self.details)),
                )
                .height(32),
            );
        }
        if !compact || self.details {
            let source = labeled(
                "clip-source-label",
                "Publication",
                input(SOURCE, "Source name", &draft.source, |s| {
                    field(Field::Source(s))
                }),
            );
            let author = labeled(
                "clip-author-label",
                "Author",
                input(AUTHOR, "Author", &draft.author, |s| field(Field::Author(s))),
            );
            let published = labeled(
                "clip-published-label",
                "Published",
                input(PUBLISHED, "Publication date", &draft.published, |s| {
                    field(Field::Published(s))
                }),
            );
            let tags = labeled(
                "clip-tags-label",
                "Tags",
                input(TAGS, "Source tags, comma separated", &draft.tags, |s| {
                    field(Field::Tags(s))
                }),
            );
            if stacked {
                parts.extend([source, author, published, tags]);
            } else {
                parts.push(row([source, author]).gap(8).height(line));
                parts.push(row([published, tags]).gap(8).height(line));
            }
        }
        if !compact || !self.details {
            if captions {
                parts.push(label("clip-excerpt-label", "Excerpt or note").height(18));
            }
            parts.push(peel::editor(
                EXCERPT,
                "Source excerpt",
                self.editor_id,
                draft.excerpt.as_str(),
                |s| field(Field::Excerpt(s)),
            ));
        }
        column(parts).gap(6)
    }
}
