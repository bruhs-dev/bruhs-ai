use super::{History, Sidebar};
use bruhs_models::logic::rich_response::{
    media_is_remote, response_blocks, MediaBlock, MediaKind, ResponseBlock,
};
use bruhs_ui::text::{document::parse_markdown, Prose};
use peel::{Context, DocumentImage, Paragraph, Rgb, TextBuffer, TextDecoration, TextStyle};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

/// Reads response images for the transcript under the desktop's media
/// policy: local files in the thread's project, Bruhs attachments or the
/// managed media store (GPUI `RichStore::capture`).
pub trait MediaHost: Send + Sync {
    /// The encoded bytes of the image at `src`, or why it cannot be shown.
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String>;

    /// Read an external image after the user approves its individual preview.
    fn external_image(&self, _src: &str) -> Result<Vec<u8>, String> {
        Err("External previews are unavailable.".into())
    }
}

impl crate::chat::DesktopServices {
    /// Show response images inline in the transcript, as GPUI's media cards do.
    #[must_use]
    pub fn with_media(mut self, host: impl MediaHost + 'static) -> Self {
        self.media = Some(Arc::new(host));
        self
    }
}

const BOX: u16 = 360;
const GAP: u16 = 8;
const LOADS: peel::Key = "response-media";

enum Picture {
    Blocked,
    Wanted,
    Loading,
    Shown(DocumentImage),
    Failed(String),
}

impl Drop for Picture {
    fn drop(&mut self) {
        if let Self::Shown(image) = self {
            image.release();
        }
    }
}

type Position = (usize, usize);
pub(crate) struct Source {
    at: Position,
    src: String,
    project: String,
}

pub(crate) type Loaded = Vec<(Arc<Source>, Result<Arc<[u8]>, String>)>;

pub(super) struct Card {
    owner: Weak<super::StoredMessage>,
    source: Arc<Source>,
    show_source: bool,
    picture: Picture,
}

#[derive(Clone)]
pub(crate) enum ImageAction {
    Load(Arc<Source>),
    Source(Arc<Source>),
}

pub(super) type Gallery = BTreeMap<Position, Card>;

fn active<'a>(cards: &'a mut Gallery, source: &Arc<Source>) -> Option<&'a mut Card> {
    cards
        .get_mut(&source.at)
        .filter(|card| Arc::ptr_eq(&card.source, source))
}

#[derive(Default)]
pub(crate) struct Pictures {
    pub(crate) host: Option<Arc<dyn MediaHost>>,
    busy: bool,
    seen: Option<String>,
}

fn caption(media: &MediaBlock) -> &str {
    let title = media.title.trim();
    if !title.is_empty() {
        return title;
    }
    let src = media.src.trim_end_matches('/');
    src.rsplit(['/', '\\']).next().unwrap_or(src)
}

pub(super) fn worth_parsing(answer: &str) -> bool {
    answer.contains("bruhs-media") || answer.contains("![")
}

impl History {
    pub(super) fn append_answer(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<crate::Action>>,
        index: usize,
        prose: &Prose,
        column: Paragraph,
        note: TextStyle,
    ) {
        let answer = self.messages[index].answer(self.visibility);
        let blocks = if worth_parsing(answer) {
            response_blocks(answer, false)
        } else {
            Vec::new()
        };
        let pictured = blocks
            .iter()
            .any(|b| matches!(b, ResponseBlock::Media(m) if m.kind == MediaKind::Image));
        if !pictured {
            prose.append(buffer, &parse_markdown(answer));
            return;
        }
        let mut cards = self.pictures.borrow_mut();
        for (i, block) in blocks.into_iter().enumerate() {
            if i > 0 {
                buffer.push_styled("\n", prose.body);
            }
            buffer.set_paragraph(Some(column));
            match block {
                ResponseBlock::Markdown(text) => prose.append(buffer, &parse_markdown(&text)),
                ResponseBlock::Media(media) if media.kind == MediaKind::Image => {
                    let at = (index, i);
                    if cards
                        .get(&at)
                        .is_some_and(|card| card.source.src != media.src)
                    {
                        cards.remove(&at);
                    }
                    let card = cards.entry(at).or_insert_with(|| Card {
                        owner: Arc::downgrade(&self.messages[index].data),
                        source: Arc::new(Source {
                            at,
                            src: media.src.clone(),
                            project: self.project_path().to_owned(),
                        }),
                        show_source: false,
                        picture: if media_is_remote(&media.src) {
                            Picture::Blocked
                        } else {
                            Picture::Wanted
                        },
                    });
                    card.append(buffer, actions, prose, &media, column, note);
                }
                ResponseBlock::Media(media) => buffer.push_styled(caption(&media), note),
                ResponseBlock::Html(html) => prose.append(
                    buffer,
                    &parse_markdown(&format!("```html\n{}\n```", html.html)),
                ),
                ResponseBlock::Artifact(artifact) => {
                    let title = artifact.title.trim();
                    buffer.push_styled(if title.is_empty() { "Artifact" } else { title }, note);
                }
                ResponseBlock::Error { source, .. } => {
                    prose.append(buffer, &parse_markdown(&source))
                }
            }
        }
    }

    pub(super) fn prune_pictures(&self) {
        self.pictures.borrow_mut().retain(|(index, _), card| {
            self.messages.get(*index).is_some_and(|message| {
                card.owner.ptr_eq(&Arc::downgrade(&message.data))
                    && card.source.project == self.project_path()
            })
        });
    }
}

