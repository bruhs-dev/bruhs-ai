//! CLIProxyAPI hubs configured on this computer. Each account reports its own quota.
//!
//! This module also reads the usage limits of providers signed in on this computer. A
//! reader reports one generic message for every failure it doesn't name (Grok names a
//! missing Privacy Mode), because the details can carry account data.
//!
//! # Cursor
//!
//! Usage limits for a Cursor plan, read from the dashboard service the Cursor CLI signs in
//! to. Cursor's plans meter usage in pools: one for Cursor's own models (Auto and Composer),
//! one for other providers' models billed at API rates, and the plan as a whole. The
//! dashboard reports each pool as a percentage, so Bruhs shows those numbers as they are and
//! draws a window only for a pool the dashboard reports. Each window is named as Cursor
//! names the pool and keyed by the dashboard field it reads, which the pool views also use.
//!
//! The usage request is a Connect protocol unary call with a JSON body. A session token is
//! used as is. An API key is exchanged for a session first, at the same endpoint the usage
//! request goes to, as the Cursor CLI does with `--endpoint` or `CURSOR_API_ENDPOINT`; the
//! CLI accepts an exchanged session only with both tokens.
//!
//! # Grok
//!
//! Usage limits for the Grok CLI's own subscription sign-in. The Grok CLI signs in through
//! xAI's OIDC service (`https://auth.x.ai`) and keeps the session in `$GROK_HOME/auth.json`;
//! `GROK_AUTH` holds the auth file's content instead, and `GROK_AUTH_PATH` names another
//! file. Entries are keyed `{issuer}::{client_id}`. Bruhs reads the newest xAI sign-in; API
//! keys and other issuers' sign-ins are skipped, and so is the retired web-login entry,
//! which the current CLI no longer uses.
//!
//! Its session service reports the subscription's usage limit at `/v1/billing`; the Grok
//! CLI's docs require the `X-XAI-Token-Auth` header, with the value `xai-grok-cli`, on
//! session-service calls. Bruhs reads it only when the CLI uses xAI's sign-in and session
//! service: settings can point either somewhere else, and then the stored session isn't an
//! xAI subscription Bruhs can describe. Those settings come from the Grok CLI configuration
//! reference, as environment variables or as config keys under `[auth]` or
//! `[grok_com_config]`. `XAI_API_KEY` isn't one of them: a stored session takes precedence
//! over it. Nor are `GROK_CONFIG`/`GROK_CONFIG_PATH`, whose overlay can't change auth or
//! network endpoints, or `GROK_MODELS_BASE_URL`, which only serves inference. The config
//! layers are read in the CLI's order (managed, user, requirements); a project's
//! `.grok/config.toml` can't set auth or endpoints, so it isn't read.
//!
//! xAI marks a billing refusal for an account without Privacy Mode. The subscription has one
//! usage window: xAI sends the percentage used, and without it there is no window, since a
//! missing number says nothing about usage. The period is named the way the CLI's own usage
//! view names it.
//!
//! # Antigravity
//!
//! Usage limits and models for the Google sign-in `agy` keeps for its ACP server, from the
//! OS keyring or `acp_token.json`. `agy` calls Google's Cloud Code service: personal
//! (consumer) sign-ins use the daily host, business sign-ins the production host. Bruhs asks
//! the same host first and the other one only when the first doesn't have the call (404).
//! Requests name Bruhs, its version and the platform; Bruhs doesn't pose as another client.
//!
//! A cached session is reused only while it has more than five minutes left, so a request
//! never starts with a token about to expire, and a session Google may have revoked early is
//! forgotten so the next refresh signs in again. The in-memory cache is keyed by a
//! domain-separated hash of the fields that make a sign-in, versioned with its inputs and
//! each length-prefixed so no two sign-ins can collide by shifting bytes. The Google account
//! id names the account; without it the reading stays unidentified rather than guessed.
//!
//! Bruhs reads the usage summary `agy usage` shows (`retrieveUserQuotaSummary`): groups of
//! models (Gemini models, partner models) that share a 5-hour and a weekly limit, each a
//! bucket with the fraction left. It takes each group's buckets, then any bucket outside a
//! group; a bucket id appears once and the first report of it wins. When the summary isn't
//! there or has no limits in it, `fetchAvailableModels` reports the same limits per model.
//! Models are grouped the way `agy usage` groups them, Gemini models and the partner models
//! (Claude and GPT) that share one limit, so a family's window is its most-used model's. A
//! quota without the fraction left gives no window, and a full limit hasn't started counting
//! down, so, as in `agy usage`, it shows no reset.
//!
//! # OpenCode
//!
//! Bruhs starts `opencode serve` on loopback with a one-time password and asks the server for
//! `GET /api/experimental/usage/limits` about an empty folder, so no project's config applies.
//! That route returns the OpenCode Console workspace the location is signed in to, its Go
//! allowance and its budgets (`packages/protocol/src/groups/usage.ts` and
//! `packages/schema/src/usage-limits.ts` in github.com/sst/opencode). The card shows:
//!
//! - Go's 5-hour, weekly and monthly meters first, as OpenCode's `/usage` view does
//!   (`packages/tui/src/component/usage.tsx`). A meter Go marks `limited` reads 100%.
//! - One monthly window per Console budget, named by its limit and by who pools spend
//!   against it: the member alone (`each`), everyone in the workspace (`combined` and
//!   `shared`, a "workspace budget"), or a group (`combined`, a "group budget"). A budget on
//!   chosen models names them, by vendor, by input price or by name.
//! - For a budget that limits each model separately (`per: model`), one window per listed
//!   model, from that model's own spend.
//! - Spend missing counts as $0, as OpenCode's `entry.spent ?? 0` does, and a $0 limit reads
//!   100% because OpenCode treats `spent >= limit` as reached
//!   (`packages/tui/src/util/usage-limits.ts`). A budget without a limit has nothing to
//!   measure and gets no window.
//! - Window ids come from OpenCode's own ids (`budget:<rule>`, then `:<provider>/<model>`),
//!   so they stay put across refreshes, and Go's ids match the older path below so both pool
//!   on one card. The account is the workspace (`workspace:<id>`).
//!
//! OpenCode releases whose server has no usage route answer it with 404 or with their web
//! app's page (`packages/cli/src/services/web-ui.ts`), and a signed-out server answers
//! `null`. Bruhs then reads the Go allowance the way those releases do. They keep the Go key
//! in OpenCode's `credential` table, in `auth.json` (or `OPENCODE_AUTH_CONTENT` in its place)
//! or in `OPENCODE_API_KEY`, and that is the order Bruhs tries them in.
//!
//! - In the table, each Go integration (`opencode-go`, then `opencode`, Go first as in
//!   OpenCode's sign-in list, `packages/cli/src/commands/handlers/auth/shared.ts`) has one
//!   current credential, chosen as OpenCode's `currentActive` does
//!   (`packages/core/src/credential.ts`, commit b2053ba6): the highest `active` flag first
//!   (legacy rows have none and sort last), then the newest.
//! - OpenCode sends a key only to the console that issued it, so a current row from any
//!   console but opencode.ai's leaves that integration without a key for Bruhs. An older row
//!   isn't what OpenCode would use. The retired `console.opencode.ai` host counts as
//!   opencode.ai's console, as OpenCode rewrites it (`packages/core/src/console-access.ts`).
//! - Bruhs asks opencode.ai's Go usage endpoint with each key in turn, the same request
//!   OpenCode's usage view makes. A revoked key (401) passes to the next one. A 403 means the
//!   workspace has no Go subscription, which another key for the same person won't change.
//! - The windows keep OpenCode's own limit names: a 5-hour limit, a weekly limit, and a
//!   monthly allowance that follows the billing cycle. The account is the Console workspace
//!   the key was issued for, as the newer server names it. Without one, a keyed digest of the
//!   key stands in.
//!
//! The password goes in both of OpenCode's variables: `OPENCODE_PASSWORD`, which current
//! releases read first (`packages/cli/src/env.ts`), and `OPENCODE_SERVER_PASSWORD`, the only
//! one older releases read, with their username from `OPENCODE_SERVER_USERNAME`
//! (`packages/opencode/src/flag/flag.ts` in v1.1.65). Bruhs sets that username to the
//! `opencode` it sends, so a value in the person's environment can't lock it out.
//!
//! The OpenCode reader names two failures: OpenCode that can't start its server, when the
//! older path finds no Go key either, and a Console sign-in OpenCode can no longer renew. The
//! server reports that as a 503 for the `opencode` service whose message starts "Reconnect
//! OpenCode Console" (`SignedOutError` in `packages/core/src/plugin/provider/opencode.ts`),
//! and Bruhs tells the person to sign in again from a terminal. Every other failure gets the
//! generic message, and no server text is shown.
use crate::secret_sources::{self, SecretReference};
use bruhs_models::Uuid;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io, path::Path};
use url::Url;
use zeroize::Zeroizing;

