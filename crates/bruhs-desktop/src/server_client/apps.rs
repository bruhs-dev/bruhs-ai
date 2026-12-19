//! The Apps routes (D21) for Settings, Apps: the same calls as the web's
//! `api/apps.rs`. A token leaves only in the write-only connect and replace
//! bodies and never comes back: every answer is metadata. Disconnect is
//! the vault's delete (`delete_vault_entry`), which also takes the account
//! out of every bruh's grants. A native client sends no `Origin`, which the
//! owner-only routes allow.
use super::vault::vault_entry_path;
use super::{ServerClient, ServerError};
use bruhs_models::apps::{AppAccount, AppConnect, AppReplace, AppTestResult, AppsListing};
use bruhs_models::crew::AppGrant;
use bruhs_models::reactive::ReactiveCommand;
use bruhs_models::vault::VAULT_CALL_TIMEOUT_MS;
use serde::Serialize;
use std::time::Duration;

const APPS_PATH: &str = "/api/apps";
pub(crate) const ACCOUNTS_PATH: &str = "/api/apps/accounts";
pub(crate) const COMMANDS_PATH: &str = "/api/reactive/commands";
/// The vault's bound, as on the web: a test call or a keychain prompt can
/// hold the server, and the page's buttons must come back.
const APPS_TIMEOUT: Duration = Duration::from_millis(VAULT_CALL_TIMEOUT_MS as u64);

/// `/api/apps/accounts/{id}`, the id percent-encoded as one path segment
/// by the vault's rule.
pub(crate) fn app_account_path(id: &str) -> String {
    let path = vault_entry_path(id);
    let segment = path.strip_prefix("/api/vault/").unwrap_or(&path);
    format!("{ACCOUNTS_PATH}/{segment}")
}

/// `/api/apps/accounts/{id}/test`.
pub(crate) fn app_test_path(id: &str) -> String {
    format!("{}/test", app_account_path(id))
}

impl ServerClient {
    /// The reply to one Apps call, bounded like the vault's, or why there
    /// is none worth reading.
    async fn apps_call<B: Serialize + ?Sized>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<(reqwest::Response, String), ServerError> {
        let label = format!("{method} {path}");
        let mut request = self
            .http()?
            .request(method, self.url(path))
            .timeout(APPS_TIMEOUT);
        if let Some(body) = body {
            request = request.json(body);
        }
        Ok((Self::check(request.send().await, &label).await?, label))
    }

    async fn apps_json<T: serde::de::DeserializeOwned, B: Serialize + ?Sized>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, ServerError> {
        let (response, label) = self.apps_call(method, path, body).await?;
        Self::decode(response, &label).await
    }

    /// Every app account and mailbox, value free, with each bruh's grants
    /// and the server's protocol. An older server answers 404.
    pub async fn apps_listing(&self) -> Result<AppsListing, ServerError> {
        self.apps_json::<_, ()>(reqwest::Method::GET, APPS_PATH, None)
            .await
    }

    /// Tests the token, then saves the account. A failed test saves
    /// nothing and answers 422 with its copy.
    pub async fn connect_app(&self, connect: &AppConnect) -> Result<AppAccount, ServerError> {
        self.apps_json(reqwest::Method::POST, ACCOUNTS_PATH, Some(connect))
            .await
    }

    /// A new token for the same account, once it passes the test call.
    pub async fn replace_app_token(
        &self,
        id: &str,
        replace: &AppReplace,
    ) -> Result<AppAccount, ServerError> {
        self.apps_json(reqwest::Method::PUT, &app_account_path(id), Some(replace))
            .await
    }

    /// The saved token's test call. A refused token is a 200 with
    /// `ok: false`, so read `ok`, not the status.
    pub async fn test_app_account(&self, id: &str) -> Result<AppTestResult, ServerError> {
        self.apps_json::<_, ()>(reqwest::Method::POST, &app_test_path(id), None)
            .await
    }

    /// Turns one bruh's app or mail grant on or off (`SetAppGrant`, D9).
    /// Only for a service where `apps_ready`. The answer's snapshot is left
    /// unread: the page reloads the listing.
    pub async fn set_app_grant(
        &self,
        agent_id: &str,
        grant: &AppGrant,
        granted: bool,
    ) -> Result<(), ServerError> {
        let command = ReactiveCommand::SetAppGrant {
            agent_id: agent_id.to_owned(),
            grant: grant.clone(),
            granted,
        };
        self.apps_call(reqwest::Method::POST, COMMANDS_PATH, Some(&command))
            .await
            .map(drop)
    }
}

#[cfg(test)]
#[path = "apps/tests.rs"]
mod tests;
