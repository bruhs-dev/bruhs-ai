//! Codex rate-limit reset credits for an account on a saved hub.
//!
//! ChatGPT lists an account's reset credits and redeems one on request. The listing and the
//! redemption follow the shapes the Codex backend client uses: a credit is offered when it is
//! `available`, resets `codex_rate_limits` and hasn't expired.
use super::{
    normalize_url,
    report::{account_call, accounts, client, codex_headers, management_response},
    Hub,
};
use bruhs_models::Uuid;
use bruhs_time::Timestamp;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, io};
use url::Url;

const CREDITS: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
const CONSUME: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits/consume";
// Namespace for redeem request ids. The id is derived from the account and the credit, so a
// retry after an unconfirmed result, from any Bruhs device, asks about the same redemption
// instead of spending a second credit.
const NAMESPACE: Uuid = Uuid::from_u128(0x6f1c2a9e_2d4b_4c1e_9a7f_3b8d5e0c1a42);

/// RFC 9562 version 5 (name-based, SHA-1), as `uuid`'s `Uuid::new_v5`
/// computed it: SHA-1 over the namespace's 16 bytes then the name.
fn uuid_v5(namespace: &Uuid, name: &[u8]) -> Uuid {
    use sha1::{Digest, Sha1};
    let digest = Sha1::new()
        .chain_update(namespace.as_bytes())
        .chain_update(name)
        .finalize();
    let mut hash = [0_u8; 16];
    hash.copy_from_slice(&digest[..16]);
    Uuid::from_sha1_name_hash(hash)
}

const RESET: &str = "Usage limits for this account are reset.";
const ALREADY_USED: &str = "This credit was already used.";
const NOT_LIMITED: &str = "This account isn’t at a limit, so the credit wasn’t used.";
const NO_CREDIT: &str = "This account has no reset credit left.";
const UNCONFIRMED: &str = "The reset couldn’t be confirmed. Retry to check the same credit.";
const UNKNOWN_RESULT: &str =
    "ChatGPT answered with a result Bruhs doesn’t know. Retry to check the same credit.";
const BAD_LIST: &str = "ChatGPT’s credit list was in a form Bruhs couldn’t read.";
const ANOTHER_HUB: &str = "This credit was listed by a different hub. Refresh usage and try again.";
const ACCOUNT_CHANGED: &str =
    "This Codex account changed on the hub or was turned off. Refresh usage and try again.";
pub struct ResetCredits {
    /// Credits that can be spent now, including any that never expire.
    pub count: usize,
    /// The credit to offer: the one that expires soonest, or one that never expires when
    /// none of them do, so every open credit can be spent.
    pub next: Option<ResetCredit>,
}
#[derive(Clone)]
pub struct ResetCredit {
    /// `None` for a credit that never expires.
    pub expires_at: Option<Timestamp>,
    id: String,
    account: String,
    identity: String,
    endpoint: Url,
}
impl ResetCredit {
    /// Stable within one saved hub revision, provider account and redeemable credit.
    pub fn selection_id(&self, hub: &Hub) -> Uuid {
        let account = uuid_v5(&hub.revision, self.account.as_bytes());
        let identity = uuid_v5(&account, self.identity.as_bytes());
        uuid_v5(&identity, self.id.as_bytes())
    }
}
#[derive(Deserialize)]
struct ListedCredit {
    id: String,
    status: String,
    reset_type: String,
    /// RFC 3339; absent for a credit that doesn't expire.
    expires_at: Option<String>,
}
fn identity(file: &Value) -> Option<&str> {
    file["id_token"]["chatgpt_account_id"]
        .as_str()
        .filter(|id| !id.trim().is_empty())
        .or_else(|| file["id"].as_str())
}
pub(super) async fn available(
    client: &Client,
    endpoint: &Url,
    key: &str,
    file: &Value,
) -> io::Result<ResetCredits> {
    let data = account_call(
        client,
        endpoint,
        key,
        file,
        CREDITS,
        codex_headers(file),
        None,
    )
    .await?;
    #[derive(Deserialize)]
    struct Bank {
        credits: Vec<ListedCredit>,
    }
    let bank: Bank = serde_json::from_value(data).map_err(|_| io::Error::other(BAD_LIST))?;
    let now = Timestamp::now();
    // Each open credit once, by id, with its expiry if it has one.
    let mut open: BTreeMap<String, Option<Timestamp>> = BTreeMap::new();
    for entry in bank.credits {
        if entry.status != "available"
            || entry.reset_type != "codex_rate_limits"
            || entry.id.trim().is_empty()
        {
            continue;
        }
        let expiry = match entry.expires_at.as_deref() {
            None => None,
            // An expiry Bruhs can't read might already have passed.
            Some(text) => match Timestamp::parse_rfc3339(text) {
                Ok(at) if at > now => Some(at),
                _ => continue,
            },
        };
        open.insert(entry.id, expiry);
    }
    let count = open.len();
    // Expiring credits first, soonest first; `None` sorts after every expiry.
    let next = open
        .into_iter()
        .min_by_key(|(_, expiry)| (expiry.is_none(), *expiry))
        .and_then(|(id, expires_at)| {
            Some(ResetCredit {
                id,
                expires_at,
                account: file["id"].as_str()?.into(),
                identity: identity(file)?.into(),
                endpoint: endpoint.clone(),
            })
        });
    Ok(ResetCredits { count, next })
}

