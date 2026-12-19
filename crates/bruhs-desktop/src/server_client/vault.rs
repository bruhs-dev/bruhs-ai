//! The vault routes (D22) for Settings, Vault: the same calls as the web's
//! `api/vault.rs`. The server owns every value, so the process that saves
//! one is the one that reads it later. Values leave only in the write-only
//! create and update bodies and never come back: every answer is metadata.
//! A native client sends no `Origin`, which the owner-only routes allow.
use super::{ServerClient, ServerError};
use bruhs_models::vault::{
    vault_failure_message, VaultCheck, VaultCreate, VaultEntry, VaultFailure, VaultListing,
    VaultUpdate, VAULT_CALL_TIMEOUT_MS,
};
use serde::Serialize;
use std::time::Duration;

const VAULT_PATH: &str = "/api/vault";
/// The web's limit too ([`VAULT_CALL_TIMEOUT_MS`]): a keychain or
/// 1Password prompt can hold the server, so the page outwaits its bounds.
const VAULT_TIMEOUT: Duration = Duration::from_millis(VAULT_CALL_TIMEOUT_MS as u64);

/// `/api/vault/{id}`, the id percent-encoded as one path segment.
pub(crate) fn vault_entry_path(id: &str) -> String {
    use std::fmt::Write as _;
    let mut path = format!("{VAULT_PATH}/");
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            path.push(char::from(byte));
        } else {
            let _ = write!(path, "%{byte:02X}");
        }
    }
    path
}

/// `/api/vault/{id}/check`.
pub(crate) fn vault_check_path(id: &str) -> String {
    format!("{}/check", vault_entry_path(id))
}

impl ServerError {
    /// What the vault page shows for a failed call, by the rule both apps
    /// share (`bruhs_models::vault::vault_failure_message`): a refusal's or
    /// an unavailable store's own sentence from the server's
    /// `{"error": …}`, else fixed copy. No answer in time, a timeout
    /// included, says the service couldn't be reached.
    pub(crate) fn vault_message(&self) -> String {
        self.vault_failure(|failure| vault_failure_message(failure).into())
    }

    /// Whether a failed vault change may still have landed: it got no
    /// answer, a timeout included (rereview M5).
    pub(crate) fn vault_may_have_landed(&self) -> bool {
        self.vault_failure(|failure| failure.may_have_landed())
    }

    /// The failure by the rule both apps share, read by `with`.
    fn vault_failure<T>(&self, with: impl FnOnce(VaultFailure<'_>) -> T) -> T {
        let json = match self {
            Self::Status { body, .. } => serde_json::from_str::<serde_json::Value>(body).ok(),
            _ => None,
        };
        let failure = match self {
            Self::Transport { .. } => VaultFailure::NoAnswer,
            Self::Status { code, .. } => VaultFailure::Status {
                code: code.as_u16(),
                error: json
                    .as_ref()
                    .and_then(|value| value.get("error"))
                    .and_then(serde_json::Value::as_str),
            },
            Self::Decode { .. } | Self::Invalid(_) | Self::Client(_) => VaultFailure::Other,
        };
        with(failure)
    }
}

impl ServerClient {
    /// The reply to one vault call, or why there is none worth reading.
    async fn vault_call<B: Serialize + ?Sized>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<(reqwest::Response, String), ServerError> {
        let label = format!("{method} {path}");
        let mut request = self
            .http()?
            .request(method, self.url(path))
            .timeout(VAULT_TIMEOUT);
        if let Some(body) = body {
            request = request.json(body);
        }
        Ok((Self::check(request.send().await, &label).await?, label))
    }

    async fn vault_json<T: serde::de::DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, ServerError> {
        let (response, label) = self.vault_call(method, path, body).await?;
        Self::decode(response, &label).await
    }

    /// Every entry's metadata, the bruhs' names and whether `op` was found.
    /// An older server answers 404.
    pub async fn vault_listing(&self) -> Result<VaultListing, ServerError> {
        self.vault_json::<_, ()>(reqwest::Method::GET, VAULT_PATH, None)
            .await
    }

    pub async fn create_vault_entry(
        &self,
        create: &VaultCreate,
    ) -> Result<VaultEntry, ServerError> {
        self.vault_json(reqwest::Method::POST, VAULT_PATH, Some(create))
            .await
    }

    pub async fn update_vault_entry(
        &self,
        id: &str,
        update: &VaultUpdate,
    ) -> Result<VaultEntry, ServerError> {
        self.vault_json(reqwest::Method::PUT, &vault_entry_path(id), Some(update))
            .await
    }

    pub async fn delete_vault_entry(&self, id: &str) -> Result<(), ServerError> {
        self.vault_call::<()>(reqwest::Method::DELETE, &vault_entry_path(id), None)
            .await
            .map(drop)
    }

    /// Whether one read of the entry works. Never the value.
    pub async fn check_vault_entry(&self, id: &str) -> Result<VaultCheck, ServerError> {
        self.vault_json::<_, ()>(reqwest::Method::POST, &vault_check_path(id), None)
            .await
    }
}

#[cfg(test)]
#[path = "vault/tests.rs"]
mod tests;
