//! The connectors (D3, D4): where each app lives, how its token is
//! sent, the values an account needs, the call that tests a token, and the
//! allowlist of endpoints a bruh may call, each with its class (ruling A).
//!
//! The allowlist is default deny: an endpoint no row names is refused, so
//! aliases (GitHub `/repositories/{id}`), credential,
//! key and webhook endpoints, and money or delivery actions the catalog
//! doesn't name never reach an app. Each list starts with the common reads
//! plus the writes and sends its guide documents; growing one is a catalog
//! change with its test.

use super::guides;
use super::{AppAction, ENTER_TOKEN, PARAM_TOKEN, TOKEN_SHAPE};
use std::collections::BTreeMap;

/// Every app call carries this `User-Agent` (GitHub requires one).
pub const USER_AGENT: &str = "bruhs-ai";

/// How the token reaches the app (D4). The spec's `Query(name)` is left out:
/// a token in a URL leaks into error text and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAuth {
    /// `Authorization: Bearer <token>`.
    Bearer,
    /// The raw token in this header.
    Header(&'static str),
}

/// A value required to connect an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppParam {
    pub id: &'static str,
    pub label: &'static str,
    pub secret: bool,
    pub hint: &'static str,
}

/// The call that proves a token works and names its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppTest {
    pub method: &'static str,
    pub path: &'static str,
    pub body: Option<&'static str>,
    /// JSON pointers tried in order; the first holding a string or number
    /// names the account.
    pub account: &'static [&'static str],
    /// A pointer that must hold `true`, for apps that answer 200 on failure.
    pub ok: Option<&'static str>,
    /// What tells this account apart from the same person's account in
    /// another workspace ([`super::account_for`]).
    pub tenant: AccountTenant,
    /// Whether every token of one account names the same account. False
    /// for an app whose test call names the token itself (Cloudflare's
    /// token id): a replacement can't be checked against the stored
    /// account, so it keeps the stored one.
    pub stable_account: bool,
}

/// The tenant part of an account's stored label (ruling A Task 8 I2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountTenant {
    /// The test call's label alone: one account per person.
    None,
    /// "{label} in {value}", the value at this pointer of the test reply,
    /// when it names one: a Slack or Linear workspace.
    Workspace(&'static str),
}

/// One allowlisted endpoint: upper-case methods plus a path glob
/// ([`super::path_glob`]), and the class a matching call has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndpointRule {
    pub methods: &'static [&'static str],
    pub path: &'static str,
    pub action: AppAction,
    /// Query or top-level body keys (any case, `key[…]` included) a call to
    /// this endpoint may not send: [`super::APP_FIELD_REFUSED`].
    pub refused_keys: &'static [&'static str],
}

impl EndpointRule {
    /// The same endpoint, refusing these keys.
    const fn refusing(self, refused_keys: &'static [&'static str]) -> Self {
        EndpointRule {
            refused_keys,
            ..self
        }
    }
}

/// The app's GraphQL path. It takes only a POST whose body holds the
/// document (and its variables and operation name) and no URL query; a
/// query operation is a read and anything else is `mutation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphqlRule {
    pub path: &'static str,
    /// The class of a mutation, or the model-facing copy that refuses every
    /// mutation (GitHub's, whose writes go by REST: final review A1 I1).
    pub mutation: Result<AppAction, &'static str>,
    /// Name globs ([`super::path_glob`]'s `*`, any case) that no word of the
    /// document may match, in a query or a mutation:
    /// [`super::APP_CREDENTIAL_REFUSED`]. GraphQL selects a field only by its
    /// literal name, so an alias or a fragment can't hide one (A1 I2).
    pub refused_names: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppConnector {
    pub id: &'static str,
    pub name: &'static str,
    pub host: &'static str,
    pub auth: AppAuth,
    /// Sent with every call, beside the auth header and [`USER_AGENT`].
    pub headers: &'static [(&'static str, &'static str)],
    pub params: &'static [AppParam],
    pub token_help_url: &'static str,
    /// App copy: the least the token needs.
    pub scopes_hint: &'static str,
    pub test: AppTest,
    /// The endpoints a bruh may call; first match wins, anything else is
    /// refused with `unlisted`.
    pub endpoints: &'static [EndpointRule],
    pub graphql: Option<GraphqlRule>,
    /// Model-facing: "Bruhs can't call that endpoint of {name} yet."
    pub unlisted: &'static str,
    /// Model-facing; at most 800 bytes.
    pub guide: &'static str,
}

