use crate::{DocumentMedia, Rgb, TextSnapshot};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::ProtocolObject, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{NSAccessibility, NSTextView};
use objc2_foundation::{
    MainThreadMarker, NSData, NSDataBase64EncodingOptions, NSMutableString, NSObject,
    NSObjectProtocol, NSRect, NSString, NSURL,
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
pub(super) struct Previews(RefCell<Vec<Player>>);

struct Player {
    _navigation: Retained<Navigation>,
    view: Retained<WKWebView>,
    mime: &'static str,
    bytes: Arc<[u8]>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
        // SAFETY: The view belongs to this main-thread document. Replacing its page ends playback.
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.view
                .loadHTMLString_baseURL(&NSString::from_str(""), None);
        }
    }
}

impl Player {
    fn new(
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
        Some(Self {
            view,
            _navigation: navigation,
            mime: media.mime,
            bytes: media.bytes.clone(),
        })
    }
}

impl Previews {
    pub(super) fn sync(&self, view: &NSTextView, next: &TextSnapshot, fill: Option<Rgb>) {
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
                player.mime == media.mime && Arc::ptr_eq(&player.bytes, &media.bytes)
            }) {
                old.swap_remove(i)
            } else {
                let Some(player) = Player::new(view.mtm(), frame, media, fill) else {
                    continue;
                };
                view.addSubview(&player.view);
                player
            };
            let name = view
                .string()
                .substringWithRange(objc2_foundation::NSRange::new(
                    anchor.utf16.start,
                    anchor.utf16.len(),
                ));
            player.view.setAccessibilityLabel(Some(&name));
            if player.view.frame() != frame {
                player.view.setFrame(frame);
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
        r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; media-src data:; base-uri 'none'; form-action 'none'"><style>html{{color-scheme:light dark;background:{background}}}body{{margin:0;overflow:hidden}}audio,video{{width:100%;height:100vh;border:0;display:block}}</style><{tag} {attributes} src="data:{};base64,"#,
        media.mime
    ));
    let encoded = NSData::with_bytes(&media.bytes)
        .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty());
    html.appendString(&encoded);
    html.appendString(&NSString::from_str(&format!("\"></{tag}>")));
    Some(html.into_super())
}
