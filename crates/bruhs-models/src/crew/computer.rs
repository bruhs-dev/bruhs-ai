//! Who gets a Computer, how each browser call is gated, and what the
//! Computer tab offers and says. Shared by both apps and the service.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    computer_ready, effective_level, gate, is_local_host, service_notice, settings_commands,
    vault_ready, AccessLevel, BruhAccess, BruhSettings, BruhState, Gate, GatedAction,
    FORGE_COMMAND_HOSTS, LOCAL_HOST_DENIAL,
};
use crate::agent::AgentProvider;
use crate::local_tools::{
    validate_action, validate_browser_url, BrowserAction, BrowserActionKind, ComputerState,
    Control, SecretRef, COMPUTER_VIEWPORT,
};
use crate::reactive::{ReactiveAgent, ReactiveCommand, ReactiveSnapshot};
use crate::vault::{same_origin, SecretField};

/// The tool a bruh's browser calls arrive as.
pub const BRUH_BROWSER_TOOL: &str = "mcp__bruhs_workbench__local_browser";

/// How long an unwatched, unheld browser stays open after its last use.
pub const COMPUTER_IDLE_MS: u64 = 10 * 60 * 1000;
/// The most bruh browsers open at once.
pub const MAX_COMPUTERS: usize = 4;
/// The most live views one browser streams to at once.
pub const MAX_VIEWERS: usize = 4;
/// JPEG quality of live view frames.
pub const SCREENCAST_QUALITY: u8 = 70;
/// The shortest gap between two frames Chrome is acked for, in ms.
pub const MIN_FRAME_MS: u64 = 100;
/// How long a closing browser gets to exit before it is killed, in ms.
pub const CLOSE_GRACE_MS: u64 = 5_000;
/// How often the Computer tab reads the state while no live view runs, so
/// a browser the bruh opens shows up, in ms.
pub const COMPUTER_POLL_MS: u64 = 5_000;

// Model-facing copy.

pub const COMPUTER_OFF_DENIAL: &str =
    "Your computer is off. The owner can turn it on in your Settings.";
pub const NOT_FOR_BRUHS: &str =
    "This browser action isn't available to bruhs. Take a snapshot to read the page.";
pub const UNKNOWN_BROWSER_ACTION: &str = "Use one of the local_browser actions: navigate, snapshot, screenshot, click, click_at, type, key, scroll, fill, logins.";
pub const OWNER_HAS_COMPUTER: &str =
    "The owner has taken control of your computer. Wait for them to hand it back.";
pub const CONTROL_WAIT_EXPIRED: &str =
    "The owner still has your computer. Stop here and say you are waiting for it.";
pub const CLOSED_BY_OWNER: &str =
    "The owner closed your browser. It opens again on your next step.";
pub const ACTION_STOPPED: &str = "Stopped by the owner.";
/// The page target ended while Chrome lived on: a crash, or a page that
/// closed itself.
pub const BROWSER_PAGE_STOPPED: &str =
    "Your browser's page stopped. It opens again on your next step, so try the step again.";
/// The page target ended during a step that acts (input or a navigation),
/// which may have landed first: a click on something that closes the page.
pub const BROWSER_PAGE_CLOSED_DURING_STEP: &str =
    "Your browser's page closed during this step, so the step may have run. It opens again on your next step. Take a snapshot to see where things stand before you do anything else.";
pub const PAGE_CHANGED: &str =
    "The page changed while the owner decided. Take a snapshot and try again.";
/// Input on a page the browser didn't name: nothing can say which site it
/// would act on.
pub const PAGE_UNKNOWN: &str =
    "Your browser didn't say which page it is on. Take a snapshot, then try again.";
/// The command route got a step the gate never let through, or one that
/// already ran.
pub const STEP_NOT_APPROVED: &str = "This browser step wasn't approved.";
/// The command route got a step from a web page, not the bruh's helper.
pub const STEP_FROM_A_PAGE: &str = "Only the bruh's own browser tool can send its steps.";

// Model-facing copy for vault fills.