/// The shared refusal for an endpoint an app's allowlist doesn't name.
macro_rules! unlisted {
    ($name:literal) => {
        concat!("Bruhs can't call that endpoint of ", $name, " yet.")
    };
}

pub(super) const TOKEN: AppParam = AppParam {
    id: "token",
    label: PARAM_TOKEN,
    secret: true,
    hint: "",
};
const GET: &[&str] = &["GET"];
const GET_POST: &[&str] = &["GET", "POST"];
const POST: &[&str] = &["POST"];
const PUT: &[&str] = &["PUT"];
const PATCH: &[&str] = &["PATCH"];
const POST_DELETE: &[&str] = &["POST", "DELETE"];
const PUT_PATCH_DELETE: &[&str] = &["PUT", "PATCH", "DELETE"];

const fn rule(
    methods: &'static [&'static str],
    path: &'static str,
    action: AppAction,
) -> EndpointRule {
    EndpointRule {
        methods,
        path,
        action,
        refused_keys: &[],
    }
}

const fn read(methods: &'static [&'static str], path: &'static str) -> EndpointRule {
    rule(methods, path, AppAction::Read)
}

const fn get(path: &'static str) -> EndpointRule {
    read(GET, path)
}

const fn write(methods: &'static [&'static str], path: &'static str) -> EndpointRule {
    rule(methods, path, AppAction::Write)
}

const fn send(methods: &'static [&'static str], path: &'static str) -> EndpointRule {
    rule(methods, path, AppAction::SendAsOwner)
}

const fn deliver(methods: &'static [&'static str], path: &'static str) -> EndpointRule {
    rule(methods, path, AppAction::Delivery)
}

