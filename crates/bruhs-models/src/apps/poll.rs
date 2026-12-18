//! App poll sources (D20): the built-in queries a routine can watch, their
//! limits, the line both apps show for one, and the editor's form rules.
//!
//! A poll uses the owner's own account, so it needs no bruh grant; core
//! polls it from Task 10 and refuses any save of one that isn't the owner's.

use super::page::{
    account_order, app_account_name, mailbox_account, mailbox_choice_label, with_account_state,
    AppsListing,
};
use crate::reactive::SourceKind;
use crate::secrets::review_text;
use crate::vault::CredentialScope;
use serde::{Deserialize, Serialize};

/// What an app poll watches. GitHub queries go with the `github` app, new
/// mail with `mail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppQuery {
    GithubIssues { repo: String },
    GithubPulls { repo: String },
    NewMail,
}

/// The app id for the GitHub queries.
pub const POLL_APP_GITHUB: &str = "github";
/// The app id for new mail, read from the existing mail store.
pub const POLL_APP_MAIL: &str = "mail";

pub const APP_POLL_MIN_MS: u64 = 60_000;
pub const APP_POLL_DEFAULT_MS: u64 = 300_000;
pub const APP_POLL_MAX_MS: u64 = 86_400_000;
/// The most new items one poll emits, oldest first; fewer when the run
/// queue has less room for its subscribers (final review A2 I2).
pub const APP_POLL_MAX_ITEMS: usize = 20;
/// An app source's status while the run queue has no room for its next
/// items: the poll reads nothing until it has.
pub const APP_POLL_WAITING: &str =
    "New items are waiting for room in the run queue. Review or cancel waiting runs.";
/// Each part of `owner/name`.
const REPO_PART_MAX_CHARS: usize = 100;
/// The editor's interval, in whole minutes.
const MINUTES_MAX: u64 = 1_440;
const MINUTE_MS: u64 = 60_000;
/// The longest account id a poll keeps.
const ACCOUNT_MAX_CHARS: usize = 128;

// App copy.
pub const SOURCE_KIND_APP: &str = "Plugin";
/// The kind label of a source a newer Bruhs wrote.
pub const SOURCE_KIND_OTHER: &str = "Other";
pub const WATCH_LABEL: &str = "Watch";
pub const POLL_ACCOUNT_LABEL: &str = "Account";
pub const REPO_LABEL: &str = "Repository";
pub const REPO_HINT: &str = "owner/name";
pub const MINUTES_LABEL: &str = "Check every (minutes)";
/// A source whose kind a newer Bruhs wrote: shown read only, never saved
/// (ruling F3).
pub const FROM_NEWER_SOURCE: &str = "This source comes from a newer Bruhs. Update to change it.";
pub const REPO_SHAPE: &str = "Use owner/name for the repository.";
pub const POLL_INTERVAL_RANGE: &str = "Check at most once a minute and at least once a day.";
pub const POLL_ACCOUNT_NEEDED: &str = "Choose an account.";
pub const POLL_WATCH_MISMATCH: &str = "That watch doesn't go with that plugin.";
/// The simple editor's "Starts when" choice for an app poll.
pub const STARTS_WHEN_APP: &str = "GitHub or email has something new";
/// A GitHub watch with no account to poll with: polls use a Global one.
pub const NO_GITHUB_ACCOUNTS: &str =
    "No GitHub account to watch with. Connect one in Settings, Plugins, for Bruhs you grant it to.";
/// Asked before an editor changes the type of a newer Bruhs' source, which
/// replaces what that Bruhs saved (ruling A Task 5).
pub const CHANGE_NEWER_SOURCE: &str =
    "This source comes from a newer Bruhs. Changing its type replaces it for good.";
pub const CHANGE_TYPE: &str = "Change type";
const YOUR_MAIL: &str = "your mail";

// Model-facing status copy (D20).
pub const APP_POLL_ACCOUNT_GONE: &str = "That account is gone. Choose another in the routine.";
pub const APPS_NOT_ON_SERVER: &str = "Plugins aren't available on this server.";

