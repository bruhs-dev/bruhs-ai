//! Settings, Apps' forms (D21, ruling F17): the values each app's connect
//! and replace forms ask for, in page order, and the checked request each
//! sends. Web and desktop draw both forms from these.

use super::super::{connector, validate_param, AppConnector, AppParam};
use super::{AppConnect, AppReplace, SCOPE_SHARED};
use crate::vault::{
    validate_entry_name, CredentialScope, FormScope, APPS_NOT_PROJECTS, CHOOSE_APP, CHOOSE_BRUH,
    SCOPE_BRUH,
};
use std::collections::BTreeMap;

/// The Used by choices, in page order: an app account is shared with the
/// bruhs it is granted to, or one bruh's own. Never a project (D8).
pub const APP_SCOPE_OPTIONS: [(FormScope, &str, &str); 2] = [
    (FormScope::Global, "global", SCOPE_SHARED),
    (FormScope::Bruh, "bruh", SCOPE_BRUH),
];

/// What the owner typed into one app's connect form, by param id. Holds
/// the token: deliberately no `Debug` or `Clone`. `bruh` is the agent id
/// for a One bruh account.
pub struct ConnectForm {
    pub app: &'static str,
    pub name: String,
    pub scope: FormScope,
    pub bruh: String,
    pub values: BTreeMap<&'static str, String>,
}

/// The fields in catalog order.
#[must_use]
pub fn form_fields(app: &AppConnector) -> Vec<&'static AppParam> {
    app.params.iter().collect()
}

/// The values a Replace token form asks for: the secret ones, in page
/// order. The account's other values stay as connected.
#[must_use]
pub fn replace_fields(app: &AppConnector) -> Vec<&'static AppParam> {
    form_fields(app)
        .into_iter()
        .filter(|param| param.secret)
        .collect()
}

fn value<'a>(values: &'a BTreeMap<&'static str, String>, id: &str) -> &'a str {
    values.get(id).map_or("", String::as_str)
}

/// The connect request the form sends, checked as the server checks it:
/// the name (optional), the scope, and each value in page order, so the
/// first wrong field is the one named. Values are trimmed.
///
/// # Errors
///
/// The owner copy for the first thing wrong.
pub fn connect_request(form: &ConnectForm) -> Result<AppConnect, &'static str> {
    let app = connector(form.app).ok_or(CHOOSE_APP)?;
    let scope = match form.scope {
        FormScope::Global => CredentialScope::Global,
        FormScope::Project => return Err(APPS_NOT_PROJECTS),
        FormScope::Bruh if form.bruh.trim().is_empty() => return Err(CHOOSE_BRUH),
        FormScope::Bruh => CredentialScope::Bruh {
            agent_id: form.bruh.trim().to_owned(),
        },
    };
    let name = form.name.trim();
    let name = if name.is_empty() {
        None
    } else {
        validate_entry_name(name)?;
        Some(name.to_owned())
    };
    Ok(AppConnect {
        app: app.id.to_owned(),
        name,
        scope,
        params: BTreeMap::new(),
        token: validate_param(&super::super::TOKEN, value(&form.values, "token"))?,
        key: None,
    })
}

/// Check the new token before submitting a replacement.
///
/// # Errors
///
/// The owner copy for the first thing wrong.
pub fn replace_request(
    values: &BTreeMap<&'static str, String>,
) -> Result<AppReplace, &'static str> {
    Ok(AppReplace {
        token: validate_param(&super::super::TOKEN, value(values, "token"))?,
        key: None,
    })
}

#[cfg(test)]
mod tests;