const fn test_get(path: &'static str, account: &'static [&'static str]) -> AppTest {
    AppTest {
        method: "GET",
        path,
        body: None,
        account,
        ok: None,
        tenant: AccountTenant::None,
        stable_account: true,
    }
}

/// Slack fields that make a message show as another name or face.
const SLACK_PERSONA: &[&str] = &["username", "icon_url", "icon_emoji", "as_user"];

pub const CONNECTORS: [AppConnector; 6] = [
    AppConnector {
        id: "github",
        name: "GitHub",
        host: "api.github.com",
        auth: AppAuth::Bearer,
        headers: &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
        params: &[TOKEN],
        token_help_url: "https://github.com/settings/personal-access-tokens",
        scopes_hint: "A fine-grained token for the repositories a bruh works on: issues and pull requests, read or write as you choose. It's separate from the GitHub sign-in in Settings, Vault.",
        test: test_get("/user", &["/login"]),
        endpoints: &[
            get("/user"),
            get("/user/repos"),
            get("/orgs/*/repos"),
            get("/notifications"),
            get("/search/issues"),
            get("/search/code"),
            get("/search/repositories"),
            get("/repos/*/*"),
            get("/repos/*/*/issues"),
            get("/repos/*/*/issues/*"),
            get("/repos/*/*/issues/*/comments"),
            get("/repos/*/*/pulls"),
            get("/repos/*/*/pulls/*"),
            get("/repos/*/*/pulls/*/files"),
            get("/repos/*/*/pulls/*/commits"),
            get("/repos/*/*/pulls/*/reviews"),
            get("/repos/*/*/pulls/*/comments"),
            get("/repos/*/*/commits"),
            get("/repos/*/*/commits/*"),
            get("/repos/*/*/branches"),
            get("/repos/*/*/branches/*"),
            get("/repos/*/*/contents/**"),
            get("/repos/*/*/labels"),
            get("/repos/*/*/milestones"),
            get("/repos/*/*/releases"),
            get("/repos/*/*/releases/*"),
            get("/repos/*/*/actions/runs"),
            get("/repos/*/*/actions/runs/*"),
            send(POST, "/repos/*/*/issues"),
            send(PATCH, "/repos/*/*/issues/*"),
            send(POST, "/repos/*/*/issues/*/comments"),
            send(POST, "/repos/*/*/issues/*/labels"),
            send(POST, "/repos/*/*/pulls/*/reviews"),
            deliver(POST, "/repos/*/*/pulls"),
            deliver(PUT, "/repos/*/*/pulls/*/merge"),
            deliver(PUT, "/repos/*/*/pulls/*/update-branch"),
            deliver(PUT, "/repos/*/*/contents/**"),
            deliver(POST, "/repos/*/*/git/refs"),
            deliver(PATCH, "/repos/*/*/git/refs/**"),
        ],
        graphql: Some(GraphqlRule {
            path: "/graphql",
            mutation: Err(super::APP_GITHUB_GRAPHQL_WRITES),
            refused_names: &[],
        }),
        unlisted: unlisted!("GitHub"),
        guide: guides::GITHUB,
    },
    AppConnector {
        id: "linear",
        name: "Linear",
        host: "api.linear.app",
        auth: AppAuth::Header("Authorization"),
        headers: &[],
        params: &[TOKEN],
        token_help_url: "https://linear.app/settings/account/security",
        scopes_hint: "A personal API key with read access, plus write only if a bruh files or changes issues, limited to the teams it works with.",
        test: AppTest {
            method: "POST",
            path: "/graphql",
            body: Some(r#"{"query":"{ viewer { email organization { urlKey } } }"}"#),
            account: &["/data/viewer/email"],
            ok: None,
            // An API key belongs to one workspace; its URL key is unique
            // and readable.
            tenant: AccountTenant::Workspace("/data/viewer/organization/urlKey"),
            stable_account: true,
        },
        endpoints: &[],
        graphql: Some(GraphqlRule {
            path: "/graphql",
            mutation: Ok(AppAction::SendAsOwner),
            // Webhooks (and their signing secrets), API keys and OAuth clients.
            refused_names: &["webhook*", "*secret*", "apiKey*", "oauthClient*"],
        }),
        unlisted: unlisted!("Linear"),
        guide: guides::LINEAR,
    },
    AppConnector {
        id: "stripe",
        name: "Stripe",
        host: "api.stripe.com",
        auth: AppAuth::Bearer,
        headers: &[],
        params: &[TOKEN],
        token_help_url: "https://dashboard.stripe.com/apikeys",
        scopes_hint: "A restricted key with Read on your account and only the resources a bruh needs. Leave the rest at None.",
        test: test_get("/v1/account", &["/email", "/id"]),
        endpoints: &[
            get("/v1/account"),
            get("/v1/balance"),
            get("/v1/balance_transactions"),
            get("/v1/customers"),
            get("/v1/customers/*"),
            get("/v1/charges"),
            get("/v1/charges/*"),
            get("/v1/payment_intents"),
            get("/v1/payment_intents/*"),
            get("/v1/invoices"),
            get("/v1/invoices/*"),
            get("/v1/subscriptions"),
            get("/v1/subscriptions/*"),
            get("/v1/products"),
            get("/v1/products/*"),
            get("/v1/prices"),
            get("/v1/prices/*"),
            get("/v1/refunds"),
            get("/v1/refunds/*"),
            get("/v1/payouts"),
            get("/v1/disputes"),
            // A customer balance is charged on the next invoice.
            write(POST, "/v1/customers").refusing(&["balance"]),
            // A new email gets the customer's invoices, receipts and their
            // hosted links (final review A1 M4).
            write(POST, "/v1/customers/*").refusing(&["balance", "email"]),
            write(POST, "/v1/products"),
            write(POST, "/v1/products/*"),
            write(POST, "/v1/prices"),
            // Invoice items are swept into the next charge, and a draft with
            // auto_advance finalizes, then charges or emails the customer.
            send(POST, "/v1/invoiceitems"),
            send(POST, "/v1/invoices"),
            send(POST, "/v1/invoices/*"),
            send(POST, "/v1/charges"),
            send(POST, "/v1/charges/*/capture"),
            send(POST, "/v1/payment_intents"),
            send(POST, "/v1/payment_intents/*/confirm"),
            send(POST, "/v1/payment_intents/*/capture"),
            send(POST, "/v1/refunds"),
            send(POST, "/v1/payouts"),
            send(POST, "/v1/transfers"),
            send(POST, "/v1/transfers/*/reversals"),
            send(POST, "/v1/subscriptions"),
            send(POST_DELETE, "/v1/subscriptions/*"),
            send(POST, "/v1/invoices/*/send"),
            send(POST, "/v1/invoices/*/pay"),
            send(POST, "/v1/invoices/*/finalize"),
            send(POST, "/v1/invoices/*/void"),
            send(POST, "/v1/credit_notes"),
        ],
        graphql: None,
        unlisted: unlisted!("Stripe"),
        guide: guides::STRIPE,
    },
    AppConnector {
        id: "cloudflare",
        name: "Cloudflare",
        host: "api.cloudflare.com",
        auth: AppAuth::Bearer,
        headers: &[],
        params: &[TOKEN],
        token_help_url: "https://dash.cloudflare.com/profile/api-tokens",
        scopes_hint: "A user API token with only the permissions and zones a bruh needs, such as Zone DNS Read.",
        // Verify names the token, not the user: each token is its own id.
        test: AppTest {
            stable_account: false,
            ..test_get("/client/v4/user/tokens/verify", &["/result/id"])
        },
        endpoints: &[
            get("/client/v4/user/tokens/verify"),
            get("/client/v4/accounts"),
            get("/client/v4/accounts/*"),
            get("/client/v4/zones"),
            get("/client/v4/zones/*"),
            get("/client/v4/zones/*/dns_records"),
            get("/client/v4/zones/*/dns_records/*"),
            // Repointing MX or A records can capture the owner's mail and
            // password resets, so a DNS change asks like a send (A1 M4).
            send(POST, "/client/v4/zones/*/dns_records"),
            send(PUT_PATCH_DELETE, "/client/v4/zones/*/dns_records/*"),
        ],
        graphql: None,
        unlisted: unlisted!("Cloudflare"),
        guide: guides::CLOUDFLARE,
    },
    AppConnector {
        id: "slack",
        name: "Slack",
        host: "slack.com",
        auth: AppAuth::Bearer,
        headers: &[],
        params: &[TOKEN],
        token_help_url: "https://api.slack.com/apps",
        scopes_hint: "A user token to act as you or a bot token to post as the app, with only the scopes a bruh needs, such as channels:history.",
        test: AppTest {
            method: "GET",
            path: "/api/auth.test",
            body: None,
            account: &["/user"],
            ok: Some("/ok"),
            tenant: AccountTenant::Workspace("/team"),
            stable_account: true,
        },
        // Slack's Web API takes GET or POST for every method, posting
        // included, so each method is named with both.
        endpoints: &[
            read(GET_POST, "/api/auth.test"),
            read(GET_POST, "/api/conversations.list"),
            read(GET_POST, "/api/conversations.history"),
            read(GET_POST, "/api/conversations.replies"),
            read(GET_POST, "/api/conversations.info"),
            read(GET_POST, "/api/conversations.members"),
            read(GET_POST, "/api/users.list"),
            read(GET_POST, "/api/users.info"),
            read(GET_POST, "/api/users.lookupByEmail"),
            read(GET_POST, "/api/users.getPresence"),
            read(GET_POST, "/api/search.messages"),
            read(GET_POST, "/api/search.files"),
            read(GET_POST, "/api/team.info"),
            read(GET_POST, "/api/reactions.get"),
            read(GET_POST, "/api/pins.list"),
            // A bot token with chat:write.customize could post as anyone
            // (final review A1 M3).
            send(GET_POST, "/api/chat.postMessage").refusing(SLACK_PERSONA),
            send(GET_POST, "/api/chat.update").refusing(SLACK_PERSONA),
            send(GET_POST, "/api/chat.scheduleMessage").refusing(SLACK_PERSONA),
            send(GET_POST, "/api/reactions.add"),
            send(GET_POST, "/api/reactions.remove"),
        ],
        graphql: None,
        unlisted: unlisted!("Slack"),
        guide: guides::SLACK,
    },
    AppConnector {
        id: "figma",
        name: "Figma",
        host: "api.figma.com",
        auth: AppAuth::Header("X-Figma-Token"),
        headers: &[],
        params: &[TOKEN],
        token_help_url: "https://developers.figma.com/docs/rest-api/personal-access-tokens/",
        scopes_hint: "A personal access token with current_user:read and only the file scopes a bruh needs, read only if it only reads.",
        test: test_get("/v1/me", &["/email"]),
        endpoints: &[
            get("/v1/me"),
            get("/v1/files/*"),
            get("/v1/files/*/nodes"),
            get("/v1/files/*/versions"),
            get("/v1/files/*/comments"),
            get("/v1/images/*"),
            get("/v1/teams/*/projects"),
            get("/v1/projects/*/files"),
            send(POST, "/v1/files/*/comments"),
            send(POST, "/v1/files/*/comments/*/reactions"),
        ],
        graphql: None,
        unlisted: unlisted!("Figma"),
        guide: guides::FIGMA,
    },
];

/// The connector with this id.
pub fn connector(id: &str) -> Option<&'static AppConnector> {
    let all: &'static [AppConnector] = &CONNECTORS;
    all.iter().find(|connector| connector.id == id)
}

/// `https://{host}`.
pub fn base_url(
    connector: &AppConnector,
    params: &BTreeMap<String, String>,
) -> Result<String, &'static str> {
    if !params.is_empty() {
        return Err(crate::vault::INVALID_ENTRY);
    }
    Ok(format!("https://{}", connector.host))
}