/// Checks an app poll before it is saved: the watch goes with the app, an
/// account is chosen, the repository is `owner/name` and the interval is
/// between a minute and a day.
pub fn validate_app_poll(
    app: &str,
    account: &str,
    query: &AppQuery,
    poll_ms: u64,
) -> Result<(), &'static str> {
    let fits = match query {
        AppQuery::GithubIssues { .. } | AppQuery::GithubPulls { .. } => app == POLL_APP_GITHUB,
        AppQuery::NewMail => app == POLL_APP_MAIL,
    };
    if !fits {
        return Err(POLL_WATCH_MISMATCH);
    }
    let chars = account.chars().count();
    if account.trim() != account
        || chars == 0
        || chars > ACCOUNT_MAX_CHARS
        || review_text(account) != account
    {
        return Err(POLL_ACCOUNT_NEEDED);
    }
    if let AppQuery::GithubIssues { repo } | AppQuery::GithubPulls { repo } = query {
        if !repo_fits(repo) {
            return Err(REPO_SHAPE);
        }
    }
    if !(APP_POLL_MIN_MS..=APP_POLL_MAX_MS).contains(&poll_ms) {
        return Err(POLL_INTERVAL_RANGE);
    }
    Ok(())
}

fn repo_fits(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [owner, name].into_iter().all(|part| {
        let chars = part.chars().count();
        (1..=REPO_PART_MAX_CHARS).contains(&chars)
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    })
}

/// The line both apps show for an app poll. `account_label` names the
/// mailbox; without one it reads "your mail".
pub fn describe_app_poll(query: &AppQuery, account_label: Option<&str>) -> String {
    match query {
        AppQuery::GithubIssues { repo } => format!("GitHub: new issues in {repo}"),
        AppQuery::GithubPulls { repo } => format!("GitHub: new pull requests in {repo}"),
        AppQuery::NewMail => format!("Email: new mail in {}", account_label.unwrap_or(YOUR_MAIL)),
    }
}

/// The line the advanced source editor shows, read only and with Save off,
/// for a source it can't change: an app poll (edited in a routine's
/// editor) and a newer Bruhs' kind (ruling F18). `None` for every other
/// kind.
pub fn source_read_only(kind: &SourceKind) -> Option<String> {
    match kind {
        SourceKind::AppPoll { query, .. } => Some(describe_app_poll(query, None)),
        SourceKind::Other => Some(FROM_NEWER_SOURCE.into()),
        _ => None,
    }
}

/// The editor's choice of what to watch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PollWatch {
    #[default]
    GithubIssues,
    GithubPulls,
    NewMail,
}

pub fn watch_label(watch: PollWatch) -> &'static str {
    match watch {
        PollWatch::GithubIssues => "New GitHub issues",
        PollWatch::GithubPulls => "New GitHub pull requests",
        PollWatch::NewMail => "New email",
    }
}

/// The App source editor's fields as typed. `repo` is ignored for new mail.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppPollForm {
    pub watch: PollWatch,
    pub account: String,
    pub repo: String,
    pub minutes: String,
}

/// Builds the source the form describes, or the first thing to fix.
pub fn poll_form_kind(form: &AppPollForm) -> Result<SourceKind, &'static str> {
    let repo = || form.repo.trim().to_owned();
    let (app, query) = match form.watch {
        PollWatch::GithubIssues => (POLL_APP_GITHUB, AppQuery::GithubIssues { repo: repo() }),
        PollWatch::GithubPulls => (POLL_APP_GITHUB, AppQuery::GithubPulls { repo: repo() }),
        PollWatch::NewMail => (POLL_APP_MAIL, AppQuery::NewMail),
    };
    let minutes = form
        .minutes
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|minutes| (1..=MINUTES_MAX).contains(minutes))
        .ok_or(POLL_INTERVAL_RANGE)?;
    let poll_ms = minutes * MINUTE_MS;
    let account = form.account.trim();
    validate_app_poll(app, account, &query, poll_ms)?;
    Ok(SourceKind::AppPoll {
        app: app.into(),
        account: account.into(),
        query,
        poll_ms,
    })
}

/// The form an app poll opens with; `None` for any other kind. An interval
/// that isn't whole minutes shows rounded to the nearest one.
pub fn poll_form_for(kind: &SourceKind) -> Option<AppPollForm> {
    let SourceKind::AppPoll {
        account,
        query,
        poll_ms,
        ..
    } = kind
    else {
        return None;
    };
    let (watch, repo) = match query {
        AppQuery::GithubIssues { repo } => (PollWatch::GithubIssues, repo.clone()),
        AppQuery::GithubPulls { repo } => (PollWatch::GithubPulls, repo.clone()),
        AppQuery::NewMail => (PollWatch::NewMail, String::new()),
    };
    let minutes = poll_ms.saturating_add(MINUTE_MS / 2) / MINUTE_MS;
    Some(AppPollForm {
        watch,
        account: account.clone(),
        repo,
        minutes: minutes.clamp(1, MINUTES_MAX).to_string(),
    })
}