/// A thread browser got a vault fill or `logins`.
pub const VAULT_FOR_BRUHS: &str = "Vault logins fill only in a bruh's own browser.";
pub const FILL_TEXT_OR_SECRET: &str = "Fill with text or with a vault secret, not both.";
pub const FILL_NEEDS_VALUE: &str = "Fill needs text or a vault secret.";
pub const SUBMIT_NEEDS_SECRET: &str =
    "submit goes with a vault secret. Press Enter with the key action.";
/// A vault fill with `submit` outside a sign-in form, or on a page the bruh
/// typed on itself (ruling A2 I1). Nothing was typed.
pub const SUBMIT_ONLY_SIGNS_IN: &str = "submit works only in a sign-in form you haven't typed in yourself. Fill without submit, then press Enter with the key action.";
/// The `autocomplete` tokens that mark a field of a sign-in step with no
/// password field (a username page, a one-time code page), where a vault
/// fill may still submit.
pub const SIGN_IN_AUTOCOMPLETE: [&str; 3] = ["username", "email", "one-time-code"];
pub const LOGIN_NOT_GRANTED: &str =
    "That vault login isn't granted to you. The owner can grant it in your Settings.";
pub const LOGIN_NO_FIELD: &str = "That login has no such field. logins lists each login's fields.";
pub const LOGIN_WRONG_ORIGIN: &str =
    "That login fills only on its own site. Open its sign-in page first; logins lists it.";
pub const SECRET_FIELD_MISMATCH: &str =
    "Fill a password into a password field, and a username or one-time code into a text field.";
pub const SCREENSHOT_AFTER_FILL: &str =
    "Screenshots are off on this page after a vault fill. Take a snapshot, or go on to the next page.";
pub const FILL_FAILED: &str =
    "The vault value couldn't be typed into that field. Take a snapshot and try again.";
/// A bruh selector on a document a vault fill touched that could read the
/// value back ([`selector_reads_values`]).
pub const SELECTOR_AFTER_FILL: &str =
    "After a vault fill, pick elements on this page by id, class, tag, position or an exact attribute such as [type=password] or [name=user], never value or value states such as :valid. Take a snapshot to find them.";
/// A vault fill into a field whose form says it sends with GET, which would
/// put the value in the page address.
pub const FILL_GET_FORM: &str =
    "That field's form sends with GET, which would put the value in the page address, so the vault won't fill it. Stop here and tell the owner.";
pub const ONE_PASSWORD_NEEDS_OWNER: &str =
    "1Password needs the owner to sign in on this computer. Stop here and say so.";
pub const ONE_PASSWORD_UNAVAILABLE: &str =
    "1Password isn't set up for that login on this computer. Stop here and tell the owner.";
pub const KEYCHAIN_NEEDS_OWNER: &str =
    "The keychain needs the owner to allow access on this computer. Stop here and say so.";
pub const VAULT_READ_FAILED: &str =
    "Bruhs couldn't read that vault login. Stop here and tell the owner.";
/// `logins` couldn't list the bruh's logins (ruling BC M6).
pub const LOGINS_LIST_FAILED: &str =
    "Bruhs couldn't list the vault logins. Stop here and tell the owner.";
/// A browser step that outlasted its time, or a vault fill that did before
/// it began to type: nothing of it ran.
pub const ACTION_TIMED_OUT: &str = "Browser action timed out. Check the page and retry.";
/// A vault fill cut off while it typed: the login may be in the page, or
/// submitted. Not a retry, which would sign in again.
pub const FILL_MAY_HAVE_RUN: &str =
    "The login may have been typed. Take a snapshot before trying again.";
/// The run preamble's paragraph for a bruh whose Computer is on and that
/// has a usable login.
pub const VAULT_PREAMBLE: &str = "Your browser can sign in with vault logins. `logins` lists the ones you may use; `fill` with `secret: {login_id, field}` types one into a field on that login's own site. Add `submit: true` only in a sign-in form you haven't typed in yourself; otherwise fill, then press Enter with the `key` action. You never see the values. If a fill says the owner is needed, stop and say so.";