/// Only the exact hosts in the plugin catalog may be resolved.
pub fn host_declared(host: &str) -> bool {
    CONNECTORS.iter().any(|c| host.eq_ignore_ascii_case(c.host))
}

/// Trim the token and require 8 bytes to 4 KiB of visible ASCII without quotes or backslashes.
pub fn validate_param(param: &AppParam, value: &str) -> Result<String, &'static str> {
    let value = value.trim();
    if param.id != "token" {
        return Err(crate::vault::INVALID_ENTRY);
    }
    if value.is_empty() {
        return Err(ENTER_TOKEN);
    }
    let plain = value
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\'));
    if (MIN_TOKEN_BYTES..=MAX_TOKEN_BYTES).contains(&value.len()) && plain {
        Ok(value.to_string())
    } else {
        Err(TOKEN_SHAPE)
    }
}

/// Shorter secrets can't be scrubbed from replies safely (F8).
const MIN_TOKEN_BYTES: usize = 8;
const MAX_TOKEN_BYTES: usize = 4 * 1024;

#[cfg(test)]
mod tests {
    use super::super::{classify, validate_path, AppCall, APP_METHODS};
    use super::*;

    #[test]
    fn the_catalog_lists_the_six_apps_with_fixed_hosts() {
        let ids: Vec<_> = CONNECTORS.iter().map(|c| c.id).collect();
        assert_eq!(
            ids,
            ["github", "linear", "stripe", "cloudflare", "slack", "figma"]
        );
        for (id, host) in [
            ("notion", "api.notion.com"),
            ("airtable", "api.airtable.com"),
            ("todoist", "api.todoist.com"),
            ("trello", "api.trello.com"),
            ("clickup", "api.clickup.com"),
            ("hubspot", "api.hubapi.com"),
            ("jira", "acme.atlassian.net"),
            ("shopify", "acme.myshopify.com"),
        ] {
            assert!(connector(id).is_none(), "{id}");
            assert!(!host_declared(host), "{host}");
            assert!(super::super::app_logo_svg(id).is_none(), "{id}");
        }
        for host in [
            "evil.com",
            "a.b.atlassian.net",
            "atlassian.net",
            "api.github.com.evil.com",
            "localhost",
        ] {
            assert!(!host_declared(host), "{host}");
        }
        assert!(CONNECTORS.iter().all(|c| c.guide.len() <= 800
            && c.token_help_url.starts_with("https://")
            && !c.scopes_hint.contains(" - ")
            && c.params.iter().any(|p| p.id == "token")));
        // Ruling A replaced `get_is_read` with allowlists: a Slack GET may
        // post, a GitHub GET of a listed endpoint is a read.
        let get = |app: &str, path: &str| {
            let call = AppCall {
                app: app.into(),
                account: None,
                method: "GET".into(),
                path: path.into(),
                query: BTreeMap::new(),
                body: None,
            };
            classify(connector(app).unwrap(), &call)
        };
        assert_eq!(
            get("slack", "/api/chat.postMessage"),
            Ok(AppAction::SendAsOwner)
        );
        assert_eq!(get("github", "/user"), Ok(AppAction::Read));
    }

