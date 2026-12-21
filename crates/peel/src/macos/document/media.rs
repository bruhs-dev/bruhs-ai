mod widget;
use crate::{DocumentMedia, MediaPresentation, Rgb, TextSnapshot};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{
    NSAccessibility, NSImageScaling, NSImageView, NSScrollView, NSTextView, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSData, NSDataBase64EncodingOptions, NSMutableString, NSObject,
    NSObjectProtocol, NSPoint, NSRect, NSString, NSURL,
};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

define_class!(
    // SAFETY: WebKit calls this delegate on the main thread of its owning preview.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelPreviewNavigation"]
    #[ivars=Cell<bool>]
    struct Navigation;

    // SAFETY: Inherited from NSObject.
    unsafe impl NSObjectProtocol for Navigation {}

    // SAFETY: Only the initial in-memory load is allowed. Each callback is answered synchronously once.
    unsafe impl WKNavigationDelegate for Navigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _: &WKWebView, _: &WKNavigationAction, decide: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
            decide.call((if self.ivars().replace(true) {
                WKNavigationActionPolicy::Cancel
            } else {
                WKNavigationActionPolicy::Allow
            },));
        }
    }
);

#[derive(Default)]
pub(super) struct Previews(RefCell<Vec<Player>>, Cell<bool>);

enum Surface {
    Browser {
        _navigation: Retained<Navigation>,
        view: Retained<WKWebView>,
    },
    Image(Retained<NSScrollView>),
    Widget(widget::Page),
}

impl Surface {
    fn view(&self) -> &NSView {
        match self {
            Self::Browser { view, .. } => view,
            Self::Image(scroll) => scroll,
            Self::Widget(page) => &page.view,
        }
    }

    fn zoom(mtm: MainThreadMarker, frame: NSRect, image: crate::DocumentImage) -> Option<Self> {
        let picture = super::super::decoration::picture(image.index())?;
        let page = NSImageView::new(mtm);
        page.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        page.setImage(Some(&picture));
        page.setFrameSize(frame.size);
        let scroll = NSScrollView::new(mtm);
        scroll.setFrame(frame);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&page));
        scroll.setAllowsMagnification(true);
        scroll.setMinMagnification(1.);
        scroll.setMaxMagnification(16.);
        scroll.setMagnification_centeredAtPoint(
            2.,
            NSPoint::new(frame.size.width / 2., frame.size.height / 2.),
        );
        Some(Self::Image(scroll))
    }
}

struct Player {
    surface: Surface,
    presentation: MediaPresentation,
    mime: &'static str,
    bytes: Arc<[u8]>,
    resources: Option<Arc<crate::MediaResources>>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.surface.view().removeFromSuperview();
        let Surface::Browser { view, .. } = &self.surface else {
            return;
        };
        // SAFETY: The view belongs to this main-thread document. Replacing its page ends playback.
        unsafe {
            view.stopLoading();
            view.setNavigationDelegate(None);
            view.loadHTMLString_baseURL(&NSString::from_str(""), None);
        }
    }
}

impl Player {
    fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        anchor: &crate::MediaAnchor,
        fill: Option<Rgb>,
    ) -> Option<Self> {
        let media = &anchor.media;
        let surface = match anchor.presentation {
            MediaPresentation::Zoom(image) => Surface::zoom(mtm, frame, image)?,
            MediaPresentation::Preview => Surface::browser(mtm, frame, media, fill)?,
            MediaPresentation::Widget(key, id) => {
                Surface::Widget(widget::Page::new(mtm, frame, media, key, id)?)
            }
        };
        Some(Self {
            surface,
            presentation: anchor.presentation,
            mime: media.mime,
            bytes: media.bytes.clone(),
            resources: media.resources.clone(),
        })
    }
}

impl Surface {
    fn browser(
        mtm: MainThreadMarker,
        frame: NSRect,
        media: &DocumentMedia,
        fill: Option<Rgb>,
    ) -> Option<Self> {
        let this = Navigation::alloc(mtm).set_ivars(Cell::new(false));
        // SAFETY: The main-thread delegate stays alive until the browser detaches in Drop.
        let navigation: Retained<Navigation> = unsafe { msg_send![super(this), init] };
        // SAFETY: The browser only receives in-memory bytes and a fixed document template.
        let view = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            config.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::all());
            config
                .defaultWebpagePreferences()
                .setAllowsContentJavaScript(false);
            let browser =
                WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config);
            browser.setNavigationDelegate(Some(ProtocolObject::from_ref(&*navigation)));
            if let Some(rgb) = fill {
                browser.setUnderPageBackgroundColor(Some(&super::color(rgb)));
            }
            if media.mime == "application/pdf" && media.bytes.starts_with(b"%PDF-") {
                browser.loadData_MIMEType_characterEncodingName_baseURL(
                    &NSData::with_bytes(&media.bytes),
                    &NSString::from_str("application/pdf"),
                    &NSString::from_str(""),
                    &*NSURL::URLWithString(&NSString::from_str("about:blank"))?,
                );
            } else {
                let html = page(media, fill)?;
                browser.loadHTMLString_baseURL(&html, None);
            }
            browser
        };
        Some(Self::Browser {
            view,
            _navigation: navigation,
        })
    }
}

