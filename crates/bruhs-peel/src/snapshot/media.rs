use super::{History, Sidebar};
use bruhs_models::logic::rich_response::{
    media_is_remote, response_blocks, ArtifactBlock, MediaBlock, MediaKind, ResponseBlock,
};
use bruhs_ui::text::Prose;
use peel::{Context, DocumentImage, Paragraph, Rgb, TextBuffer, TextDecoration, TextStyle};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

/// Reads response media for the transcript under the desktop's media
/// policy: local files in the thread's project, Bruhs attachments or the
/// managed media store (GPUI `RichStore::capture`).
pub trait MediaHost: Send + Sync {
    /// The encoded bytes of the image at `src`, or why it cannot be shown.
    fn image(&self, src: &str, project: Option<&str>) -> Result<Vec<u8>, String>;

    /// Read a local video, audio file or PDF on explicit request.
    fn media(
        &self,
        _src: &str,
        _project: Option<&str>,
        _kind: MediaKind,
    ) -> Result<Vec<u8>, String> {
        Err("Media previews are unavailable.".into())
    }

    /// Read a WebVTT track. The caller obtains approval for remote addresses
    /// before requesting any of a card's resources.
    fn captions(&self, _src: &str, _project: Option<&str>) -> Result<Vec<u8>, String> {
        Err("Captions are unavailable.".into())
    }

    /// Read a remote video, audio file or PDF after approval for this card.
    fn external_media(&self, _src: &str, _kind: MediaKind) -> Result<Vec<u8>, String> {
        Err("External previews are unavailable.".into())
    }

    /// Read an external image after the user approves its individual preview.
    fn external_image(&self, _src: &str) -> Result<Vec<u8>, String> {
        Err("External previews are unavailable.".into())
    }
}

impl crate::chat::DesktopServices {
    /// Resolve local and explicitly approved remote media for transcript cards.
    #[must_use]
    pub fn with_media(mut self, host: impl MediaHost + 'static) -> Self {
        self.media = Some(Arc::new(host));
        self
    }
}

const SAVE: peel::Key = "response-image-save";

fn download_name(src: &str) -> String {
    use bruhs_models::logic::attachments::{kind_for_name, safe_upload_filename, FileKind};
    let path = src.split(['?', '#']).next().unwrap_or_default();
    let name = safe_upload_filename(path);
    if name.len() <= 160 && kind_for_name(&name) == FileKind::Image {
        name
    } else {
        "image".into()
    }
}

const BOX: u16 = 360;
const GAP: u16 = 8;
const LOADS: peel::Key = "response-media";