    #[test]
    fn each_row_matches_its_app_docs() {
        // Checked against each app's public API docs on 2026-11-19 (D3).
        let row = |id: &str| connector(id).unwrap();
        let hosts: Vec<_> = CONNECTORS.iter().map(|c| (c.id, c.host)).collect();
        assert_eq!(
            hosts[..2],
            [("github", "api.github.com"), ("linear", "api.linear.app"),]
        );
        assert_eq!(row("slack").host, "slack.com");
        assert_eq!(row("linear").auth, AppAuth::Header("Authorization"));
        assert_eq!(row("figma").auth, AppAuth::Header("X-Figma-Token"));
        assert_eq!(
            row("github").headers[1],
            ("X-GitHub-Api-Version", "2022-11-28")
        );
        assert_eq!(row("slack").test.ok, Some("/ok"));
        // The tenant each label names (ruling A Task 8 I2, M7). The
        // workspace pointers follow each app's docs; Task 19's live checks
        // confirm them.
        let tenants: Vec<_> = CONNECTORS
            .iter()
            .filter(|c| c.test.tenant != AccountTenant::None)
            .map(|c| (c.id, c.test.tenant))
            .collect();
        assert_eq!(
            tenants,
            [
                (
                    "linear",
                    AccountTenant::Workspace("/data/viewer/organization/urlKey")
                ),
                ("slack", AccountTenant::Workspace("/team")),
            ]
        );
        let unstable: Vec<_> = CONNECTORS
            .iter()
            .filter(|c| !c.test.stable_account)
            .map(|c| c.id)
            .collect();
        assert_eq!(unstable, ["cloudflare"]);
        assert_eq!(row("linear").test.method, "POST");
        assert!(row("figma")
            .token_help_url
            .starts_with("https://developers.figma.com/"));
        assert!(row("figma").scopes_hint.contains("current_user:read"));
        assert!(row("github")
            .scopes_hint
            .contains("separate from the GitHub sign-in"));
    }

