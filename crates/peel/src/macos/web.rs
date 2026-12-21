use crate::{WebAppearance, WebSession};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSView,
};
use objc2_foundation::{MainThreadMarker, NSRect, NSString, NSURLRequest, NSURL, NSUUID};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

#[cfg(test)]
mod tests;

fn profile_uuid(id: [u8; 16]) -> Retained<NSUUID> {
    let hex = format!("{:032x}", u128::from_be_bytes(id));
    let value = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    NSUUID::from_string(&NSString::from_str(&value)).expect("canonical profile UUID")
}

#[derive(Clone, Default)]
pub(crate) struct NativePage(Rc<OnceCell<Page>>);

struct Page {
    view: Retained<WKWebView>,
    retired: Cell<bool>,
    appearance: Cell<WebAppearance>,
    requested: RefCell<Option<(String, u64)>>,
}

impl WebSession {
    pub(super) fn mount(&self, mtm: MainThreadMarker) {
        self.native.0.get_or_init(|| {
            // SAFETY: Configuration and the native view belong to this AppKit thread.
            let config = unsafe { WKWebViewConfiguration::new(mtm) };
            if let Some(id) = self.options().profile {
                // SAFETY: WebSession::new requires macOS 14+ and a nonzero identifier.
                unsafe {
                    let store = WKWebsiteDataStore::dataStoreForIdentifier(&profile_uuid(id), mtm);
                    config.setWebsiteDataStore(&store);
                }
            }
            // SAFETY: The session selects its fixed store before WebKit copies this configuration.
            let view = unsafe {
                WKWebView::initWithFrame_configuration(
                    WKWebView::alloc(mtm),
                    NSRect::default(),
                    &config,
                )
            };
            Page {
                view,
                retired: Cell::new(false),
                appearance: Cell::new(WebAppearance::System),
                requested: RefCell::new(None),
            }
        });
    }

    pub(super) fn place(&self, mut frame: NSRect) {
        let page = self.native.0.get().expect("mounted web view");
        if page.appearance.replace(self.options().appearance) != self.options().appearance {
            let appearance = match self.options().appearance {
                WebAppearance::System => None,
                WebAppearance::Light => {
                    // SAFETY: Both appearance names are process-lifetime AppKit constants.
                    NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua })
                }
                WebAppearance::Dark => {
                    // SAFETY: Dark Aqua is available on all supported macOS releases.
                    NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
                }
            };
            page.view.setAppearance(appearance.as_deref());
        }
        let mut zoom = f64::from(self.options().zoom_percent) / 100.;
        if let Some((w, h)) = self.options().viewport {
            let (w, h) = (f64::from(w), f64::from(h));
            let scale = (frame.size.width / w).min(frame.size.height / h).max(0.);
            frame.origin.x += (frame.size.width - w * scale) / 2.;
            frame.origin.y += (frame.size.height - h * scale) / 2.;
            frame.size.width = w * scale;
            frame.size.height = h * scale;
            zoom *= scale;
        }
        if page.view.frame() != frame {
            page.view.setFrame(frame);
        }
        // SAFETY: The mounted page stays on its AppKit thread and receives a positive finite zoom.
        unsafe {
            if zoom > 0. && zoom.is_finite() && (page.view.pageZoom() - zoom).abs() > 0.000001 {
                page.view.setPageZoom(zoom);
            }
        }
    }

    /// Discard this session's covered page when switching profiles in a dialog.
    pub fn retire(&self) {
        if let Some(page) = self.native.0.get() {
            page.retired.set(true);
        }
    }

    pub(super) fn retired(&self) -> bool {
        self.native.0.get().is_some_and(|p| p.retired.get())
    }

    pub(super) fn view(&self) -> &NSView {
        &self.native.0.get().expect("mounted web view").view
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.native.0, &other.native.0)
    }

    pub(super) fn sync(&self, url: &str, revision: u64) {
        let page = self.native.0.get().expect("mounted web view");
        let mut last = page.requested.borrow_mut();
        if let Some((previous, version)) = last.as_mut() {
            if previous == url {
                if *version != revision {
                    *version = revision;
                    drop(last);
                    // SAFETY: The mounted view has a current page and runs on the main thread.
                    unsafe { page.view.reload() };
                }
                return;
            }
        }
        let Some(address) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return;
        };
        if !address
            .scheme()
            .is_some_and(|s| matches!(s.to_string().as_str(), "http" | "https"))
            || address.host().is_none()
        {
            return;
        }
        *last = Some((url.to_owned(), revision));
        drop(last);
        let request = NSURLRequest::requestWithURL(&address);
        // SAFETY: WebKit copies the valid URL request during the main-thread call.
        unsafe { page.view.loadRequest(&request) };
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        // SAFETY: The last session releases the view on its owning AppKit thread.
        unsafe { self.view.stopLoading() }
    }
}

impl WebSession {
    /// Remove only a named persistent store, after releasing its last page.
    /// A profile that has never loaded a URL has no store to remove.
    pub async fn remove_profile(id: [u8; 16]) -> Result<(), &'static str> {
        use block2::RcBlock;
        use objc2_foundation::{NSArray, NSError};
        use std::{
            ptr::NonNull,
            task::{Poll, Waker},
        };
        if id == [0; 16] || !objc2::available!(macos = 14.0) {
            return Err("Cannot remove this browser profile.");
        }
        let mtm = MainThreadMarker::new().ok_or("Remove profiles on the window thread.")?;
        #[derive(Default)]
        struct Completion {
            result: Option<bool>,
            waker: Option<Waker>,
        }
        impl Completion {
            fn finish(&mut self, success: bool) {
                self.result = Some(success);
                if let Some(waker) = self.waker.take() {
                    waker.wake()
                }
            }
        }
        let state = Rc::new(RefCell::new(Completion::default()));
        let done = state.clone();
        let found = RcBlock::new(move |stores: NonNull<NSArray<NSUUID>>| {
            let uuid = profile_uuid(id);
            // SAFETY: WebKit passes a live NSArray of store identifiers to its main-thread block.
            if !unsafe { stores.as_ref() }.containsObject(&uuid) {
                done.borrow_mut().finish(true);
                return;
            }
            let removed = done.clone();
            let callback = RcBlock::new(move |error: *mut NSError| {
                removed.borrow_mut().finish(error.is_null())
            });
            // SAFETY: Only a listed nonzero named store is requested. WebKit copies the block and reports busy stores as errors.
            unsafe {
                WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(
                    &uuid, &callback, mtm,
                )
            };
        });
        // SAFETY: macOS 14 is checked above. WebKit copies the block and invokes it on this main thread.
        unsafe { WKWebsiteDataStore::fetchAllDataStoreIdentifiers(&found, mtm) };
        std::future::poll_fn(move |cx| {
            let mut state = state.borrow_mut();
            match state.result {
                Some(true) => Poll::Ready(Ok(())),
                Some(false) => Poll::Ready(Err(
                    "Could not delete profile data. Close its browser windows and try again.",
                )),
                None => {
                    state.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}
