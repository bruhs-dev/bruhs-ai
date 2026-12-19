use super::{History, Sidebar};
use bruhs_models::logic::rich_response::{response_blocks, MediaBlock, MediaKind, ResponseBlock};
use bruhs_ui::text::{document::parse_markdown, Prose};
use peel::{Context, DocumentImage, Paragraph, Rgb, TextBuffer, TextDecoration, TextStyle};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// Reads response images for the transcript under the desktop's media
/// policy: local files in the thread's project, Bruhs attachments or the
/// managed media store (GPUI `RichStore::capture`).
pub trait MediaHost: Send + Sync {
    /// The encoded bytes of the image at `src`, or why it cannot be shown.
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String>;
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

#[derive(Clone)]
enum Picture {
    Wanted,
    Loading,
    Shown(DocumentImage),
    Failed(String),
}

type Source = (String, String);
pub(crate) type Loaded = Vec<(Source, Result<Arc<[u8]>, String>)>;

thread_local! {
    static PICTURES: RefCell<HashMap<Source, Picture>> = RefCell::default();
}

fn picture(source: &Source) -> Picture {
    PICTURES.with_borrow_mut(|pictures| {
        pictures
            .entry(source.clone())
            .or_insert(Picture::Wanted)
            .clone()
    })
}

fn take_wanted() -> Vec<Source> {
    PICTURES.with_borrow_mut(|pictures| {
        let mut wanted = Vec::new();
        for (source, state) in pictures.iter_mut() {
            if matches!(state, Picture::Wanted) {
                *state = Picture::Loading;
                wanted.push(source.clone());
            }
        }
        wanted.sort();
        wanted
    })
}

fn forget_pictures() {
    PICTURES.with_borrow_mut(|pictures| {
        pictures.retain(|_, state| match state {
            Picture::Loading => true,
            Picture::Shown(image) => {
                image.release();
                false
            }
            Picture::Wanted | Picture::Failed(_) => false,
        });
    });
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

fn worth_parsing(answer: &str) -> bool {
    answer.contains("bruhs-media") || answer.contains("![")
}

impl History {
    pub(super) fn append_answer(
        &self,
        buffer: &mut TextBuffer,
        prose: &Prose,
        answer: &str,
        column: Paragraph,
        note: TextStyle,
    ) {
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
        self.pictured.set(true);
        for (i, block) in blocks.into_iter().enumerate() {
            if i > 0 {
                buffer.push_styled("\n", prose.body);
            }
            buffer.set_paragraph(Some(column));
            match block {
                ResponseBlock::Markdown(text) => prose.append(buffer, &parse_markdown(&text)),
                ResponseBlock::Media(media) if media.kind == MediaKind::Image => {
                    self.append_picture(buffer, prose, &media, column, note);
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

    fn append_picture(
        &self,
        buffer: &mut TextBuffer,
        prose: &Prose,
        media: &MediaBlock,
        column: Paragraph,
        note: TextStyle,
    ) {
        let fill = prose.layout.map(|layout| layout.code.fill);
        let source = (self.project_path().to_owned(), media.src.clone());
        let name = caption(media);
        match picture(&source) {
            Picture::Shown(image) => {
                buffer.set_paragraph(Some(Paragraph {
                    after: GAP + BOX + GAP,
                    decoration: Some(TextDecoration::Image {
                        image,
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
                    &reason,
                    TextStyle {
                        foreground: Some(Rgb::from_hex(prose.palette.text[3])),
                        ..note
                    },
                );
            }
            Picture::Wanted | Picture::Loading => buffer.push_styled(name, note),
        }
    }

    pub(super) fn refresh_pictures(&mut self) {
        if self.pictured.replace(false) {
            self.invalidate();
        }
    }
}

impl Sidebar {
    pub(crate) fn reconcile_pictures(&mut self, cx: &mut Context<crate::Action>) {
        self.discard_stale_attachment(cx);
        let Some(host) = self.layout.pictures.host.clone() else {
            return;
        };
        if self.layout.pictures.seen.as_deref() != Some(self.current.as_str())
            && self
                .layout
                .pictures
                .seen
                .replace(self.current.clone())
                .is_some()
        {
            forget_pictures();
            for thread in self.threads.values_mut() {
                thread.reply.refresh_pictures();
            }
        }
        if self.layout.pictures.busy || self.dock.page != crate::dock::Page::Chat {
            return;
        }
        let owner = self.panel.available();
        let Some(current) = self.threads.get(&self.current) else {
            return;
        };
        current.reply.snapshot(owner.then_some(current.key));
        let wanted = take_wanted();
        if wanted.is_empty() {
            return;
        }
        self.layout.pictures.busy = true;
        cx.latest(LOADS, move || {
            crate::Action::Pictures(
                wanted
                    .into_iter()
                    .map(|source| {
                        let project = Some(source.0.as_str()).filter(|p| !p.is_empty());
                        let bytes = host.image(&source.1, project).map(Arc::from);
                        (source, bytes)
                    })
                    .collect(),
            )
        });
    }

    pub(crate) fn pictures_loaded(&mut self, loaded: Loaded, cx: &mut Context<crate::Action>) {
        self.layout.pictures.busy = false;
        PICTURES.with_borrow_mut(|pictures| {
            for (source, bytes) in loaded {
                let state = match bytes {
                    Ok(bytes) => DocumentImage::new(bytes).map_or_else(
                        || Picture::Failed("Too many images are open.".into()),
                        Picture::Shown,
                    ),
                    Err(reason) => Picture::Failed(reason),
                };
                pictures.insert(source, state);
            }
        });
        for thread in self.threads.values_mut() {
            thread.reply.refresh_pictures();
        }
        self.reconcile_pictures(cx);
    }
}

#[cfg(test)]
#[path = "media/tests.rs"]
mod tests;
