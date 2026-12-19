//! OAuth2 helpers: build the consent URL, exchange a code for tokens,
//! refresh an expired access token, fetch the connected user's email.
//!
//! Errors are bubbled up as a single `OAuthError` to keep the handler
//! surface in `mod.rs` simple. The error preserves enough detail to
//! distinguish "network failed" from "Google said no" but does NOT
//! preserve secrets — tokens never appear in error strings.

use serde::Deserialize;
use std::sync::Arc;

use super::config::{OAuthConfig, SCOPES};
use super::http::client;
use super::pkce::challenge_for_verifier;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OAuthError {
    #[error("http client unavailable: {0}")]
    ClientInit(#[source] Arc<reqwest::Error>),
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("google returned {status}: {body}")]
    Status { status: u16, body: String },
    /// A Google reply (`what`: "token", "events.list", …) was not the JSON
    /// expected.
    #[error("invalid response from google: {what} JSON: {source}")]
    InvalidJson {
        what: &'static str,
        #[source]
        source: serde_json::Error,
    },
    /// The token exchange succeeded but granted no refresh token.
    #[error("invalid response from google: missing refresh_token")]
    MissingRefreshToken,
}

impl OAuthError {
    /// Maps a JSON decode failure of the `what` reply.
    pub(crate) fn json(what: &'static str) -> impl FnOnce(serde_json::Error) -> Self {
        move |source| Self::InvalidJson { what, source }
    }
}

/// Build the authorization URL the user opens in their browser. Google
/// always shows its account chooser (so a second account can be added) and
/// the consent screen (so a refresh token is granted). `login_hint`
/// preselects an address in the chooser.
pub fn build_auth_url(
    cfg: &OAuthConfig,
    state: &str,
    verifier: &str,
    login_hint: Option<&str>,
) -> String {
    let challenge = challenge_for_verifier(verifier);
    let scope = SCOPES.join(" ");
    let mut pairs = vec![
        ("client_id", cfg.client_id.as_str()),
        ("redirect_uri", cfg.redirect_uri.as_str()),
        ("response_type", "code"),
        ("scope", scope.as_str()),
        ("state", state),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent select_account"),
    ];
    if let Some(hint) = login_hint.map(str::trim).filter(|hint| !hint.is_empty()) {
        pairs.push(("login_hint", hint));
    }
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().copied())
        .finish();
    format!("{}?{}", cfg.auth_endpoint, query)
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

#[derive(Debug)]
pub struct ExchangedTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_secs: i64,
}

/// Exchange an authorization `code` for a token bundle. Requires the
/// `verifier` from the matching PKCE pending entry.
pub async fn exchange_code_for_tokens(
    cfg: &OAuthConfig,
    code: &str,
    verifier: &str,
) -> Result<ExchangedTokens, OAuthError> {
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", cfg.redirect_uri.as_str()),
        ("client_id", cfg.client_id.as_str()),
        ("client_secret", cfg.client_secret.as_str()),
        ("code_verifier", verifier),
    ];
    let resp = client()?
        .post(&cfg.token_endpoint)
        .form(&form)
        .send()
        .await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(OAuthError::Status {
            status: status.as_u16(),
            body,
        });
    }
    let parsed: TokenResponse = serde_json::from_str(&body).map_err(OAuthError::json("token"))?;
    let refresh_token = parsed
        .refresh_token
        .ok_or(OAuthError::MissingRefreshToken)?;
    Ok(ExchangedTokens {
        access_token: parsed.access_token,
        refresh_token,
        expires_in_secs: parsed.expires_in,
    })
}

#[derive(Debug)]
pub struct RefreshedTokens {
    pub access_token: String,
    pub expires_in_secs: i64,
}

/// Use the refresh_token to mint a new access_token. Google may rotate
/// the refresh_token in rare cases; this function does NOT surface that —
/// callers should keep the original refresh_token.
pub async fn refresh_access_token(
    cfg: &OAuthConfig,
    refresh_token: &str,
) -> Result<RefreshedTokens, OAuthError> {
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", cfg.client_id.as_str()),
        ("client_secret", cfg.client_secret.as_str()),
    ];
    let resp = client()?
        .post(&cfg.token_endpoint)
        .form(&form)
        .send()
        .await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(OAuthError::Status {
            status: status.as_u16(),
            body,
        });
    }
    let parsed: TokenResponse = serde_json::from_str(&body).map_err(OAuthError::json("refresh"))?;
    Ok(RefreshedTokens {
        access_token: parsed.access_token,
        expires_in_secs: parsed.expires_in,
    })
}

/// Who signed in: Google's stable `sub` and the account's address.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct UserInfo {
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

pub async fn fetch_userinfo(cfg: &OAuthConfig, access_token: &str) -> Result<UserInfo, OAuthError> {
    let resp = client()?
        .get(&cfg.userinfo_endpoint)
        .bearer_auth(access_token)
        .send()
        .await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(OAuthError::Status {
            status: status.as_u16(),
            body,
        });
    }
    serde_json::from_str(&body).map_err(OAuthError::json("userinfo"))
}

#[cfg(test)]
mod tests;
