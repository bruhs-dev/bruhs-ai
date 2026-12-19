//! Every reqwest client in Bruhs starts here. On macOS reqwest reads the
//! keychain's trust settings each time a client is built, which takes
//! seconds on a busy machine and held servers past their start deadlines.
//! The native roots are read once per process and handed to each builder.
//! Roots that rustls cannot use as trust anchors are dropped, as reqwest
//! drops them, because one unusable added root would fail every build.

/// A client builder that trusts the same roots as `reqwest::Client::builder()`:
/// the bundled web roots, plus on macOS the keychain's roots, including those
/// installed by device management. `tls_built_in_root_certs(false)` keeps the
/// keychain roots this adds, so start from [`pinned_builder`] to trust only
/// chosen roots.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that starts a reqwest builder"
)]
pub fn builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "macos")]
    let builder = native_roots().iter().cloned().fold(
        builder.tls_built_in_native_certs(false),
        reqwest::ClientBuilder::add_root_certificate,
    );
    builder
}

/// A client builder that trusts no built-in roots, only those added with
/// `add_root_certificate`.
#[expect(
    clippy::disallowed_methods,
    reason = "a pinned client must not start with the keychain roots"
)]
pub fn pinned_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().tls_built_in_root_certs(false)
}

/// A default client, like `reqwest::Client::new()`.
///
/// # Panics
///
/// When TLS cannot start, as `reqwest::Client::new()` does.
#[expect(
    clippy::expect_used,
    reason = "matches reqwest::Client::new(), which panics the same way"
)]
pub fn client() -> reqwest::Client {
    builder().build().expect("start the HTTP client")
}

#[cfg(target_os = "macos")]
fn native_roots() -> &'static [reqwest::Certificate] {
    static ROOTS: std::sync::OnceLock<Vec<reqwest::Certificate>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| {
        rustls_native_certs::load_native_certs()
            .certs
            .into_iter()
            .filter(|der| {
                tokio_rustls::rustls::RootCertStore::empty()
                    .add(der.clone())
                    .is_ok()
            })
            .filter_map(|der| reqwest::Certificate::from_der(&der).ok())
            .collect()
    })
}

#[cfg(test)]
#[path = "http_client/tests.rs"]
mod tests;