/// A vault login a bruh may fill, as `logins` lists it and the gate checks
/// a fill against it. Never a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginTarget {
    pub login_id: String,
    pub name: String,
    /// The sign-in page.
    pub url: String,
    /// `scheme://host[:port]`, the only origin it fills on.
    pub origin: String,
    pub fields: Vec<SecretField>,
}

/// What the bruh's next browser call learns after the owner hands back.
#[must_use]
pub fn handed_back_note(url: &str) -> String {
    format!(
        "The owner used your computer and handed it back. It is now on {url}. Take a snapshot before you act."
    )
}

// App copy.

pub const COMPUTER_TAB: &str = "Computer";
pub const COMPUTER_SWITCH: &str = "Computer";
pub const COMPUTER_HINT: &str = "Its own browser, which keeps its logins. Watch it and take control in the Computer tab. At Full it acts without asking on sites you sign in to there.";
pub const OPEN_BROWSER: &str = "Open browser";
pub const CLOSE_BROWSER: &str = "Close browser";
pub const TAKE_CONTROL: &str = "Take control";
pub const HAND_BACK: &str = "Hand back";
pub const OPEN_IN_WINDOW: &str = "Open in a window";
pub const BACK: &str = "Back";
pub const RELOAD: &str = "Reload";
pub const ADDRESS_LABEL: &str = "Address";
pub const LIVE_VIEW_LABEL: &str = "Live view";
pub const LIVE_VIEW_HINT: &str = "Keys go to the page. Press F6 to leave.";
pub const TAKE_CONTROL_FIRST: &str = "Take control to use the page.";
pub const USE_THE_WINDOW: &str = "Use the window.";
pub const COMPUTERS_FULL: &str = "Four bruh browsers are open. Close one in its Computer tab.";
pub const VIEWERS_FULL: &str = "Four live views are open for this browser. Close one first.";
pub const LIVE_VIEW_ENDED: &str = "This live view has ended. Open the browser again.";
/// The live view didn't acknowledge a frame within the tool deadline.
pub const LIVE_VIEW_STALLED: &str = "The live view stopped showing frames. Open it again.";
/// A page from another site asked for a live view.
pub const LIVE_VIEW_FOREIGN_PAGE: &str = "This page can't open the live view.";
/// A request to open, take, hand back or close a bruh's Computer from a
/// page that isn't the owner's own app (ruling BC I1).
pub const COMPUTER_OWNER_ONLY: &str = "Open Bruhs from its own address to use a bruh's Computer.";
/// The live view sent something other than an acknowledgement or input.
pub const LIVE_VIEW_UNREADABLE: &str = "The live view sent a message the server can't read.";
/// The desktop's live view speaks plain `ws://` to a local server only.
pub const LIVE_VIEW_NEEDS_HTTP: &str = "The live view needs an http:// server address.";
/// The live view's socket couldn't be opened.
pub const LIVE_VIEW_UNREACHABLE: &str = "The live view can't reach the server. Try again.";
pub const TURN_ON_IN_SETTINGS: &str = "Turn on Computer in the bruh's Settings.";
/// This system lacks what a bruh's browser needs: the network guard's read
/// of this computer's addresses and the recovery of a crashed browser's
/// profile. Both exist only on macOS and Linux so far.
pub const COMPUTER_UNSUPPORTED: &str = "Computer works only on macOS and Linux for now.";
/// A launch whose traffic didn't reach the network guard: a Chrome policy
/// (an organization's proxy settings) wins over the guard's proxy flag.
pub const PROXY_POLICY_OVERRIDE: &str =
    "Chrome's proxy is set by your organization, so Bruhs won't open a bruh's browser.";

pub const NEEDS_CLAUDE: &str = "Computer needs a Claude model.";
const NEEDS_ASK_OR_FULL: &str = "Computer needs Ask first or Full access.";

