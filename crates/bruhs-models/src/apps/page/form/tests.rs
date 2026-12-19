use super::super::super::{connector, ENTER_TOKEN, TOKEN_SHAPE};
use super::*;
use crate::vault::{CredentialScope, FormScope, APPS_NOT_PROJECTS, CHOOSE_BRUH, NAME_TOO_LONG};
use std::collections::BTreeMap;

fn ids(app: &str) -> Vec<&'static str> {
    form_fields(connector(app).unwrap())
        .iter()
        .map(|param| param.id)
        .collect()
}

fn github(token: &str) -> ConnectForm {
    ConnectForm {
        app: "github",
        name: String::new(),
        scope: FormScope::Global,
        bruh: String::new(),
        values: BTreeMap::from([("token", token.into())]),
    }
}

#[test]
fn each_app_shows_the_fields_it_needs() {
    assert_eq!(ids("github"), ["token"]);
    for app in crate::apps::CONNECTORS {
        let fields = form_fields(&app);
        assert_eq!(fields.len(), app.params.len(), "{}", app.id);
        assert_eq!(fields.last().map(|param| param.id), Some("token"));
        let secret: Vec<_> = replace_fields(&app).iter().map(|p| p.id).collect();
        assert!(secret.ends_with(&["token"]), "{}", app.id);
        assert!(replace_fields(&app).iter().all(|param| param.secret));
    }
}

#[test]
fn a_connect_request_is_checked_and_normalized() {
    let mut form = github("t0k3n-canary");
    let request = connect_request(&form).unwrap();
    assert_eq!(request.app, "github");
    assert!(request.params.is_empty());
    assert_eq!(request.scope, CredentialScope::Global);
    assert_eq!(request.name, None);
    assert_eq!(request.token, "t0k3n-canary");
    assert_eq!(request.key, None);
    form.values.insert("token", String::new());
    assert_eq!(connect_request(&form).err(), Some(ENTER_TOKEN));
    form.values.insert("token", "short".into());
    assert_eq!(connect_request(&form).err(), Some(TOKEN_SHAPE));

    let mut form = github(" t0k3n-canary ");
    form.name = "  Work GitHub ".into();
    form.scope = FormScope::Bruh;
    assert_eq!(connect_request(&form).err(), Some(CHOOSE_BRUH));
    form.bruh = " a ".into();
    let request = connect_request(&form).unwrap();
    assert_eq!(request.name.as_deref(), Some("Work GitHub"));
    assert_eq!(request.token, "t0k3n-canary");
    assert_eq!(
        request.scope,
        CredentialScope::Bruh {
            agent_id: "a".into()
        }
    );
    form.scope = FormScope::Project;
    assert_eq!(connect_request(&form).err(), Some(APPS_NOT_PROJECTS));
    form.scope = FormScope::Global;
    form.name = "n".repeat(200);
    assert_eq!(connect_request(&form).err(), Some(NAME_TOO_LONG));
}

#[test]
fn a_replace_needs_only_the_token() {
    let values = BTreeMap::from([("key", String::new()), ("token", "t0k3n-canary".into())]);
    let replace = replace_request(&values).unwrap();
    assert_eq!(
        (replace.token.as_str(), replace.key),
        ("t0k3n-canary", None)
    );
    assert_eq!(replace_request(&BTreeMap::new()).err(), Some(ENTER_TOKEN));
}

#[test]
fn the_used_by_choices_are_shared_or_one_bruh() {
    assert_eq!(
        APP_SCOPE_OPTIONS.map(|(scope, key, _)| (scope, key)),
        [(FormScope::Global, "global"), (FormScope::Bruh, "bruh")]
    );
    assert_eq!(APP_SCOPE_OPTIONS[0].2, super::super::SCOPE_SHARED);
}