pub struct Redemption {
    pub message: &'static str,
    pub cooldown_warning: bool,
}
pub async fn redeem(hub: &Hub, credit: &ResetCredit) -> io::Result<Redemption> {
    let key = hub.checked_key().await?;
    let management = normalize_url(&hub.url)?
        .join("v0/management/")
        .map_err(io::Error::other)?;
    redeem_at(&client()?, &management, &key, credit).await
}
async fn redeem_at(
    client: &Client,
    management: &Url,
    key: &str,
    credit: &ResetCredit,
) -> io::Result<Redemption> {
    let endpoint = management.join("api-call").map_err(io::Error::other)?;
    if endpoint != credit.endpoint {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, ANOTHER_HUB));
    }
    let files = accounts(client, management, key).await?;
    let file = files
        .iter()
        .find(|f| {
            f["id"] == credit.account
                && f["provider"] == "codex"
                && f["disabled"] != true
                && identity(f) == Some(credit.identity.as_str())
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, ACCOUNT_CHANGED))?;
    let id = uuid_v5(
        &NAMESPACE,
        format!("{}:{}", credit.identity, credit.id).as_bytes(),
    );
    let result = account_call(
        client,
        &endpoint,
        key,
        file,
        CONSUME,
        codex_headers(file),
        Some(json!({"credit_id":credit.id,"redeem_request_id":id})),
    )
    .await
    .map_err(|_| io::Error::other(UNCONFIRMED))?;
    // Every answer but `no_credit` means ChatGPT reports the account's windows open now
    // (just reset, reset by an earlier try, or never limited), so the hub's own cooldown for
    // the account is stale and is cleared. With no credit left the limit may still stand.
    let (message, clear) = match result["code"].as_str() {
        Some("reset") => (RESET, true),
        Some("already_redeemed") => (ALREADY_USED, true),
        Some("nothing_to_reset") => (NOT_LIMITED, true),
        Some("no_credit") => (NO_CREDIT, false),
        _ => return Err(io::Error::other(UNKNOWN_RESULT)),
    };
    let cooldown_warning = if clear {
        let url = management.join("reset-quota").map_err(io::Error::other)?;
        management_response(
            client
                .post(url)
                .bearer_auth(key)
                .json(&json!({"auth_index":file["auth_index"]})),
        )
        .await
        .is_err()
    } else {
        false
    };
    Ok(Redemption {
        message,
        cooldown_warning,
    })
}

#[cfg(test)]
mod tests;