/// Why a bruh at `level` on `provider` can't have a Computer, if it can't.
/// The provider comes first, since a level change can't fix it.
#[must_use]
pub fn computer_unavailable(level: AccessLevel, provider: AgentProvider) -> Option<&'static str> {
    if provider != AgentProvider::Claude {
        Some(NEEDS_CLAUDE)
    } else if level == AccessLevel::ReadOnly {
        Some(NEEDS_ASK_OR_FULL)
    } else {
        None
    }
}

/// Whether the Computer switch in a bruh's Settings should follow the
/// stored value: while it is `off`, while the owner hasn't changed it since
/// the form was filled (`switch == filled`), or once the owner's value
/// matches the stored one. `Some` is then the value to show and to count as
/// filled from. Save sends SetComputer only for a change made there, so it
/// never puts back a value another app replaced. Both apps use this rule.
#[must_use]
pub fn computer_switch_follows(
    switch: bool,
    filled: bool,
    stored: bool,
    off: bool,
) -> Option<bool> {
    (off || switch == filled || switch == stored).then_some(stored)
}

/// Why the Computer switch in a bruh's Settings can't work, if it can't:
/// the model or level first, since the owner can change those there, then
/// an older service, then a system that runs no bruh browser
/// (`unsupported`, from the last [`ComputerState`] read). Both apps show
/// this one reason.
#[must_use]
pub fn computer_switch_reason(
    level: AccessLevel,
    provider: AgentProvider,
    protocol: Option<u32>,
    unsupported: bool,
) -> Option<&'static str> {
    computer_unavailable(level, provider)
        .or_else(|| computer_reason(protocol))
        .or_else(|| unsupported.then_some(COMPUTER_UNSUPPORTED))
}

/// Whether the Computer switch in a bruh's Settings is off (disabled): the
/// model or level can't have a Computer, or the service doesn't run one
/// (an unknown version counts as not yet). An unsupported system leaves
/// it usable, so a Computer switched on there can still be switched off.
#[must_use]
pub fn computer_switch_off(
    level: AccessLevel,
    provider: AgentProvider,
    protocol: Option<u32>,
) -> bool {
    computer_unavailable(level, provider).is_some() || !protocol.is_some_and(computer_ready)
}

/// What Save sends for a bruh's Settings: [`settings_commands`], without
/// SetComputer or SetVault for a service that doesn't know it.
#[must_use]
pub fn settings_commands_for(
    protocol: Option<u32>,
    agent: &ReactiveAgent,
    state: &BruhState,
    edited: &BruhSettings,
) -> Vec<ReactiveCommand> {
    let computer = protocol.is_some_and(computer_ready);
    let vault = protocol.is_some_and(vault_ready);
    settings_commands(agent, state, edited)
        .into_iter()
        .filter(|command| match command {
            ReactiveCommand::SetComputer { .. } => computer,
            ReactiveCommand::SetVault { .. } => vault,
            _ => true,
        })
        .collect()
}

/// What the Computer tab knows of a bruh's Computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComputerGate {
    pub name: String,
    /// The Settings switch as stored.
    pub switched_on: bool,
    /// Why the bruh's model or level keeps a switched-on Computer off.
    pub blocked: Option<&'static str>,
    /// The service runs Computers. An unknown version counts as not yet.
    pub ready: bool,
    /// Why Computers are off on an older service.
    pub reason: Option<&'static str>,
}

impl ComputerGate {
    /// Switched on, and available to the bruh.
    #[must_use]
    pub fn on(&self) -> bool {
        self.switched_on && self.blocked.is_none()
    }

    /// On, on a service that runs it: the tab offers it and streams it.
    #[must_use]
    pub fn works(&self) -> bool {
        self.on() && self.ready
    }
}