impl Card {
    fn append(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<crate::Action>>,
        prose: &Prose,
        media: &MediaBlock,
        column: Paragraph,
        note: TextStyle,
    ) {
        let fill = prose.layout.map(|layout| layout.code.fill);
        let name = caption(media);
        let mut link = |buffer: &mut TextBuffer, title: &str, event| {
            let start = buffer.snapshot().utf16_len();
            buffer.push_styled(
                title,
                TextStyle {
                    underline: true,
                    ..note
                },
            );
            actions.push(peel::TextAction::new(
                start..buffer.snapshot().utf16_len(),
                format!("{title} · {name}"),
                crate::Action::Image(event),
            ));
        };
        link(
            buffer,
            if self.show_source {
                "Preview"
            } else {
                "Source"
            },
            ImageAction::Source(self.source.clone()),
        );
        buffer.push_styled("\n", note);
        if self.show_source {
            buffer.push_styled(&media.src, prose.body);
            return;
        }
        match &self.picture {
            Picture::Blocked => {
                buffer.push_styled(name, note);
                buffer.push_styled("\n", note);
                buffer.push_styled(&media.src, note);
                buffer.push_styled("\n", note);
                link(
                    buffer,
                    "Load external media",
                    ImageAction::Load(self.source.clone()),
                );
            }
            Picture::Shown(image) => {
                buffer.set_paragraph(Some(Paragraph {
                    after: GAP + BOX + GAP,
                    decoration: Some(TextDecoration::Image {
                        image: *image,
                        height: BOX,
                        gap: GAP,
                        fill,
                    }),
                    ..column
                }));
                buffer.push_styled(name, note);
            }
            Picture::Failed(reason) => {
                buffer.push_styled(name, note);
                buffer.push_styled("\n", note);
                buffer.push_styled(
                    reason,
                    TextStyle {
                        foreground: Some(Rgb::from_hex(prose.palette.text[3])),
                        ..note
                    },
                );
            }
            Picture::Wanted | Picture::Loading => buffer.push_styled(name, note),
        }
    }
}

impl Sidebar {
    pub(crate) fn image_action(&mut self, event: ImageAction, cx: &mut Context<crate::Action>) {
        if self.dock.page != crate::dock::Page::Chat {
            return;
        }
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        let history = &mut thread.reply;
        history.prune_pictures();
        let cards = history.pictures.get_mut();
        match event {
            ImageAction::Source(source) => {
                let Some(card) = active(cards, &source) else {
                    return;
                };
                card.show_source = !card.show_source;
            }
            ImageAction::Load(source) => {
                let Some(card) = active(cards, &source) else {
                    return;
                };
                if card.show_source || !matches!(card.picture, Picture::Blocked) {
                    return;
                }
                card.picture = Picture::Wanted;
            }
        }
        history.invalidate();
        self.reconcile_pictures(cx);
    }

    pub(crate) fn reconcile_pictures(&mut self, cx: &mut Context<crate::Action>) {
        self.discard_stale_attachment(cx);
        let Some(host) = self.layout.pictures.host.clone() else {
            return;
        };
        let pictures = &mut self.layout.pictures;
        if pictures.seen.as_deref() != Some(self.current.as_str()) {
            if pictures.busy {
                cx.cancel(LOADS);
                pictures.busy = false;
            }
            if let Some(previous) = pictures
                .seen
                .replace(self.current.clone())
                .and_then(|id| self.threads.get_mut(&id))
            {
                let cards = previous.reply.pictures.get_mut();
                if !cards.is_empty() {
                    cards.clear();
                    previous.reply.invalidate();
                }
            }
        }
        if pictures.busy || self.dock.page != crate::dock::Page::Chat {
            return;
        }
        let Some(current) = self.threads.get(&self.current) else {
            return;
        };
        current
            .reply
            .snapshot(self.panel.available().then_some(current.key));
        let mut wanted = Vec::new();
        for card in current.reply.pictures.borrow_mut().values_mut() {
            if matches!(card.picture, Picture::Wanted) {
                card.picture = Picture::Loading;
                wanted.push(card.source.clone());
            }
        }
        if wanted.is_empty() {
            return;
        }
        pictures.busy = true;
        cx.latest(LOADS, move || {
            crate::Action::Pictures(
                wanted
                    .into_iter()
                    .map(|source| {
                        let project = Some(source.project.as_str()).filter(|p| !p.is_empty());
                        let bytes = if media_is_remote(&source.src) {
                            host.external_image(&source.src)
                        } else {
                            host.image(&source.src, project)
                        };
                        (source, bytes.map(Arc::from))
                    })
                    .collect(),
            )
        });
    }

    pub(crate) fn pictures_loaded(&mut self, loaded: Loaded, cx: &mut Context<crate::Action>) {
        self.layout.pictures.busy = false;
        if let Some(thread) = self.threads.get_mut(&self.current) {
            let history = &mut thread.reply;
            history.prune_pictures();
            let mut changed = false;
            for (source, bytes) in loaded {
                let Some(card) = active(history.pictures.get_mut(), &source) else {
                    continue;
                };
                if !matches!(card.picture, Picture::Loading) {
                    continue;
                }
                card.picture = match bytes {
                    Ok(bytes) => DocumentImage::new(bytes).map_or_else(
                        || Picture::Failed("Too many images are open.".into()),
                        Picture::Shown,
                    ),
                    Err(reason) => Picture::Failed(reason),
                };
                changed = true;
            }
            if changed {
                history.invalidate();
            }
        }
        self.reconcile_pictures(cx);
    }
}

#[cfg(test)]
#[path = "media/tests.rs"]
mod tests;
