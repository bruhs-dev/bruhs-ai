//! Per-launch bearer token. At startup the daemon writes 32 random bytes
//! (hex) to an owner-only file; every route except `/health` requires
//! `Authorization: Bearer <token>`. Native clients (bruhs-server, the desktop
//! app) read the file; browsers never see it and go through bruhs-server.

use crate::paths::DataRoot;
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Liveness probe, answered without a token (clients poll it before the
/// token file exists).
const PUBLIC_PATH: &str = "/health";

#[derive(Clone)]
pub struct DaemonToken(Arc<str>);

impl std::fmt::Debug for DaemonToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DaemonToken(..)")
    }
}

impl DaemonToken {
    /// 32 bytes from the operating system's CSPRNG, hex encoded.
    pub fn generate() -> Self {
        let bytes: [u8; 32] = bruhs_random::array();
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Self(hex.into())
    }

    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Constant-time comparison against a presented credential.
    fn matches(&self, presented: &[u8]) -> bool {
        let expected = self.0.as_bytes();
        if presented.len() != expected.len() {
            return false;
        }
        let difference = expected
            .iter()
            .zip(presented)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b));
        std::hint::black_box(difference) == 0
    }

    /// Write the token for clients: the file is replaced atomically,
    /// owner-only (0600), and its directory prepared by
    /// [`DataRoot::ensure_token_dir`] (0700 when the daemon owns it).
    pub fn write_to(&self, path: &Path, data: &DataRoot) -> std::io::Result<()> {
        data.ensure_token_dir(path)?;
        crate::paths::write_private_atomic(path, self.0.as_bytes())
    }
}

/// Where this daemon writes its token: `BRUHS_CAPTURE_TOKEN_FILE`, else the
/// default under the data root (the same file clients look for).
pub fn token_path(data: &DataRoot) -> PathBuf {
    std::env::var_os(bruhs_models::capture_auth::TOKEN_FILE_ENV)
        .filter(|path| !path.is_empty())
        .map_or_else(|| data.token_path(), PathBuf::from)
}

/// Reject any request without the bearer token (except `/health`).
pub async fn require_token(
    State(token): State<DaemonToken>,
    request: Request,
    next: Next,
) -> Response {
    if request.uri().path() == PUBLIC_PATH {
        return next.run(request).await;
    }
    let mut headers = request.headers().get_all(header::AUTHORIZATION).iter();
    let presented = headers
        .next()
        .filter(|_| headers.next().is_none())
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    if presented.is_some_and(|credential| token.matches(credential)) {
        return next.run(request).await;
    }
    let mut response = StatusCode::UNAUTHORIZED.into_response();
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

#[cfg(test)]
mod tests;