/// Bruh `agent_id`'s Computer as the snapshot and the service's `protocol`
/// have it. An agent the snapshot doesn't list counts as Claude; a bruh it
/// doesn't list has no name and its Computer off.
#[must_use]
pub fn computer_gate(
    snapshot: Option<&ReactiveSnapshot>,
    agent_id: &str,
    protocol: Option<u32>,
) -> ComputerGate {
    let bruh = snapshot.and_then(|snapshot| {
        let bruh = snapshot
            .bruhs
            .iter()
            .find(|bruh| bruh.agent_id == agent_id)?;
        let provider = snapshot
            .agents
            .iter()
            .find(|agent| agent.id == agent_id)
            .map_or(AgentProvider::Claude, |agent| {
                AgentProvider::for_model(&agent.model)
            });
        Some((
            bruh.name.clone(),
            bruh.computer,
            computer_unavailable(effective_level(bruh.access.level, provider), provider),
        ))
    });
    let (name, switched_on, blocked) = bruh.unwrap_or_default();
    ComputerGate {
        name,
        switched_on,
        blocked,
        ready: protocol.is_some_and(computer_ready),
        reason: computer_reason(protocol),
    }
}

/// Whether a bruh's Computer is on: switched on, and available to it.
#[must_use]
pub fn computer_on(on: bool, access: &BruhAccess, provider: AgentProvider) -> bool {
    on && computer_unavailable(effective_level(access.level, provider), provider).is_none()
}

/// Why the Computer is off on this service: an older service's update
/// notice once its version is known, and `None` while the Computer works or
/// the version is still unknown.
#[must_use]
pub fn computer_reason(protocol: Option<u32>) -> Option<&'static str> {
    let protocol = protocol.filter(|protocol| !computer_ready(*protocol))?;
    service_notice(protocol, None).map(|notice| notice.message())
}

