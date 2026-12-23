use super::{TextBuffer, TextSnapshot, TextStyle};
use std::{cell::Ref, ops::Range, sync::Arc};

/// A WebVTT text track supplied alongside an audio or video preview.
#[derive(Clone)]
pub struct MediaTrack {
    pub bytes: Arc<[u8]>,
    pub kind: String,
    pub language: String,
    pub label: String,
}

/// Optional preview resources provided by the same caller as the primary bytes.
#[derive(Default)]
pub struct MediaResources {
    pub poster: Option<Arc<[u8]>>,
    pub tracks: Vec<MediaTrack>,
}

/// A document preview below a selectable caption. Hosts receive only the
/// bytes supplied here and never have to resolve a URL or a filesystem path.
#[derive(Clone)]
pub struct DocumentMedia {
    pub bytes: Arc<[u8]>,
    pub mime: &'static str,
    pub resources: Option<Arc<MediaResources>>,
    pub height: u16,
    pub gap: u16,
}

/// How the host presents a document attachment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaPresentation {
    Preview,
    Zoom(crate::DocumentImage),
    /// A trusted shell mounted for one control and one unique session.
    Widget(crate::Key, u64),
}

/// The caption and column of a preview in a particular document revision.
#[derive(Clone)]
pub struct MediaAnchor {
    pub utf16: Range<usize>,
    pub inset: u16,
    pub end_inset: u16,
    pub media: DocumentMedia,
    pub presentation: MediaPresentation,
    pub accessible_name: Option<Arc<str>>,
    pub(crate) request_state: bool,
}

impl TextBuffer {
    /// Append a caption and reserve space for a media control below it.
    /// The caption stays in the document's copy, search and selection ranges.
    pub fn push_media(&mut self, caption: &str, style: TextStyle, media: DocumentMedia) {
        self.push_preview(caption, style, media, MediaPresentation::Preview, None);
    }

    /// Mount a trusted UTF-8 HTML shell in an ephemeral WebKit view.
    /// Only the main frame can message the named control. Use a fresh session
    /// on every open. The shell must set its own restrictive content policy
    /// and confine all untrusted HTML to a sandboxed, opaque-origin iframe.
    pub fn push_widget(
        &mut self,
        caption: &str,
        style: TextStyle,
        media: DocumentMedia,
        control: crate::Key,
        session: u64,
        accessible_name: &str,
    ) {
        self.push_preview(
            caption,
            style,
            media,
            MediaPresentation::Widget(control, session),
            Some(Arc::from(accessible_name)),
        );
    }

    /// Ask a live widget to report its state before replacing the document.
    /// AppKit dispatches one `peel-request-state` event to the trusted shell
    /// for the session, even if the document is laid out again while waiting.
    pub fn request_widget_state(&mut self, control: crate::Key, session: u64) {
        let target = MediaPresentation::Widget(control, session);
        if let Some(anchor) = self
            .0
            .borrow_mut()
            .media
            .iter_mut()
            .rev()
            .find(|anchor| anchor.presentation == target)
        {
            anchor.request_state = true;
        }
    }

    /// Reserve a pannable image viewport on AppKit using the same registration
    /// as the fitted image. Keep the image registered while the preview is open.
    pub fn push_zoomed_image(
        &mut self,
        caption: &str,
        style: TextStyle,
        image: crate::DocumentImage,
        mime: &'static str,
        height: u16,
        gap: u16,
    ) {
        let Some(bytes) = image.bytes() else {
            self.push_styled(caption, style);
            return;
        };
        self.push_preview(
            caption,
            style,
            DocumentMedia {
                bytes,
                mime,
                resources: None,
                height,
                gap,
            },
            MediaPresentation::Zoom(image),
            None,
        );
    }

    fn push_preview(
        &mut self,
        caption: &str,
        style: TextStyle,
        media: DocumentMedia,
        presentation: MediaPresentation,
        accessible_name: Option<Arc<str>>,
    ) {
        if caption.is_empty() {
            return;
        }
        let original = self.0.borrow().paragraph;
        let mut column = original.unwrap_or_default();
        column.after = column
            .after
            .saturating_add(media.height)
            .saturating_add(media.gap.saturating_mul(2));
        self.set_paragraph(Some(column));
        let start = self.snapshot().utf16_len();
        self.push_styled(caption, style);
        self.set_paragraph(original);
        let mut data = self.0.borrow_mut();
        let end = data.utf16;
        data.media.push(MediaAnchor {
            utf16: start..end,
            inset: column.inset,
            end_inset: column.end_inset,
            media,
            presentation,
            accessible_name,
            request_state: false,
        });
    }
}

impl TextSnapshot {
    #[cfg(any(
        test,
        all(target_os = "macos", feature = "webview", feature = "native")
    ))]
    pub(crate) fn has_media_since(&self, from: usize) -> bool {
        let data = self.data.borrow();
        let cursor = data.media.partition_point(|a| a.utf16.start < from);
        data.media
            .get(cursor)
            .is_some_and(|a| a.utf16.end <= self.units)
            || data.pending.as_ref().is_some_and(|p| {
                self.units > data.utf16 && p.has_media_since(from.saturating_sub(data.utf16))
            })
    }

    /// All previews in the visible prefix, with offsets relative to this snapshot.
    pub fn media(&self) -> Ref<'_, [MediaAnchor]> {
        let data = self.data.borrow();
        if data.media.is_empty()
            && data
                .pending
                .as_ref()
                .is_none_or(|p| p.data.borrow().media.is_empty())
        {
            return Ref::map(data, |_| &[][..]);
        }
        drop(data);
        self.materialize();
        Ref::map(self.data.borrow(), |data| {
            let end = data.media.partition_point(|a| a.utf16.end <= self.units);
            &data.media[..end]
        })
    }
}

#[cfg(test)]
mod tests;