    #[test]
    fn every_allowlist_is_well_formed_and_passes_its_own_test_call() {
        for c in &CONNECTORS {
            assert_eq!(
                c.unlisted,
                format!("Bruhs can't call that endpoint of {} yet.", c.name)
            );
            assert!(!c.endpoints.is_empty() || c.graphql.is_some(), "{}", c.id);
            for endpoint in c.endpoints {
                assert!(!endpoint.methods.is_empty(), "{} {}", c.id, endpoint.path);
                assert!(
                    endpoint.methods.iter().all(|m| APP_METHODS.contains(m)),
                    "{} {}",
                    c.id,
                    endpoint.path
                );
                // A pattern with its wildcards filled in is a valid path.
                let filled = endpoint.path.replace("**", "x").replace('*', "x");
                assert!(validate_path(&filled).is_ok(), "{} {}", c.id, endpoint.path);
            }
            // The test call is itself an allowed read.
            let call = AppCall {
                app: c.id.into(),
                account: None,
                method: c.test.method.into(),
                path: c.test.path.into(),
                query: BTreeMap::new(),
                body: c.test.body.map(|body| serde_json::from_str(body).unwrap()),
            };
            assert_eq!(classify(c, &call), Ok(AppAction::Read), "{}", c.id);
        }
    }

    #[test]
    fn each_app_asks_for_the_values_its_accounts_need() {
        for c in &CONNECTORS {
            assert_eq!(c.params, [TOKEN]);
            assert!(host_declared(c.host));
        }
        assert_eq!(
            base_url(connector("stripe").unwrap(), &BTreeMap::new()),
            Ok("https://api.stripe.com".into())
        );

        assert_eq!(validate_param(&TOKEN, ""), Err(ENTER_TOKEN));
        assert_eq!(
            validate_param(&TOKEN, " ghp_abcdefgh\n"),
            Ok("ghp_abcdefgh".into())
        );
        assert_eq!(validate_param(&TOKEN, "short"), Err(TOKEN_SHAPE));
        assert_eq!(validate_param(&TOKEN, "abcd\nefgh"), Err(TOKEN_SHAPE));
        assert_eq!(validate_param(&TOKEN, "abcd\tefgh"), Err(TOKEN_SHAPE));
        assert_eq!(validate_param(&TOKEN, "abcd efgh"), Err(TOKEN_SHAPE));
        assert_eq!(validate_param(&TOKEN, "abcdéfghij"), Err(TOKEN_SHAPE));
        for value in ["abcd\"efgh", "abcdefgh\", oauth_token=\"x", "abcd\\efgh"] {
            assert_eq!(validate_param(&TOKEN, value), Err(TOKEN_SHAPE), "{value}");
        }
        assert_eq!(
            validate_param(&TOKEN, &"x".repeat(4096)).map(|t| t.len()),
            Ok(4096)
        );
        assert_eq!(validate_param(&TOKEN, &"x".repeat(4097)), Err(TOKEN_SHAPE));
        // M1: the copy names the minimum.
        assert!(TOKEN_SHAPE.contains("8 characters"));
        assert!(host_declared("API.GITHUB.COM"));
        assert_eq!(USER_AGENT, "bruhs-ai");
    }
}