/// Whether `host` is GitHub, GitLab or one of their subdomains, where a
/// page acts in the owner's name. A port (`github.com:443`), a trailing dot
/// and case are ignored.
#[must_use]
pub fn is_forge_host(host: &str) -> bool {
    let host = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') && port.bytes().all(|b| b.is_ascii_digit()) => {
            name
        }
        _ => host,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    FORGE_COMMAND_HOSTS.iter().any(|forge| {
        host == *forge
            || host
                .strip_suffix(forge)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

/// The host of a page URL, lowercased, without its port or login.
pub(super) fn page_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Whether two page URLs are on the same host, as the gate tells pages
/// apart. Two pages whose host is unknown count as the same.
#[must_use]
pub fn same_page_host(a: Option<&str>, b: Option<&str>) -> bool {
    a.and_then(page_host) == b.and_then(page_host)
}

/// The gate for one browser call of a bruh run. `input` is the tool's input
/// (`{"command": {…}}`); `page_url` is the page the call acts on, if known.
/// Input on a page whose host is unknown follows the forge rule, since the
/// page may be GitHub or GitLab; `about:blank` is a known, plain page.
///
/// A vault fill is never asked about: it runs when `login` is the usable
/// login it names, has the field and the page is on its exact origin, and
/// is refused otherwise. The forge rule doesn't apply to it.
#[must_use]
pub fn browser_gate(
    access: &BruhAccess,
    provider: AgentProvider,
    computer: bool,
    input: &Value,
    page_url: Option<&str>,
    login: Option<&LoginTarget>,
) -> Gate {
    let level = effective_level(access.level, provider);
    if let Some(reason) = computer_unavailable(level, provider) {
        return Gate::Deny(reason);
    }
    if !computer {
        return Gate::Deny(COMPUTER_OFF_DENIAL);
    }
    let Ok(action) = serde_json::from_value::<BrowserAction>(input["command"].clone()) else {
        return Gate::Deny(UNKNOWN_BROWSER_ACTION);
    };
    if !action.for_bruhs() {
        return Gate::Deny(NOT_FOR_BRUHS);
    }
    if let Err(reason) = validate_action(&action, COMPUTER_VIEWPORT) {
        return Gate::Deny(reason);
    }
    if let Some((_, secret, _)) = action.secret_fill() {
        return secret_fill_gate(secret, page_url, login);
    }
    // A backstop: `validate_action` already refuses these, and more strictly.
    if let BrowserAction::Navigate { url } = &action {
        if let Err(reason) = validate_browser_url(url) {
            return Gate::Deny(reason);
        }
        if page_host(url).is_some_and(|host| is_local_host(&host)) {
            return Gate::Deny(LOCAL_HOST_DENIAL);
        }
    }
    match action.kind() {
        BrowserActionKind::Read => Gate::Allow,
        BrowserActionKind::Navigate => gate(access, level, GatedAction::Write),
        BrowserActionKind::Input
            if page_url
                .and_then(page_host)
                .is_none_or(|host| is_forge_host(&host)) =>
        {
            if level == AccessLevel::Full && access.send_as_me && access.can_deliver {
                Gate::Allow
            } else {
                Gate::Approve
            }
        }
        BrowserActionKind::Input => gate(access, level, GatedAction::Write),
        BrowserActionKind::Script => Gate::Deny(NOT_FOR_BRUHS),
    }
}

/// Whether a vault fill may run: never asked, only allowed or refused.
fn secret_fill_gate(
    secret: &SecretRef,
    page_url: Option<&str>,
    login: Option<&LoginTarget>,
) -> Gate {
    if page_url.is_none() {
        return Gate::Deny(PAGE_UNKNOWN);
    }
    let Some(login) = login.filter(|login| login.login_id == secret.login_id) else {
        return Gate::Deny(LOGIN_NOT_GRANTED);
    };
    if !login.fields.contains(&secret.field) {
        return Gate::Deny(LOGIN_NO_FIELD);
    }
    if !same_origin(page_url, &login.origin) {
        return Gate::Deny(LOGIN_WRONG_ORIGIN);
    }
    Gate::Allow
}

/// The input types a vault fill may type `field` into (D10). An input with
/// no type, or one Chrome doesn't know, reads as `text`.
#[must_use]
pub fn secret_input_types(field: SecretField) -> &'static [&'static str] {
    match field {
        SecretField::Password => &["password"],
        SecretField::Username => &["text", "email", "tel", "search"],
        SecretField::Totp => &["text", "tel", "number", "password"],
    }
}

/// Whether a vault fill of `field` must never sit in a form that sends with
/// GET, where submitting puts it in the page address ([`FILL_GET_FORM`]).
/// A username is metadata.
#[must_use]
pub fn stays_out_of_addresses(field: SecretField) -> bool {
    field != SecretField::Username
}

/// The pseudo-classes whose match depends on what a field holds.
const VALUE_STATES: [&str; 10] = [
    ":valid",
    ":invalid",
    ":user-valid",
    ":user-invalid",
    ":placeholder-shown",
    ":in-range",
    ":out-of-range",
    ":blank",
    ":autofill",
    ":-webkit-autofill",
];

/// The attributes an attribute selector may name on a filled document:
/// ones no framework or masking library mirrors a field's value into.
const SAFE_ATTRIBUTES: [&str; 10] = [
    "type",
    "name",
    "id",
    "for",
    "autocomplete",
    "role",
    "placeholder",
    "aria-label",
    "data-testid",
    "inputmode",
];

/// Whether a selector's match count could tell what a filled field holds:
/// a value state, an attribute selector outside the exact-match allowlist
/// (`safe_attribute`), or an escape, comment or quote outside one that
/// could spell either. Refused with [`SELECTOR_AFTER_FILL`] on a document a
/// vault fill touched. Anything that doesn't parse is refused.
#[must_use]
pub fn selector_reads_values(selector: &str) -> bool {
    let lower = selector.to_ascii_lowercase();
    if lower.contains('\\')
        || lower.contains("/*")
        || VALUE_STATES.iter().any(|state| lower.contains(state))
    {
        return true;
    }
    let mut rest = lower.as_str();
    loop {
        // Outside brackets, a stray `]` or a quote means it didn't parse.
        let Some(at) = rest.find(['[', ']', '"', '\'']) else {
            return false;
        };
        if !rest[at..].starts_with('[') {
            return true;
        }
        match safe_attribute(&rest[at + 1..]) {
            Some(after) => rest = after,
            None => return true,
        }
    }
}

/// One attribute selector's inside, after its `[`, when it reads
/// `ws* NAME ws* ("=" ws* VALUE ws* (i|s)? ws*)? "]"` with NAME in
/// [`SAFE_ATTRIBUTES`] and VALUE an identifier or a quoted string with no
/// backslash, bracket, newline or quote of its own kind. Only `=`: every
/// other operator matches a prefix or a part. Returns what follows `]`.
fn safe_attribute(inside: &str) -> Option<&str> {
    let ident = |text: &str| -> usize {
        text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(text.len())
    };
    let rest = inside.trim_start();
    let name_len = ident(rest);
    if !SAFE_ATTRIBUTES.contains(&&rest[..name_len]) {
        return None;
    }
    let rest = rest[name_len..].trim_start();
    if let Some(after) = rest.strip_prefix(']') {
        return Some(after);
    }
    let rest = rest.strip_prefix('=')?.trim_start();
    let rest = match rest.chars().next()? {
        quote @ ('"' | '\'') => {
            let body = &rest[1..];
            let end = body.find(quote)?;
            if body[..end].contains(['\\', '[', ']', '\n', '\r', '\x0c']) {
                return None;
            }
            &body[end + 1..]
        }
        _ => {
            let len = ident(rest);
            if len == 0 {
                return None;
            }
            &rest[len..]
        }
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix(['i', 's']).map_or(rest, str::trim_start);
    rest.strip_prefix(']')
}

/// An approval card's summary of a browser call, before it is cut to size.
pub(super) fn browser_summary(input: &Value) -> Option<String> {
    let action = serde_json::from_value::<BrowserAction>(input["command"].clone()).ok()?;
    let what = match &action {
        BrowserAction::Navigate { url } => return Some(format!("Open {url}")),
        BrowserAction::Click { selector } => format!("Click {selector}"),
        BrowserAction::ClickAt { x, y } => format!("Click at {x}, {y}"),
        BrowserAction::Type { .. } => "Type".to_string(),
        BrowserAction::Key { key } => format!("Press {key}"),
        BrowserAction::Fill {
            selector,
            text: None,
            ..
        } => format!("Fill {selector} from the vault"),
        BrowserAction::Fill { selector, .. } => format!("Fill {selector}"),
        BrowserAction::Logins => return Some("List vault logins".to_string()),
        BrowserAction::Scroll { .. } => "Scroll".to_string(),
        BrowserAction::Snapshot => "Read the page".to_string(),
        BrowserAction::Screenshot => "Take a screenshot".to_string(),
        BrowserAction::Evaluate { .. } | BrowserAction::Console | BrowserAction::Network => {
            return None
        }
    };
    Some(match input["page_url"].as_str().and_then(page_host) {
        Some(host) => format!("{what} on {host}"),
        None => what,
    })
}

/// What a browser call's card shows in full: the text it types or fills,
/// or a URL to open whose summary is longer than `summary_max` characters.
pub(super) fn browser_detail(input: &Value, summary_max: usize) -> Option<String> {
    match serde_json::from_value::<BrowserAction>(input["command"].clone()).ok()? {
        BrowserAction::Type { text, .. } => Some(text),
        // A vault fill has no text, and its value is never on the call.
        BrowserAction::Fill { text, .. } => text,
        BrowserAction::Navigate { url } => browser_summary(input)
            .is_some_and(|summary| summary.chars().count() > summary_max)
            .then_some(url),
        _ => None,
    }
}

/// What the Computer tab offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ComputerControls {
    pub open: bool,
    pub close: bool,
    pub take: bool,
    pub hand_back: bool,
    /// Open in a window; desktop only.
    pub window: bool,
    /// The address bar, Back and Reload.
    pub navigate: bool,
    /// Owner input into the live view.
    pub input: bool,
}

/// What the Computer tab offers for `state`. Nothing while the Computer is
/// off or the service can't run it (`ready`); `desktop` adds Open in a
/// window, which web can't do.
#[must_use]
pub fn computer_controls(
    state: Option<&ComputerState>,
    on: bool,
    ready: bool,
    desktop: bool,
) -> ComputerControls {
    // A system that runs no bruh browser: nothing to open.
    if !(on && ready) || state.is_some_and(|state| state.unsupported) {
        return ComputerControls::default();
    }
    let Some(state) = state.filter(|state| state.session_id.is_some()) else {
        return ComputerControls {
            open: true,
            ..ComputerControls::default()
        };
    };
    if state.headed {
        return ComputerControls {
            close: true,
            hand_back: true,
            ..ComputerControls::default()
        };
    }
    match state.control {
        Control::Bruh => ComputerControls {
            close: true,
            take: true,
            window: desktop,
            ..ComputerControls::default()
        },
        Control::Owner => ComputerControls {
            close: true,
            hand_back: true,
            navigate: true,
            input: true,
            window: desktop,
            ..ComputerControls::default()
        },
        // A newer service's control: only Close is safe to offer.
        Control::Other => ComputerControls {
            close: true,
            ..ComputerControls::default()
        },
    }
}

/// The line at the top of the Computer tab: an older service's notice, a
/// switch that is off, the reason a switched-on Computer can't work (its
/// model or level), the browser's error, or what the browser is doing.
#[must_use]
pub fn computer_status_line(gate: &ComputerGate, state: Option<&ComputerState>) -> String {
    if !gate.ready {
        return gate.reason.unwrap_or_default().to_string();
    }
    if !gate.switched_on {
        return "Computer is off. Turn it on in Settings.".to_string();
    }
    if let Some(blocked) = gate.blocked {
        return blocked.to_string();
    }
    let name = gate.name.as_str();
    if let Some(error) = state.and_then(|state| state.error.as_deref()) {
        return error.to_string();
    }
    match state.filter(|state| state.session_id.is_some()) {
        None => format!(
            "The browser is closed. {name} opens it on its next step, or you can open it now."
        ),
        Some(state) if state.headed => {
            "The browser is open in a window on this computer. Hand back when you're done."
                .to_string()
        }
        Some(state) => match state.control {
            Control::Bruh => format!("{name} has the browser."),
            Control::Owner => format!("You have control. {name} waits until you hand it back."),
            Control::Other => format!("{name}'s browser is open."),
        },
    }
}

/// The line under the live view: its keys while the owner's input goes to
/// a `focused` view, the window while the browser shows in one, or Take
/// control while the bruh has it.
#[must_use]
pub fn computer_hint(
    controls: ComputerControls,
    state: Option<&ComputerState>,
    focused: bool,
) -> Option<&'static str> {
    if controls.input {
        focused.then_some(LIVE_VIEW_HINT)
    } else if state.is_some_and(|state| state.headed) {
        Some(USE_THE_WINDOW)
    } else if controls.take {
        Some(TAKE_CONTROL_FIRST)
    } else {
        None
    }
}

/// What Delete asks before a bruh goes.
#[must_use]
pub fn delete_bruh_confirm(name: &str) -> String {
    format!(
        "Delete {name}? Its chat, memory, browser, own vault entries and private work folder go with it. A folder you chose stays."
    )
}

/// The confirm's buttons: Delete goes ahead, Keep is the safe choice.
pub const DELETE_BRUH_YES: &str = "Delete";
pub const DELETE_BRUH_NO: &str = "Keep";

/// How a proposal to delete an agent reads.
#[must_use]
pub fn delete_agent_line(name: &str) -> String {
    format!("Delete {name}, its subscriptions and its private folder and browser.")
}

/// How a proposal to delete agent `id` reads: by its name, or by its id
/// when the app hasn't loaded it.
#[must_use]
pub fn delete_agent_line_for(snapshot: Option<&ReactiveSnapshot>, id: &str) -> String {
    let name = snapshot
        .and_then(|snapshot| snapshot.agents.iter().find(|agent| agent.id == id))
        .map_or(id, |agent| agent.name.as_str());
    delete_agent_line(name)
}

#[cfg(test)]
mod tests;