mod antigravity;
pub(crate) use antigravity::fetch_available_models as antigravity_models;
pub(crate) use antigravity::read as antigravity_usage;
mod credits;
mod cursor;
pub(crate) use cursor::read as cursor_usage;
mod grok;
pub(crate) use grok::read as grok_usage;
mod grouping;
pub mod linked;
pub use grouping::{group_accounts, AccountGroup, Origin, Reading};
mod opencode;
pub(crate) use opencode::read as opencode_usage;
pub use opencode::ExternalUsage;
mod report;
pub use credits::{redeem, Redemption, ResetCredit, ResetCredits};
pub use report::{device_accounts, report, AccountUsage};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hub {
    pub url: String,
    pub label: String,
    revision: Uuid,
    key: Option<Key>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Key {
    Device(Uuid),
    Reference(SecretReference),
}
pub enum ManagementKey {
    Device(Zeroizing<String>),
    Reference(SecretReference),
}

pub fn normalize_url(value: &str) -> io::Result<Url> {
    let invalid = || {
        io::Error::other(
            "Enter an HTTP or HTTPS hub URL without embedded credentials, query or fragment.",
        )
    };
    let mut url = Url::parse(value.trim()).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    let mut segments = url.path().trim_end_matches('/').to_owned();
    if segments.to_ascii_lowercase().ends_with("/management.html") {
        segments.truncate(segments.len() - "/management.html".len());
    }
    url.set_path(&format!("{segments}/"));
    Ok(url)
}

fn entry(id: Uuid) -> io::Result<keyring::Entry> {
    keyring::Entry::new("bruhs-ai-usage-hubs", &id.to_string()).map_err(|_| key_error())
}
fn key_error() -> io::Error {
    io::Error::other("Could not access the management key in the system credential store.")
}
impl Hub {
    async fn checked_key(&self) -> io::Result<Zeroizing<String>> {
        let key = self.management_key().await?;
        // The saved revision can change while the user unlocks their credential store.
        let rows = tokio::task::spawn_blocking(list)
            .await
            .map_err(io::Error::other)??;
        if !rows.contains(self) {
            return Err(stale());
        }
        Ok(key)
    }

    async fn management_key(&self) -> io::Result<Zeroizing<String>> {
        match &self.key {
            Some(Key::Device(id)) => {
                let id = *id;
                tokio::task::spawn_blocking(move || {
                    entry(id)?
                        .get_password()
                        .map(Zeroizing::new)
                        .map_err(|_| key_error())
                })
                .await
                .map_err(io::Error::other)?
            }
            Some(Key::Reference(reference)) => reference.read().await,
            None => Err(io::Error::other(
                "Add this hub again to set its management key.",
            )),
        }
    }
}

fn read<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> io::Result<T> {
    match fs::File::open(path) {
        Ok(file) => Ok(serde_json::from_reader(file)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}
fn write<T: Serialize>(root: &Path, name: &str, value: &T) -> io::Result<()> {
    let mut tmp = bruhs_os::temp::NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut tmp, value)?;
    tmp.as_file().sync_all()?;
    tmp.persist(root.join(name))?;
    Ok(())
}
const FILE: &str = "usage-hubs.json";
const JOURNAL: &str = "usage-hub-keys.json";
pub fn list() -> io::Result<Vec<Hub>> {
    read(&crate::agent_extensions::directory()?.join(FILE))
}

fn device_keys(rows: &[Hub]) -> BTreeSet<Uuid> {
    rows.iter()
        .filter_map(|row| match row.key {
            Some(Key::Device(id)) => Some(id),
            _ => None,
        })
        .collect()
}
type NewKey = Option<(Uuid, Zeroizing<String>)>;
fn edit_at(
    root: &Path,
    change: impl FnOnce(&mut Vec<Hub>) -> io::Result<NewKey>,
) -> io::Result<Vec<Hub>> {
    crate::agent_extensions::private_directory(root)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("usage-hubs.lock"))?;
    lock.lock()?;
    let mut rows: Vec<Hub> = read(&root.join(FILE))?;
    let previous = device_keys(&rows);
    let new_key = change(&mut rows)?;
    let next = device_keys(&rows);
    let mut pending: BTreeSet<Uuid> = read(&root.join(JOURNAL))?;
    pending.extend(previous.symmetric_difference(&next));
    if !pending.is_empty() {
        write(root, JOURNAL, &pending)?;
    }
    let result = (|| {
        if let Some((id, value)) = new_key {
            entry(id)?.set_password(&value).map_err(|_| key_error())?;
        }
        write(root, FILE, &rows)
    })();
    if !pending.is_empty() {
        let live = if result.is_ok() { &next } else { &previous };
        pending.retain(|id| {
            !live.contains(id)
                && entry(*id).map_or(true, |key| {
                    !matches!(
                        key.delete_credential(),
                        Ok(()) | Err(keyring::Error::NoEntry)
                    )
                })
        });
        // Retrying the old journal is safe after a failed cleanup write.
        if write(root, JOURNAL, &pending).is_err() || !pending.is_empty() {
            tracing::warn!("Usage hub credential cleanup will retry on the next edit");
        }
    }
    result.map(|_| rows)
}

pub fn save(
    url: &str,
    label: &str,
    key: ManagementKey,
    previous: Option<&Hub>,
) -> io::Result<Vec<Hub>> {
    let url = normalize_url(url)?;
    let label = if label.trim().is_empty() {
        url.host_str().unwrap_or_default()
    } else {
        label.trim()
    }
    .to_owned();
    edit_at(&crate::agent_extensions::directory()?, |rows| {
        let existing = rows.iter().position(|row| row.url == url.as_str());
        if existing.map(|i| &rows[i]) != previous {
            return Err(stale());
        }
        let revision = Uuid::new_v4();
        let (key, value) = match key {
            ManagementKey::Device(value) if !value.trim().is_empty() => {
                (Key::Device(revision), Some((revision, value)))
            }
            ManagementKey::Device(_) => return Err(io::Error::other("Enter a management key.")),
            ManagementKey::Reference(reference) => {
                secret_sources::validate_reference(&reference.reference)?;
                if !secret_sources::source_exists(&reference.source)? {
                    return Err(io::Error::other("Choose an available 1Password source."));
                }
                (Key::Reference(reference), None)
            }
        };
        let hub = Hub {
            url: url.into(),
            label,
            revision,
            key: Some(key),
        };
        match existing {
            Some(i) => rows[i] = hub,
            None => rows.push(hub),
        }
        Ok(value)
    })
}
fn stale() -> io::Error {
    io::Error::other("This hub changed in another window. Refresh and try again.")
}
pub fn remove(hub: &Hub) -> io::Result<Vec<Hub>> {
    edit_at(&crate::agent_extensions::directory()?, |rows| {
        let i = rows.iter().position(|row| row == hub).ok_or_else(stale)?;
        rows.remove(i);
        Ok(None)
    })
}
fn uses(hub: &Hub, source: &str) -> bool {
    matches!(&hub.key, Some(Key::Reference(r)) if r.source == source)
}
pub fn source_consumers(source: &str) -> io::Result<Vec<String>> {
    Ok(list()?
        .into_iter()
        .filter(|hub| uses(hub, source))
        .map(|hub| format!("{} (Hub management key)", hub.label))
        .collect())
}
pub(crate) fn unset_source(source: &str) -> io::Result<()> {
    edit_at(&crate::agent_extensions::directory()?, |rows| {
        for row in rows.iter_mut().filter(|row| uses(row, source)) {
            row.key = None;
            row.revision = Uuid::new_v4();
        }
        Ok(None)
    })
    .map(drop)
}