enum Picture {
    Closed,
    Media(Payload),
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
#[derive(Clone)]
pub(crate) struct Source {
    at: Position,
    src: String,
    project: String,
    kind: MediaKind,
    poster: Option<String>,
    tracks: Vec<bruhs_models::logic::rich_response::MediaTrack>,
}

#[derive(Clone)]
pub(crate) struct Payload {
    bytes: Arc<[u8]>,
    resources: Option<Arc<peel::MediaResources>>,
    missing: bool,
}

pub(crate) type Loaded = Vec<(Arc<Source>, Result<Payload, String>)>;

pub(super) struct Card {
    owner: Weak<super::StoredMessage>,
    source: Arc<Source>,
    show_source: bool,
    zoomed: bool,
    save_error: Option<String>,
    picture: Picture,
}

#[derive(Clone)]
pub(crate) enum ImageAction {
    Load(Arc<Source>),
    Close(Arc<Source>),
    Zoom(Arc<Source>, bool),
    Source(Arc<Source>),
    Download(Arc<Source>),
    Destination(Arc<Source>, Result<Vec<std::path::PathBuf>, String>),
    Saved(Arc<Source>, Result<(), String>),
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
    use bruhs_models::logic::attachments::{kind_for_name, FileKind};
    if answer.contains("bruhs-media")
        || answer.contains("bruhs-artifact")
        || answer.contains("bruhs-html")
    {
        return true;
    }
    if !answer.contains('[') {
        return false;
    }
    answer.contains("![")
        || answer.contains("]:")
        || answer.lines().any(|line| {
            line.split("](").skip(1).any(|dest| {
                let dest = dest.trim_start();
                if dest.is_empty() || dest.contains('&') {
                    return true;
                }
                let path = dest
                    .split(['?', '#', '>', '"', '\''])
                    .next()
                    .unwrap_or_default();
                matches!(
                    kind_for_name(path.trim_end_matches([')', ' '])),
                    FileKind::Audio | FileKind::Video | FileKind::Pdf
                )
            })
        })
}

impl History {
    pub(super) fn append_artifact(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<crate::Action>>,
        index: usize,
        artifact: &ArtifactBlock,
        note: TextStyle,
    ) {
        buffer.push_styled("Published artifact", note);
        let title = artifact.title.trim();
        if !title.is_empty() {
            buffer.push_styled(" · ", note);
            buffer.push_styled(title, note);
        }
        if !self.widget_controls(
            buffer,
            actions,
            (index, 0),
            if title.is_empty() { "Artifact" } else { title },
            crate::chat::WidgetSource::Artifact(artifact.id.clone()),
            note,
        ) {
            buffer.push_styled("\n", note);
            buffer.push_styled(&artifact.id, note);
        }
    }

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
        let mut choices = self.messages[index].choices(index);
        let blocks = if worth_parsing(answer) {
            response_blocks(answer, false)
        } else {
            Vec::new()
        };
        if blocks
            .iter()
            .all(|b| matches!(b, ResponseBlock::Markdown(_)))
        {
            choices.append(buffer, actions, prose, column, answer);
            return;
        }
        let mut cards = self.pictures.borrow_mut();
        for (i, block) in blocks
            .into_iter()
            .filter(
                |block| !matches!(block, ResponseBlock::Markdown(text) if text.trim().is_empty()),
            )
            .enumerate()
        {
            if i > 0 {
                buffer.push_styled("\n", prose.body);
            }
            buffer.set_paragraph(Some(column));
            match block {
                ResponseBlock::Markdown(text) => {
                    choices.append(buffer, actions, prose, column, &text)
                }
                ResponseBlock::Media(media) => {
                    let at = (index, i);
                    if cards.get(&at).is_some_and(|card| {
                        card.source.src != media.src
                            || card.source.kind != media.kind
                            || card.source.poster != media.poster
                            || card.source.tracks != media.tracks
                    }) {
                        cards.remove(&at);
                    }
                    let card = cards.entry(at).or_insert_with(|| {
                        let source = Arc::new(Source {
                            at,
                            kind: media.kind,
                            src: media.src.clone(),
                            project: self.project_path().to_owned(),
                            poster: media.poster.clone(),
                            tracks: media.tracks.clone(),
                        });
                        Card {
                            owner: Arc::downgrade(&self.messages[index].data),
                            picture: source.initial(),
                            source,
                            show_source: false,
                            zoomed: false,
                            save_error: None,
                        }
                    });
                    card.append(buffer, actions, prose, &media, column, note);
                    if !card.show_source {
                        if let Some(text) = media
                            .transcript
                            .as_deref()
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                        {
                            buffer.set_paragraph(Some(column));
                            buffer.push_styled("\n", note);
                            buffer.push_styled(text, prose.body);
                        }
                    }
                }
                ResponseBlock::Html(html) => {
                    buffer.push_styled(&html.title, note);
                    if self.widget_controls(
                        buffer,
                        actions,
                        (index, i),
                        &html.title,
                        crate::chat::WidgetSource::Html(html.html.clone()),
                        note,
                    ) {
                        continue;
                    }
                    buffer.push_styled(" · HTML source\n", note);
                    let text = html.html.strip_suffix('\n').unwrap_or(&html.html);
                    prose.append_code_block(buffer, Some("html"), text);
                }
                ResponseBlock::Artifact(artifact) => {
                    self.append_artifact(buffer, actions, index, &artifact, note)
                }
                ResponseBlock::Error { source, message } => {
                    let (style, layout) =
                        super::render::error_row(note, Rgb::from_hex(prose.palette.surface[0]));
                    buffer.set_paragraph(Some(layout));
                    buffer.push_styled(&message, style);
                    buffer.push_styled("\n", style);
                    buffer.set_paragraph(Some(column));
                    prose.append_code_block(buffer, None, &source);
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

impl Source {
    fn resources(&self) -> impl Iterator<Item = &str> {
        self.poster
            .as_deref()
            .filter(|_| self.kind == MediaKind::Video)
            .into_iter()
            .chain(
                self.tracks
                    .iter()
                    .filter(|_| matches!(self.kind, MediaKind::Video | MediaKind::Audio))
                    .map(|track| track.src.as_str()),
            )
    }

    fn initial(&self) -> Picture {
        if media_is_remote(&self.src) || self.resources().any(media_is_remote) {
            Picture::Blocked
        } else if self.kind == MediaKind::Image {
            Picture::Wanted
        } else {
            Picture::Closed
        }
    }

    fn addresses(&self, buffer: &mut TextBuffer, style: TextStyle) {
        buffer.push_styled(&self.src, style);
        for src in self.resources() {
            buffer.push_styled("\n", style);
            buffer.push_styled(src, style);
        }
    }

    fn name(&self) -> String {
        use bruhs_models::logic::attachments::{kind_for_name, safe_upload_filename};
        if self.kind == MediaKind::Image {
            return download_name(&self.src);
        }
        let name = safe_upload_filename(self.src.split(['?', '#']).next().unwrap_or_default());
        if name.len() <= 160 && kind_for_name(&name) == self.file_kind() {
            return name;
        }
        match self.kind {
            MediaKind::Video => "video.mp4",
            MediaKind::Audio => "audio.mp3",
            MediaKind::Pdf => "document.pdf",
            MediaKind::Image => "image",
        }
        .into()
    }

    fn file_kind(&self) -> bruhs_models::logic::attachments::FileKind {
        use bruhs_models::logic::attachments::FileKind;
        match self.kind {
            MediaKind::Video => FileKind::Video,
            MediaKind::Audio => FileKind::Audio,
            MediaKind::Pdf => FileKind::Pdf,
            MediaKind::Image => FileKind::Image,
        }
    }

    fn read(&self, host: &dyn MediaHost) -> Result<Payload, String> {
        let project = Some(self.project.as_str()).filter(|p| !p.is_empty());
        let bytes = match (self.kind, media_is_remote(&self.src)) {
            (MediaKind::Image, true) => host.external_image(&self.src),
            (MediaKind::Image, false) => host.image(&self.src, project),
            (kind, true) => host.external_media(&self.src, kind),
            (kind, false) => host.media(&self.src, project, kind),
        }?;
        let mut payload = Payload {
            bytes: bytes.into(),
            resources: None,
            missing: false,
        };
        if !cfg!(target_os = "macos") || self.resources().next().is_none() {
            return Ok(payload);
        }
        let mut resources = peel::MediaResources::default();
        if let Some(src) = self
            .poster
            .as_deref()
            .filter(|_| self.kind == MediaKind::Video)
        {
            let poster = if media_is_remote(src) {
                host.external_image(src)
            } else {
                host.image(src, project)
            };
            match poster {
                Ok(data) if !data.is_empty() && data.len() <= 8 * 1024 * 1024 => {
                    resources.poster = Some(data.into())
                }
                _ => payload.missing = true,
            }
        }
        const MAX_TRACKS: usize = 8;
        payload.missing |= self.tracks.len() > MAX_TRACKS;
        for track in self.tracks.iter().take(MAX_TRACKS) {
            let scope = if media_is_remote(&track.src) {
                None
            } else {
                project
            };
            match host.captions(&track.src, scope) {
                Ok(bytes) if bytes.len() <= 1024 * 1024 => {
                    resources.tracks.push(peel::MediaTrack {
                        bytes: bytes.into(),
                        label: track.label.clone(),
                        kind: track.kind.clone(),
                        language: track.language.clone(),
                    });
                }
                _ => payload.missing = true,
            }
        }
        payload.resources = Some(Arc::new(resources));
        Ok(payload)
    }
}

impl Picture {
    fn bytes(&self) -> Option<Arc<[u8]>> {
        match self {
            Self::Shown(image) => image.bytes(),
            Self::Media(payload) => Some(payload.bytes.clone()),
            _ => None,
        }
    }
}

impl Card {
    fn close(&mut self) {
        self.source = Arc::new((*self.source).clone());
        self.picture = self.source.initial();
        self.show_source = false;
        self.zoomed = false;
        self.save_error = None;
    }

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
        if matches!(self.picture, Picture::Shown(_) | Picture::Media(_)) {
            buffer.push_styled("  ", note);
            link(
                buffer,
                "Download",
                ImageAction::Download(self.source.clone()),
            );
        }
        if cfg!(target_os = "macos")
            && !self.show_source
            && matches!(self.picture, Picture::Shown(_))
        {
            buffer.push_styled("  ", note);
            link(
                buffer,
                if self.zoomed { "Fit" } else { "Zoom" },
                ImageAction::Zoom(self.source.clone(), !self.zoomed),
            );
        }
        if matches!(self.picture, Picture::Media(_)) {
            buffer.push_styled("  ", note);
            link(
                buffer,
                "Close preview",
                ImageAction::Close(self.source.clone()),
            );
        }
        if let Some(error) = &self.save_error {
            buffer.push_styled("\n", note);
            buffer.push_styled(error, note);
        }
        buffer.push_styled("\n", note);
        if self.show_source {
            self.source.addresses(buffer, prose.body);
            return;
        }
        match &self.picture {
            Picture::Closed => {
                buffer.push_styled(name, note);
                buffer.push_styled("  ", note);
                let label = match media.kind {
                    _ if !cfg!(target_os = "macos") => "Load for download",
                    MediaKind::Video => "Show video",
                    MediaKind::Audio => "Show audio",
                    MediaKind::Pdf => "View PDF",
                    MediaKind::Image => "Show image",
                };
                link(buffer, label, ImageAction::Load(self.source.clone()));
            }
            Picture::Media(payload) => {
                use bruhs_models::logic::attachments::mime_for;
                if payload.missing {
                    buffer.push_styled("Some captions or the poster could not be loaded.\n", note);
                }
                if cfg!(target_os = "macos") {
                    let height = match media.kind {
                        MediaKind::Audio => 56,
                        MediaKind::Pdf => 480,
                        _ => BOX,
                    };
                    buffer.push_media(
                        name,
                        note,
                        peel::DocumentMedia {
                            bytes: payload.bytes.clone(),
                            resources: payload.resources.clone(),
                            mime: mime_for(self.source.file_kind(), &self.source.name()),
                            height,
                            gap: GAP,
                        },
                    );
                } else {
                    buffer.push_styled(name, note);
                }
            }
            Picture::Blocked => {
                buffer.push_styled(name, note);
                buffer.push_styled("\n", note);
                self.source.addresses(buffer, note);
                buffer.push_styled("\n", note);
                link(
                    buffer,
                    "Load external media",
                    ImageAction::Load(self.source.clone()),
                );
            }
            Picture::Shown(image) if self.zoomed => {
                let mime = bruhs_models::logic::attachments::mime_for(
                    self.source.file_kind(),
                    &self.source.name(),
                );
                buffer.push_zoomed_image(name, note, *image, mime, BOX, GAP);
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
        let source = match &event {
            ImageAction::Source(source)
            | ImageAction::Zoom(source, _)
            | ImageAction::Close(source)
            | ImageAction::Load(source)
            | ImageAction::Download(source)
            | ImageAction::Destination(source, _)
            | ImageAction::Saved(source, _) => source,
        };
        let Some(card) = active(history.pictures.get_mut(), source) else {
            return;
        };
        match event {
            ImageAction::Download(source) => {
                if !matches!(card.picture, Picture::Shown(_) | Picture::Media(_)) {
                    return;
                }
                let name = source.name();
                if cx.save_file(name, move |paths| {
                    crate::Action::Image(ImageAction::Destination(
                        source,
                        paths.map_err(|e| e.to_string()),
                    ))
                }) {
                    if card.save_error.take().is_none() {
                        return;
                    }
                } else {
                    card.save_error = Some("The save dialog is unavailable.".into());
                }
            }
            ImageAction::Destination(source, paths) => {
                let Some(bytes) = card.picture.bytes() else {
                    return;
                };
                card.save_error = Some(match paths {
                    Ok(mut paths) => {
                        let Some(path) = paths.pop() else { return };
                        if cx.submit(SAVE, move || {
                            let result = crate::workspace_copy::install(&path, &bytes, false)
                                .map_err(|error| error.to_string());
                            crate::Action::Image(ImageAction::Saved(source, result))
                        }) {
                            return;
                        }
                        "Another file is being saved.".into()
                    }
                    Err(error) => error,
                });
            }
            ImageAction::Saved(_, result) => match result {
                Ok(()) => {
                    cx.announce(if card.source.kind == MediaKind::Image {
                        "Image saved."
                    } else {
                        "Media saved."
                    });
                    if card.save_error.take().is_none() {
                        return;
                    }
                }
                Err(error) => card.save_error = Some(format!("Could not save media: {error}")),
            },
            ImageAction::Zoom(_, zoomed) => {
                if card.show_source
                    || card.zoomed == zoomed
                    || !matches!(card.picture, Picture::Shown(_))
                {
                    return;
                }
                if zoomed {
                    for other in history.pictures.get_mut().values_mut() {
                        other.zoomed = Arc::ptr_eq(&other.source, source);
                    }
                } else {
                    card.zoomed = false;
                }
                history.invalidate();
                return;
            }
            ImageAction::Source(_) => {
                card.zoomed = false;
                card.show_source = !card.show_source;
                card.save_error = None;
            }
            ImageAction::Close(_) => {
                if !matches!(card.picture, Picture::Media(_)) {
                    return;
                }
                card.close();
            }
            ImageAction::Load(source) => {
                if card.show_source || !matches!(card.picture, Picture::Blocked | Picture::Closed) {
                    return;
                }
                card.picture = Picture::Wanted;
                if source.kind != MediaKind::Image {
                    for other in history.pictures.get_mut().values_mut() {
                        if other.source.kind != MediaKind::Image
                            && !Arc::ptr_eq(&other.source, &source)
                            && matches!(
                                other.picture,
                                Picture::Media(_) | Picture::Loading | Picture::Wanted
                            )
                        {
                            other.close();
                        }
                    }
                    history.invalidate();
                    self.reconcile_pictures(cx);
                    return;
                }
            }
        }
        if let Some(error) = &card.save_error {
            cx.announce(error);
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
                        let bytes = source.read(host.as_ref());
                        (source, bytes)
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
                    Ok(payload) if source.kind != MediaKind::Image => Picture::Media(payload),
                    Ok(payload) => DocumentImage::new(payload.bytes).map_or_else(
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
