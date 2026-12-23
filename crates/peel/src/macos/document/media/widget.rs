use super::*;
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController};

struct Route {
    key: crate::Key,
    id: u64,
    opened: Cell<bool>,
    child: Cell<bool>,
}

define_class!(
    // SAFETY: Each bridge serves a single main-thread WebKit configuration and has no superclass invariants beyond NSObject.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelDocumentWidgetBridge"]
    #[ivars=Route]
    struct Bridge;

    // SAFETY: Inherited from NSObject.
    unsafe impl NSObjectProtocol for Bridge {}

    // SAFETY: WebKit invokes the delegate on the main thread. Each decision handler runs exactly once.
    unsafe impl WKNavigationDelegate for Bridge {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let route = self.ivars();
            // SAFETY: The delegate call keeps the action and its target frame alive during inspection.
            let allow = unsafe {
                let url = action
                    .request()
                    .URL()
                    .and_then(|url| url.absoluteString())
                    .map(|url| url.to_string());
                action.targetFrame().is_some_and(|frame| {
                    if frame.isMainFrame() {
                        url.as_deref() == Some("about:blank") && !route.opened.replace(true)
                    } else {
                        url.as_deref() == Some("about:srcdoc")
                            && route.opened.get()
                            && !route.child.replace(true)
                    }
                })
            };
            decide.call((if allow {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
    }

    // SAFETY: WebKit owns these callback arguments during synchronous delivery on the main thread.
    unsafe impl WKScriptMessageHandler for Bridge {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        unsafe fn message(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: Only the trusted outer frame of this private controller may post string packets.
            let body = unsafe {
                if !message.frameInfo().isMainFrame() || !self.ivars().opened.get() {
                    return;
                }
                message.body()
            };
            let Ok(packet) = body.downcast::<NSString>() else {
                return;
            };
            if packet.length() <= crate::runtime::MAX_WIDGET_PACKET {
                let route = self.ivars();
                crate::macos::send(crate::macos::Event::Input(
                    route.key,
                    crate::Input::Widget(route.id, packet.to_string()),
                ));
            }
        }
    }
);

pub(super) struct Page {
    pub(super) view: Retained<WKWebView>,
    controller: Retained<WKUserContentController>,
    requested: Cell<bool>,
}

impl Page {
    pub(super) fn request_state(&self) {
        if self.requested.replace(true) {
            return;
        }
        let script = NSString::from_str("window.dispatchEvent(new Event('peel-request-state'))");
        // SAFETY: The main-thread widget only receives a fixed event in its trusted outer frame.
        unsafe {
            self.view
                .evaluateJavaScript_completionHandler(&script, None)
        };
    }

    pub(super) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        media: &DocumentMedia,
        key: crate::Key,
        id: u64,
    ) -> Option<Self> {
        if media.mime != "text/html" {
            return None;
        }
        let html = NSString::from_str(std::str::from_utf8(&media.bytes).ok()?);
        let this = Bridge::alloc(mtm).set_ivars(Route {
            key,
            id,
            opened: Cell::new(false),
            child: Cell::new(false),
        });
        // SAFETY: This private, nonpersistent configuration retains the handler until the page is disconnected in Drop.
        unsafe {
            let bridge: Retained<Bridge> = msg_send![super(this), init];
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
            config.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::all());
            let controller = config.userContentController();
            controller.addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*bridge),
                &NSString::from_str("peel"),
            );
            let view =
                WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config);
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*bridge)));
            view.loadHTMLString_baseURL(&html, None);
            Some(Self {
                view,
                controller,
                requested: Cell::new(false),
            })
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: This controller and its handler are exclusive to this detached web view.
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.controller
                .removeScriptMessageHandlerForName(&NSString::from_str("peel"));
        }
    }
}