impl Previews {
    pub(super) fn needs_layout(&self) -> bool {
        self.1.get()
    }

    pub(super) fn adopt_widgets(&self, source: &Self, next: &TextSnapshot) {
        if source.0.borrow().is_empty() {
            return;
        }
        let mut from = source.0.borrow_mut();
        for anchor in next.media().iter() {
            if !matches!(anchor.presentation, MediaPresentation::Widget(..)) {
                continue;
            }
            if let Some(i) = from.iter().position(|player| {
                player.presentation == anchor.presentation
                    && Arc::ptr_eq(&player.bytes, &anchor.media.bytes)
            }) {
                self.0.borrow_mut().push(from.swap_remove(i));
                self.1.set(true);
                source.1.set(true);
            }
        }
    }

    pub(super) fn sync(&self, view: &NSTextView, next: &TextSnapshot, fill: Option<Rgb>) {
        self.1.set(false);
        let anchors = next.media();
        let mut old = std::mem::take(&mut *self.0.borrow_mut());
        if anchors.is_empty() {
            return;
        }
        let mut mounted = Vec::with_capacity(anchors.len());
        for anchor in anchors.iter() {
            let Some(frame) = super::super::decoration::media_frame(view, anchor) else {
                continue;
            };
            let media = &anchor.media;
            let player = if let Some(i) = old.iter().position(|player| {
                player.presentation == anchor.presentation
                    && player.mime == media.mime
                    && Arc::ptr_eq(&player.bytes, &media.bytes)
                    && match (&player.resources, &media.resources) {
                        (None, None) => true,
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    }
            }) {
                old.swap_remove(i)
            } else {
                let Some(player) = Player::new(view.mtm(), frame, anchor, fill) else {
                    continue;
                };
                player
            };
            let name = match anchor.accessible_name.as_deref() {
                Some(name) => NSString::from_str(name),
                None => view
                    .string()
                    .substringWithRange(objc2_foundation::NSRange::new(
                        anchor.utf16.start,
                        anchor.utf16.len(),
                    )),
            };
            let mounted_view = player.surface.view();
            if !mounted_view.isDescendantOf(view) {
                view.addSubview(mounted_view);
            }
            mounted_view.setAccessibilityLabel(Some(&name));
            if mounted_view.frame() != frame {
                let resized = mounted_view.frame().size != frame.size;
                mounted_view.setFrame(frame);
                if let Surface::Image(scroll) = &player.surface {
                    if let Some(page) = scroll.documentView().filter(|_| resized) {
                        page.setFrameSize(frame.size);
                    }
                }
            }
            if anchor.request_state {
                if let Surface::Widget(page) = &player.surface {
                    page.request_state();
                }
            }
            mounted.push(player);
        }
        *self.0.borrow_mut() = mounted;
    }
}

fn page(media: &DocumentMedia, fill: Option<Rgb>) -> Option<Retained<NSString>> {
    let (tag, attributes) = match media.mime {
        "audio/mpeg" | "audio/ogg" | "audio/aac" | "audio/mp4" | "audio/wav" | "audio/flac" => {
            ("audio", "controls preload=metadata")
        }
        "video/mp4" | "video/webm" | "video/ogg" | "video/quicktime" => {
            ("video", "controls playsinline preload=metadata")
        }
        _ => return None,
    };
    let background = fill.map_or_else(
        || "Canvas".to_owned(),
        |Rgb(r, g, b)| format!("rgb({r},{g},{b})"),
    );
    let html = NSMutableString::from_str(&format!(
        r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; media-src data:; img-src data:; base-uri 'none'; form-action 'none'"><style>html{{color-scheme:light dark;background:{background}}}body{{margin:0;overflow:hidden}}audio,video{{width:100%;height:100vh;border:0;display:block}}</style><{tag} {attributes} src="data:{};base64,"#,
        media.mime
    ));
    append_data(&html, &media.bytes);
    html.appendString(&NSString::from_str("\""));
    if let Some(resources) = &media.resources {
        if let Some(bytes) = &resources.poster {
            if let Some(mime) = poster_type(bytes) {
                html.appendString(&NSString::from_str(&format!(
                    " poster=\"data:{mime};base64,"
                )));
                append_data(&html, bytes);
                html.appendString(&NSString::from_str("\""));
            }
        }
    }
    html.appendString(&NSString::from_str(">"));
    if let Some(resources) = &media.resources {
        for track in &resources.tracks {
            let attr = |text: &str| {
                text.replace('&', "&amp;")
                    .replace('"', "&quot;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            };
            html.appendString(&NSString::from_str(&format!(
                r#"<track kind="{}" srclang="{}" label="{}" src="data:text/vtt;base64,"#,
                attr(&track.kind),
                attr(&track.language),
                attr(&track.label)
            )));
            append_data(&html, &track.bytes);
            html.appendString(&NSString::from_str("\">"));
        }
    }
    html.appendString(&NSString::from_str(&format!("</{tag}>")));
    Some(html.into_super())
}

fn append_data(html: &NSMutableString, bytes: &[u8]) {
    let encoded = NSData::with_bytes(bytes)
        .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty());
    html.appendString(&encoded);
}

fn poster_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [137, 80, 78, 71, 13, 10, 26, 10, ..] => Some("image/png"),
        [255, 216, 255, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}
