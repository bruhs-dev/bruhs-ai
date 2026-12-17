/// Color scheme for a browser page. System follows the host window.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum WebAppearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Settings fixed for the lifetime of a web session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebOptions {
    pub appearance: WebAppearance,
    pub zoom_percent: u16,
    /// Fit the specified logical viewport inside the available frame.
    pub viewport: Option<(u16, u16)>,
    /// Persistent WebKit website data store identifier on macOS 14 and later.
    pub profile: Option<[u8; 16]>,
}

impl Default for WebOptions {
    fn default() -> Self {
        Self {
            appearance: WebAppearance::System,
            zoom_percent: 100,
            viewport: None,
            profile: None,
        }
    }
}

/// One lazily created page. Clones share the native page and navigation history.
/// Use a fresh session to discard the page, or for another simultaneous view.
#[derive(Clone, Default)]
pub struct WebSession {
    options: WebOptions,
    #[cfg(all(target_os = "macos", feature = "webview"))]
    pub(crate) native: crate::macos::web::NativePage,
}

impl WebSession {
    /// Check the settings before allocating a page. Unsupported named stores
    /// never fall back to the default store.
    pub fn new(options: WebOptions) -> Result<Self, &'static str> {
        if options.zoom_percent == 0 || matches!(options.viewport, Some((0, _) | (_, 0))) {
            return Err("Page zoom and viewport dimensions must be positive.");
        }
        if options.profile == Some([0; 16]) {
            return Err("Invalid browser profile identifier.");
        }
        #[cfg(all(target_os = "macos", feature = "webview"))]
        if options.profile.is_some() && !objc2::available!(macos = 14.0) {
            return Err("Named browser profiles require macOS 14 or later.");
        }
        Ok(Self {
            options,
            #[cfg(all(target_os = "macos", feature = "webview"))]
            native: Default::default(),
        })
    }

    pub fn options(&self) -> &WebOptions {
        &self.options
    }

    /// Create an unloaded page in the same profile with the same display settings.
    pub fn fresh(&self) -> Self {
        Self {
            options: self.options,
            #[cfg(all(target_os = "macos", feature = "webview"))]
            native: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn web_session_rejects_nil_profiles_and_degenerate_geometry() {
        for options in [
            WebOptions {
                profile: Some([0; 16]),
                ..Default::default()
            },
            WebOptions {
                viewport: Some((400, 0)),
                ..Default::default()
            },
            WebOptions {
                zoom_percent: 0,
                ..Default::default()
            },
        ] {
            assert!(WebSession::new(options).is_err());
        }
        let options = WebOptions {
            zoom_percent: 125,
            ..Default::default()
        };
        assert_eq!(
            WebSession::new(options).unwrap().fresh().options(),
            &options
        );
    }
}