/// A new App source's form: new GitHub issues, checked at the default
/// interval.
#[must_use]
pub fn new_poll_form() -> AppPollForm {
    AppPollForm {
        minutes: (APP_POLL_DEFAULT_MS / MINUTE_MS).to_string(),
        ..AppPollForm::default()
    }
}

/// The accounts a watch can poll with, as `(id, label)`: Global GitHub
/// accounts by name for the GitHub watches, mailboxes for new email. A
/// poll runs as the owner, so a bruh's own account is never offered.
#[must_use]
pub fn poll_account_choices(watch: PollWatch, listing: &AppsListing) -> Vec<(String, String)> {
    if watch == PollWatch::NewMail {
        return listing
            .mailboxes
            .iter()
            .map(|mailbox| (mailbox.mailbox_id.clone(), mailbox_choice_label(mailbox)))
            .collect();
    }
    let mut accounts: Vec<_> = listing
        .accounts
        .iter()
        .filter(|account| {
            account.app == POLL_APP_GITHUB && account.scope == CredentialScope::Global
        })
        .collect();
    accounts.sort_by(|a, b| account_order(a, b));
    accounts
        .into_iter()
        .map(|account| {
            let label = with_account_state(app_account_name(account), account.state);
            (account.id.clone(), label)
        })
        .collect()
}

/// The account picker's choices as `(id, label)`: "Choose an account."
/// first, then the watch's accounts. An account the form holds that the
/// listing no longer offers shows as gone, so the picker never claims a
/// choice it doesn't have.
#[must_use]
pub fn poll_account_options(form: &AppPollForm, listing: &AppsListing) -> Vec<(String, String)> {
    let choices = poll_account_choices(form.watch, listing);
    let gone = (!form.account.is_empty() && !choices.iter().any(|(id, _)| *id == form.account))
        .then(|| (form.account.clone(), APP_POLL_ACCOUNT_GONE.to_owned()));
    std::iter::once((String::new(), POLL_ACCOUNT_NEEDED.to_owned()))
        .chain(gone)
        .chain(choices)
        .collect()
}

/// `form` with `watch` chosen. The account stays only while the new watch
/// still offers it, since a GitHub account can't watch mail.
#[must_use]
pub fn poll_form_with_watch(
    form: &AppPollForm,
    watch: PollWatch,
    listing: Option<&AppsListing>,
) -> AppPollForm {
    let keeps = listing.is_some_and(|listing| {
        poll_account_choices(watch, listing)
            .iter()
            .any(|(id, _)| *id == form.account)
    });
    AppPollForm {
        watch,
        account: if keeps {
            form.account.clone()
        } else {
            String::new()
        },
        ..form.clone()
    }
}

/// Refuses a poll whose account the loaded listing no longer offers for
/// its watch, before it is saved (a gone or another kind of account).
/// Without a listing nothing can be told, so it passes; an empty account
/// is [`poll_form_kind`]'s to refuse.
///
/// # Errors
///
/// [`APP_POLL_ACCOUNT_GONE`] when the listing lacks the account.
pub fn check_poll_account(
    form: &AppPollForm,
    listing: Option<&AppsListing>,
) -> Result<(), &'static str> {
    let account = form.account.trim();
    let Some(listing) = listing.filter(|_| !account.is_empty()) else {
        return Ok(());
    };
    if poll_account_choices(form.watch, listing)
        .iter()
        .any(|(id, _)| id == account)
    {
        Ok(())
    } else {
        Err(APP_POLL_ACCOUNT_GONE)
    }
}

/// The account a new mail poll names in its line ([`describe_app_poll`]):
/// the mailbox's account. `None` for any other source, or a mailbox the
/// listing no longer has.
#[must_use]
pub fn poll_account_label(kind: &SourceKind, listing: &AppsListing) -> Option<String> {
    let SourceKind::AppPoll {
        account,
        query: AppQuery::NewMail,
        ..
    } = kind
    else {
        return None;
    };
    listing
        .mailboxes
        .iter()
        .find(|mailbox| &mailbox.mailbox_id == account)
        .map(|mailbox| mailbox_account(mailbox.provider, &mailbox.account))
}

#[cfg(test)]
mod tests;
