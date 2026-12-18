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
const REDEEM_REQUEST_ID_NAMESPACE: Uuid = Uuid::from_u128(0xf12fe085_f24b_487c_87da_df138fdb5279);

fn rfc9562_name_based_sha1_uuid(namespace: &Uuid, name: &[u8]) -> Uuid {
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
/// Codex rate-limit reset credits for an account on a saved hub.
///
/// ChatGPT lists an account's reset credits and redeems one on request. The listing and the
/// redemption follow the shapes the Codex backend client uses: a credit is offered when it is
/// `available`, resets `codex_rate_limits` and hasn't expired. Expiry times are RFC 3339 and
/// absent for a credit that doesn't expire; an expiry Bruhs can't read might already have
/// passed, so that credit is left out.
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
        let account = rfc9562_name_based_sha1_uuid(&hub.revision, self.account.as_bytes());
        let identity = rfc9562_name_based_sha1_uuid(&account, self.identity.as_bytes());
        rfc9562_name_based_sha1_uuid(&identity, self.id.as_bytes())
    }
}
#[derive(Deserialize)]
struct ListedCredit {
    id: String,
    status: String,
    reset_type: String,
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
    let mut open_credit_expiry_by_id: BTreeMap<String, Option<Timestamp>> = BTreeMap::new();
    for entry in bank.credits {
        if entry.status != "available"
            || entry.reset_type != "codex_rate_limits"
            || entry.id.trim().is_empty()
        {
            continue;
        }
        let expiry = match entry.expires_at.as_deref() {
            None => None,
            Some(text) => match Timestamp::parse_rfc3339(text) {
                Ok(at) if at > now => Some(at),
                _ => continue,
            },
        };
        open_credit_expiry_by_id.insert(entry.id, expiry);
    }
    let count = open_credit_expiry_by_id.len();
    let next = open_credit_expiry_by_id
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

fn redeem_request_id(credit: &ResetCredit) -> Uuid {
    rfc9562_name_based_sha1_uuid(
        &REDEEM_REQUEST_ID_NAMESPACE,
        format!("{}:{}", credit.identity, credit.id).as_bytes(),
    )
}

pub struct Redemption {
    pub message: &'static str,
    pub cooldown_warning: bool,
}
/// Spend `credit` through the hub it was listed by.
///
/// The redeem request id is an RFC 9562 version 5 (name-based, SHA-1) UUID, computed as
/// `uuid`'s `Uuid::new_v5` did, of the account and the credit under a fixed namespace. A
/// retry after an unconfirmed result, from any Bruhs device on the same release line,
/// therefore asks about the same redemption instead of spending a second credit. Releases
/// from before the namespace changed (BNLE-123) send a different id for the same credit;
/// the request still names that credit by `credit_id`, so a retry across the upgrade can
/// only spend that credit or hear `already_redeemed`, never spend another one.
///
/// Every answer but `no_credit` means ChatGPT reports the account's windows open now (just
/// reset, reset by an earlier try, or never limited), so the hub's own cooldown for the
/// account is stale and is cleared. With no credit left the limit may still stand.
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
    let id = redeem_request_id(credit);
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
