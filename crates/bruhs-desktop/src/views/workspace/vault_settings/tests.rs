use super::{Open, Request, VaultFormState, VaultSettings};
use crate::server_client::{ServerClient, ServerError};
use crate::{app_state::DesktopState, theme};
use bruhs_models::crew::ServiceNotice;
use bruhs_models::secrets::SavedCredentialState;
use bruhs_models::vault::{
    delete_entry_confirm, vault_row, CredentialScope, LoginFields, LoginInput, LoginMeta,
    TotpInput, VaultAttention, VaultBruh, VaultBusy, VaultEntry, VaultKind, VaultListing,
    VaultNotice, VaultSecretInput, VaultUpdate,
};
use bruhs_models::vault::{FormKind, FormSource};
use gpui::{
    AppContext as _, Entity, FocusHandle, Focusable as _, Modifiers, TestAppContext,
    VisualTestContext,
};
use std::{cell::RefCell, rc::Rc};

fn listing() -> VaultListing {
    VaultListing {
        entries: vec![
            VaultEntry {
                id: "v1-shop".into(),
                name: "Shop".into(),
                scope: CredentialScope::Global,
                kind: VaultKind::Login(LoginMeta {
                    url: "https://shop.test/in".into(),
                    fields: LoginFields::Saved {
                        username: "me".into(),
                        totp: true,
                    },
                }),
                state: SavedCredentialState::Saved,
                attention: Some(VaultAttention::OnePasswordNeedsYou),
            },
            VaultEntry {
                id: "v1-deploy".into(),
                name: "DEPLOY_KEY".into(),
                scope: CredentialScope::Bruh {
                    agent_id: "ash".into(),
                },
                kind: VaultKind::Value,
                state: SavedCredentialState::Saved,
                attention: None,
            },
            VaultEntry {
                id: "v1-token".into(),
                name: "Token".into(),
                scope: CredentialScope::Project {
                    path: "/w/app".into(),
                },
                kind: VaultKind::OnePassword {
                    reference: "op://P/Token/credential".into(),
                },
                state: SavedCredentialState::Saved,
                attention: None,
            },
        ],
        bruhs: vec![VaultBruh {
            agent_id: "ash".into(),
            name: "Ash".into(),
        }],
        one_password: true,
    }
}

/// The page alone in a window, its listing as `listing` (or none yet).
fn page(
    cx: &mut TestAppContext,
    listing: Option<VaultListing>,
) -> (Entity<VaultSettings>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let client = ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap();
        let view = cx.new(|cx| VaultSettings::new(client, window, cx));
        *output.borrow_mut() = Some(view.clone());
        bruhs_ui::Root::new(view, window, cx)
    });
    let view = capture.borrow().clone().unwrap();
    // The service connections sit above the vault: room for every row
    // and its form, so clicks land on screen.
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    cx.run_until_parked();
    if let Some(listing) = listing {
        view.update(cx, |view, cx| view.show_listing_for_test(listing, cx));
        cx.run_until_parked();
    }
    (view, cx)
}

fn requests(view: &Entity<VaultSettings>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.vault_requests_for_test())
}

fn rendered(cx: &mut VisualTestContext, selector: &str) -> bool {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    cx.debug_bounds(selector).is_some()
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

fn open_entry_actions(cx: &mut VisualTestContext, id: &str) -> String {
    let menu = format!("desktop-vault-actions-{id}");
    click(cx, &menu);
    menu
}

fn entry_action(cx: &mut VisualTestContext, id: &str, action: &str) {
    let menu = open_entry_actions(cx, id);
    click(cx, &format!("{menu}-option-{action}"));
}

/// A key press as the app gets it: gpui clicks a focused button on key up.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn form_input(
    view: &Entity<VaultSettings>,
    cx: &mut VisualTestContext,
    pick: impl Fn(&VaultFormState) -> &Entity<bruhs_ui::input::InputState>,
) -> Entity<bruhs_ui::input::InputState> {
    view.read_with(cx, |view, _| {
        let (_, form) = view.form.as_ref().expect("a form is open");
        pick(form).clone()
    })
}

/// Tab until `target` has focus, as the owner would.
fn tab_to(cx: &mut VisualTestContext, target: &Entity<bruhs_ui::input::InputState>) {
    let handle = cx.update(|_, cx| target.focus_handle(cx));
    for _ in 0..4 {
        press(cx, "tab");
        if focused(cx).as_ref() == Some(&handle) {
            return;
        }
    }
    panic!("Tab never reached the field");
}

#[gpui::test]
fn the_vault_lists_entries_without_values(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    assert_eq!(requests(&view, cx), ["GET /api/vault"]);
    let fixture = listing();
    for entry in &fixture.entries {
        assert!(rendered(cx, &format!("desktop-vault-row-{}", entry.id)));
        let menu = open_entry_actions(cx, &entry.id);
        assert!(
            rendered(cx, &format!("desktop-vault-check-{}", entry.id))
                || rendered(cx, &format!("{menu}-option-check"))
        );
        assert!(rendered(cx, &format!("{menu}-option-delete")));
        press(cx, "escape");
    }
    let rows = view.read_with(cx, |view, _| view.rows());
    let expected: Vec<_> = fixture
        .entries
        .iter()
        .map(|entry| vault_row(entry, &fixture.bruhs))
        .collect();
    assert_eq!(rows, expected);
    assert_eq!(
        rows[0].detail.as_deref(),
        Some("https://shop.test as me, with a one-time code")
    );
    assert_eq!(rows[1].scope, "Ash's own");
    assert!(rendered(cx, "desktop-vault-attention-v1-shop"));
    assert!(!rendered(cx, "desktop-vault-attention-v1-deploy"));
    assert!(!rendered(cx, "desktop-vault-attention-v1-token"));
    assert!(!rendered(cx, "desktop-vault-form"));
}

#[gpui::test]
fn empty_vault_only_offers_applicable_fields_and_keeps_drafts(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(VaultListing::default()));
    assert!(rendered(cx, "desktop-vault-empty"));
    assert!(!rendered(cx, "desktop-vault-search"));
    click(cx, "desktop-vault-new");
    assert!(!rendered(cx, "desktop-vault-new"));
    assert!(!rendered(cx, "desktop-vault-refresh"));
    assert!(!rendered(cx, "desktop-vault-1password-hint"));
    cx.simulate_input("Test login");
    view.update_in(cx, |view, window, cx| view.open_new(window, cx));
    let name = form_input(&view, cx, |form| &form.name);
    assert_eq!(
        name.read_with(cx, |input, _| input.value().to_string()),
        "Test login"
    );
    click(cx, "desktop-vault-used-by");
    assert!(rendered(cx, "desktop-vault-used-by-option-project"));
    assert!(!rendered(cx, "desktop-vault-used-by-option-bruh"));
    click(cx, "desktop-vault-used-by-option-global");
    click(cx, "desktop-vault-stored-in");
    click(cx, "desktop-vault-stored-in-option-one_password");
    assert!(rendered(cx, "desktop-vault-1password-hint"));
    click(cx, "desktop-vault-kind");
    click(cx, "desktop-vault-kind-option-value");
    assert!(!rendered(cx, "desktop-vault-1password-hint"));
    click(cx, "desktop-vault-kind");
    click(cx, "desktop-vault-kind-option-login");
    click(cx, "desktop-vault-stored-in");
    click(cx, "desktop-vault-stored-in-option-bitwarden");
    assert!(!rendered(cx, "desktop-vault-1password-hint"));
    click(cx, "desktop-vault-kind");
    click(cx, "desktop-vault-kind-option-one_password");
    assert!(rendered(cx, "desktop-vault-1password-hint"));
    click(cx, "desktop-vault-cancel");
    assert!(rendered(cx, "desktop-vault-new"));
    assert!(rendered(cx, "desktop-vault-empty"));
}

#[gpui::test]
fn the_smoke_scene_opens_new_entry_stored_where_asked(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    for source in [FormSource::OnePassword, FormSource::Saved] {
        let opened = cx.update(|window, cx| {
            view.update(cx, |view, cx| view.smoke_open_new(source, window, cx))
        });
        assert!(opened);
        assert!(rendered(cx, "desktop-vault-form"));
        view.read_with(cx, |view, _| {
            let (open, form) = view.form.as_ref().expect("a form is open");
            assert!(matches!(open, Open::New));
            assert_eq!((form.kind, form.source), (FormKind::Login, source));
        });
    }
}

#[gpui::test]
fn new_entry_by_keyboard_builds_a_saved_login(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    let new_entry = view.read_with(cx, |view, _| view.new_focus.clone());
    cx.update(|window, cx| new_entry.focus(window, cx));
    press(cx, "enter");
    assert!(rendered(cx, "desktop-vault-form"));
    let name = form_input(&view, cx, |form| &form.name);
    let name_focus = cx.update(|_, cx| name.focus_handle(cx));
    assert_eq!(focused(cx), Some(name_focus), "the form starts on Name");
    cx.simulate_input("Shop");
    let url = form_input(&view, cx, |form| &form.url);
    tab_to(cx, &url);
    cx.simulate_input("https://shop.test/in");
    let username = form_input(&view, cx, |form| &form.username);
    tab_to(cx, &username);
    cx.simulate_input("me@shop.test");
    let password = form_input(&view, cx, |form| &form.password);
    tab_to(cx, &password);
    cx.simulate_input("hunter2-canary");
    assert_eq!(
        cx.update(|_, cx| password.read(cx).value().to_string()),
        "hunter2-canary"
    );
    press(cx, "enter");
    let sent = requests(&view, cx);
    assert_eq!(
        sent.iter().filter(|line| line.starts_with("POST")).count(),
        1
    );
    assert_eq!(sent.last().map(String::as_str), Some("POST /api/vault"));
    assert!(!sent.concat().contains("hunter2"), "{sent:?}");
    assert!(
        cx.update(|_, cx| password.read(cx).value().is_empty()),
        "the password is cleared on submit"
    );
}

#[gpui::test]
fn editing_keeps_name_kind_and_scope_fixed(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    entry_action(cx, "v1-shop", "edit");
    assert!(rendered(cx, "desktop-vault-form"));
    assert!(rendered(cx, "desktop-vault-fixed-hint"));
    view.read_with(cx, |view, _| {
        assert!(matches!(&view.form, Some((Open::Entry(id), _)) if id == "v1-shop"));
    });
    let (name, kind, scope, password, url) = view.read_with(cx, |view, _| {
        let (_, form) = view.form.as_ref().unwrap();
        (
            form.name.clone(),
            form.kind_text.clone(),
            form.scope_text.clone(),
            form.password.clone(),
            form.url.clone(),
        )
    });
    cx.update(|_, cx| {
        assert_eq!(name.read(cx).value().as_ref(), "Shop");
        assert_eq!(kind.read(cx).value().as_ref(), "Login");
        assert_eq!(scope.read(cx).value().as_ref(), "All projects");
        assert!(password.read(cx).value().is_empty(), "no prefill");
        assert_eq!(url.read(cx).value().as_ref(), "https://shop.test/in");
    });
    // The first field the owner can change takes focus: Sign-in page is
    // fixed too (ruling F3), so Username.
    let username = view.read_with(cx, |view, _| view.form.as_ref().unwrap().1.username.clone());
    let username_focus = cx.update(|_, cx| username.focus_handle(cx));
    assert_eq!(focused(cx), Some(username_focus));
    // Name and Sign-in page are read only: typing changes nothing.
    for (input, stored) in [(&name, "Shop"), (&url, "https://shop.test/in")] {
        cx.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
        cx.run_until_parked();
        cx.simulate_input("x");
        assert_eq!(
            cx.update(|_, cx| input.read(cx).value().to_string()),
            stored
        );
    }
    // Cancel clears what was typed and closes the form.
    let password_focus = cx.update(|_, cx| password.focus_handle(cx));
    cx.update(|window, cx| window.focus(&password_focus, cx));
    cx.simulate_input("typed-canary");
    click(cx, "desktop-vault-cancel");
    assert!(cx.update(|_, cx| password.read(cx).value().is_empty()));
    assert!(!rendered(cx, "desktop-vault-form"));
    let edit = view.read_with(cx, |view, _| view.rows_focus["v1-shop"].menu.clone());
    assert_eq!(focused(cx), Some(edit), "Cancel returns to the row’s menu");
    assert!(!requests(&view, cx)
        .iter()
        .any(|line| line.starts_with("PUT")));
}

/// Final review BC M4: deleting an app token asks the Apps page's
/// Disconnect question and tells the Apps section; deleting a key tells
/// it nothing. A change from Apps has a loaded page read again quietly.
#[gpui::test]
fn an_app_token_delete_warns_and_tells_the_apps_section(cx: &mut TestAppContext) {
    let mut fixture = listing();
    fixture.entries.push(VaultEntry {
        id: "v1-app".into(),
        name: "GitHub octo".into(),
        scope: CredentialScope::Global,
        kind: VaultKind::AppToken(bruhs_models::vault::AppTokenMeta {
            app: "github".into(),
            account: "octo".into(),
            params: std::collections::BTreeMap::new(),
        }),
        state: SavedCredentialState::Saved,
        attention: None,
    });
    let (view, cx) = page(cx, Some(fixture));
    let told = Rc::new(std::cell::Cell::new(0));
    let count = told.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &super::CredentialsChanged, _| {
            count.set(count.get() + 1);
        })
        .detach();
    });
    entry_action(cx, "v1-app", "delete");
    assert_eq!(
        view.read_with(cx, |view, _| view.confirm_line()),
        Some(bruhs_models::apps::disconnect_confirm("GitHub octo"))
    );
    deleted_answer(&view, cx, "v1-deploy", Ok(()));
    assert_eq!(told.get(), 0, "a key is not the Apps section's");
    deleted_answer(&view, cx, "v1-app", Ok(()));
    assert_eq!(told.get(), 1);

    let before = requests(&view, cx).len();
    cx.update(|window, cx| view.update(cx, |view, cx| view.reread(window, cx)));
    cx.run_until_parked();
    assert_eq!(requests(&view, cx)[before..], ["GET /api/vault"]);
    assert!(
        view.read_with(cx, |view, _| view.load == super::Load::Ready),
        "a quiet read keeps the page loaded"
    );
}

/// An app token is the Apps page's and a newer Bruhs' entry isn't read
/// here: neither offers Edit, and each row says why.
#[gpui::test]
fn app_tokens_and_newer_entries_are_read_only(cx: &mut TestAppContext) {
    let mut fixture = listing();
    let read_only = |id: &str, kind| VaultEntry {
        id: id.into(),
        name: id.into(),
        scope: CredentialScope::Global,
        kind,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    fixture.entries.push(read_only(
        "v1-app",
        VaultKind::AppToken(bruhs_models::vault::AppTokenMeta {
            app: "github".into(),
            account: "octo".into(),
            params: std::collections::BTreeMap::new(),
        }),
    ));
    fixture
        .entries
        .push(read_only("v1-newer", VaultKind::Other));
    let (view, cx) = page(cx, Some(fixture));
    for id in ["v1-app", "v1-newer"] {
        let menu = open_entry_actions(cx, id);
        assert!(!rendered(cx, &format!("{menu}-option-edit")), "{id}");
        assert!(rendered(cx, &format!("{menu}-option-delete")), "{id}");
        assert_eq!(
            rendered(cx, &format!("{menu}-option-check")),
            id == "v1-app"
        );
        press(cx, "escape");
    }
    let menu = open_entry_actions(cx, "v1-shop");
    assert!(rendered(cx, &format!("{menu}-option-edit")));
    press(cx, "escape");
    assert!(rendered(cx, "desktop-vault-hint-v1-app"));
    assert!(!rendered(cx, "desktop-vault-hint-v1-newer"));
    let rows = view.read_with(cx, |view, _| view.rows());
    let app = rows.iter().find(|row| row.id == "v1-app").unwrap();
    assert_eq!(
        (app.detail.as_deref(), app.hint),
        (
            Some("GitHub as octo"),
            Some(bruhs_models::vault::MANAGE_IN_APPS)
        )
    );
    let newer = rows.iter().find(|row| row.id == "v1-newer").unwrap();
    assert_eq!(
        newer.detail.as_deref(),
        Some(bruhs_models::vault::FROM_NEWER)
    );
    // Nothing opens a form for either, whatever asks.
    view.update_in(cx, |view, window, cx| {
        view.open_edit("v1-app".into(), window, cx);
        view.open_edit("v1-newer".into(), window, cx);
    });
    cx.run_until_parked();
    assert!(!rendered(cx, "desktop-vault-form"));
}

#[gpui::test]
fn delete_asks_first(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    entry_action(cx, "v1-deploy", "delete");
    assert!(rendered(cx, "desktop-vault-confirm"));
    assert_eq!(
        view.read_with(cx, |view, _| view.confirm_line()),
        Some(delete_entry_confirm("DEPLOY_KEY"))
    );
    let keep = view.read_with(cx, |view, _| view.rows_focus["v1-deploy"].keep.clone());
    assert_eq!(focused(cx), Some(keep), "Keep, the safe choice, has focus");
    click(cx, "desktop-vault-keep");
    assert!(!rendered(cx, "desktop-vault-confirm"));
    let delete = view.read_with(cx, |view, _| view.rows_focus["v1-deploy"].menu.clone());
    assert_eq!(focused(cx), Some(delete), "Keep returns to the row menu");
    assert_eq!(
        requests(&view, cx),
        ["GET /api/vault"],
        "Keep sends nothing"
    );
    entry_action(cx, "v1-deploy", "delete");
    click(cx, "desktop-vault-confirm");
    assert_eq!(
        requests(&view, cx).last().map(String::as_str),
        Some("DELETE /api/vault/v1-deploy")
    );
}

#[gpui::test]
fn an_older_server_shows_the_service_notice(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, None);
    let not_found = ServerError::Status {
        request: "GET /api/vault".into(),
        code: reqwest::StatusCode::NOT_FOUND,
        body: String::new(),
    };
    view.update(cx, |view, cx| {
        view.answer_listing_for_test(Err(not_found), cx)
    });
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-vault-notice"));
    assert_eq!(
        view.read_with(cx, |view, _| view.status_line()),
        Some(ServiceNotice::ServingOld.message().to_string())
    );
    // New entry waits for a listing it can add to.
    click(cx, "desktop-vault-new");
    assert!(!rendered(cx, "desktop-vault-form"));
    assert!(view.read_with(cx, |view, _| view.rows().is_empty()));
}

#[gpui::test]
fn escape_cancels_the_form_and_focus_returns_to_new_entry(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new(
            "escape",
            bruhs_ui::actions::CloseOverlays,
            None,
        )]);
    });
    click(cx, "desktop-vault-new");
    let password = form_input(&view, cx, |form| &form.password);
    let handle = cx.update(|_, cx| password.focus_handle(cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    cx.simulate_input("escape-canary");
    press(cx, "escape");
    assert!(
        !rendered(cx, "desktop-vault-form"),
        "Escape closes the form"
    );
    assert!(cx.update(|_, cx| password.read(cx).value().is_empty()));
    let new_entry = view.read_with(cx, |view, _| view.new_focus.clone());
    assert_eq!(focused(cx), Some(new_entry));
}

#[gpui::test]
fn a_late_save_lands_after_the_form_closed(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    entry_action(cx, "v1-deploy", "edit");
    click(cx, "desktop-vault-save");
    assert_eq!(
        requests(&view, cx).last().map(String::as_str),
        Some("PUT /api/vault/v1-deploy")
    );
    let serial = view.read_with(cx, |view, _| view.form.as_ref().unwrap().1.serial);
    // Settings closes while the save runs.
    cx.update(|window, cx| view.update(cx, |view, cx| view.clear_editor(window, cx)));
    let mut saved = listing().entries.remove(1);
    saved.attention = Some(bruhs_models::vault::VaultAttention::KeychainNeedsYou);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.saved(serial, Ok(saved.clone()), window, cx)
        });
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.form.is_none());
        assert!(view.busy == VaultBusy::Idle);
        assert_eq!(view.notice, Some(VaultNotice::Saved));
        assert_eq!(view.listing.entries[1], saved);
    });
}

/// A call that got no answer, as reqwest reports one.
fn no_answer(request: &str) -> ServerError {
    ServerError::Transport {
        request: request.into(),
        source: bruhs_core::http_client::client()
            .get("not a url")
            .build()
            .unwrap_err(),
    }
}

/// Rereview M5: a save or a delete that got no answer may have landed,
/// so the page reloads its listing, which closes the form, and warns
/// that it may have gone through. An answered failure stays put.
#[gpui::test]
fn a_change_with_no_answer_reloads_and_says_it_may_have_landed(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    click(cx, "desktop-vault-new");
    click(cx, "desktop-vault-save");
    let serial = view.read_with(cx, |view, _| {
        view.form.as_ref().map(|(_, form)| form.serial)
    });
    let Some(serial) = serial else {
        panic!("the New entry form is open");
    };
    let before = requests(&view, cx).len();
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.saved(serial, Err(no_answer("POST /api/vault")), window, cx)
        });
    });
    cx.run_until_parked();
    assert_eq!(
        requests(&view, cx)[before..],
        ["GET /api/vault".to_string()],
        "the listing reloads"
    );
    view.read_with(cx, |view, _| {
        assert!(view.form.is_none(), "the reload closes the form");
        assert_eq!(view.notice, Some(VaultNotice::MayHaveChanged));
    });
    view.update(cx, |view, cx| view.show_listing_for_test(listing(), cx));
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-vault-saved"));
    view.read_with(cx, |view, _| {
        assert_eq!(view.notice, Some(VaultNotice::MayHaveChanged));
    });
    // A delete with no answer reloads the same way, with no row error.
    entry_action(cx, "v1-deploy", "delete");
    click(cx, "desktop-vault-confirm");
    let before = requests(&view, cx).len();
    deleted_answer(
        &view,
        cx,
        "v1-deploy",
        Err(no_answer("DELETE /api/vault/v1-deploy")),
    );
    assert_eq!(
        requests(&view, cx)[before..],
        ["GET /api/vault".to_string()]
    );
    view.read_with(cx, |view, _| {
        assert!(view.row_errors.is_empty());
        assert_eq!(view.notice, Some(VaultNotice::MayHaveChanged));
    });
    view.update(cx, |view, cx| view.show_listing_for_test(listing(), cx));
    cx.run_until_parked();
    // An answered refusal shows on its row and reloads nothing.
    entry_action(cx, "v1-deploy", "delete");
    click(cx, "desktop-vault-confirm");
    let before = requests(&view, cx).len();
    let refused = ServerError::Status {
        request: "DELETE /api/vault/v1-deploy".into(),
        code: reqwest::StatusCode::SERVICE_UNAVAILABLE,
        body: String::new(),
    };
    deleted_answer(&view, cx, "v1-deploy", Err(refused));
    assert_eq!(requests(&view, cx).len(), before);
    view.read_with(cx, |view, _| {
        assert!(view.row_errors.contains_key("v1-deploy"));
        assert_eq!(view.notice, None);
    });
}

fn deleted_answer(
    view: &Entity<VaultSettings>,
    cx: &mut VisualTestContext,
    id: &str,
    result: Result<(), ServerError>,
) {
    let id = id.to_owned();
    cx.update(|window, cx| view.update(cx, |view, cx| view.deleted(id, result, window, cx)));
    cx.run_until_parked();
}

#[gpui::test]
fn a_page_on_another_address_shows_why(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, None);
    let forbidden = ServerError::Status {
        request: "GET /api/vault".into(),
        code: reqwest::StatusCode::FORBIDDEN,
        body: String::new(),
    };
    view.update(cx, |view, cx| {
        view.answer_listing_for_test(Err(forbidden), cx)
    });
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-vault-notice"));
    assert_eq!(
        view.read_with(cx, |view, _| view.status_line()),
        // Rereview I1: the page's own server, `127.0.0.1:9` here.
        Some("Open Bruhs at http://127.0.0.1:9 to see and change the vault.".to_string())
    );
    click(cx, "desktop-vault-new");
    assert!(!rendered(cx, "desktop-vault-form"), "New entry stays off");
}

#[gpui::test]
fn a_kind_change_empties_the_values_it_hides(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    click(cx, "desktop-vault-new");
    let password = form_input(&view, cx, |form| &form.password);
    let handle = cx.update(|_, cx| password.focus_handle(cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.simulate_input("hidden-canary");
    click(cx, "desktop-vault-kind");
    click(cx, "desktop-vault-kind-option-value");
    assert!(
        cx.update(|_, cx| password.read(cx).value().is_empty()),
        "a Key has no password field, so its text goes"
    );
    // The Key's own Value field is drawn and empty.
    let value = form_input(&view, cx, |form| &form.value);
    assert!(cx.update(|_, cx| value.read(cx).value().is_empty()));
}

#[gpui::test]
fn remove_one_time_code_reaches_the_update(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    entry_action(cx, "v1-shop", "edit");
    click(cx, "desktop-vault-remove-totp");
    click(cx, "desktop-vault-save");
    assert_eq!(
        requests(&view, cx).last().map(String::as_str),
        Some("PUT /api/vault/v1-shop")
    );
    view.read_with(cx, |view, _| {
        assert!(matches!(
            &view.last_request,
            Some(Request::Update(
                id,
                VaultUpdate {
                    secret: VaultSecretInput::Login {
                        url,
                        fields: LoginInput::Saved {
                            password: None,
                            totp: TotpInput::Remove,
                            ..
                        },
                    },
                },
            )) if id == "v1-shop" && url == "https://shop.test/in"
        ));
    });
}

/// D20: the desktop's own thread forms match again after a change made
/// through the server.
#[gpui::test]
fn changes_match_the_desktops_thread_forms_again(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    let saved = listing().entries.remove(1);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.saved(0, Ok(saved), window, cx));
    });
    entry_action(cx, "v1-token", "delete");
    click(cx, "desktop-vault-confirm");
    // The pressed Confirm turns off; focus holds on the page meanwhile.
    let page_focus = view.read_with(cx, |view, _| view.page_focus.clone());
    assert_eq!(focused(cx), Some(page_focus));
    deleted_answer(&view, cx, "v1-token", Ok(()));
    let gone = ServerError::Status {
        request: "POST /api/vault/v1-shop/check".into(),
        code: reqwest::StatusCode::NOT_FOUND,
        body: String::new(),
    };
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.check_answered("v1-shop".into(), Err(gone), window, cx);
        });
    });
    view.read_with(cx, |view, _| {
        assert_eq!(view.rematched, ["DEPLOY_KEY", "Token", "Shop"]);
        assert!(view
            .listing
            .entries
            .iter()
            .all(|entry| entry.id == "v1-deploy"));
    });
}

/// An answer that lands after Settings closed leaves focus alone.
/// BC M3: as the web's page starts afresh on each visit, leaving
/// Settings drops the search, so every row shows next time.
#[gpui::test]
fn leaving_settings_drops_the_search(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    let search = view.read_with(cx, |view, _| view.search.clone());
    cx.update(|window, cx| {
        search.update(cx, |search, cx| search.set_value("shop", window, cx));
        view.update(cx, |view, cx| view.searched(window, cx));
    });
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-vault-row-v1-shop"));
    assert!(!rendered(cx, "desktop-vault-row-v1-deploy"));
    assert!(view.read_with(cx, |view, cx| view.holds_visit(cx)));
    cx.update(|window, cx| view.update(cx, |view, cx| view.left(window, cx)));
    cx.run_until_parked();
    assert!(search.read_with(cx, |search, _| search.value().is_empty()));
    assert!(rendered(cx, "desktop-vault-row-v1-deploy"));
    assert!(!view.read_with(cx, |view, cx| view.holds_visit(cx)));
}

#[gpui::test]
fn deleting_the_last_entry_clears_the_filter(cx: &mut TestAppContext) {
    let mut entries = listing();
    entries.entries.truncate(1);
    let (view, cx) = page(cx, Some(entries));
    let search = view.read_with(cx, |view, _| view.search.clone());
    cx.update(|window, cx| {
        search.update(cx, |search, cx| search.set_value("shop", window, cx));
    });
    cx.run_until_parked();
    assert!(rendered(cx, "desktop-vault-search"));
    entry_action(cx, "v1-shop", "delete");
    click(cx, "desktop-vault-confirm");
    deleted_answer(&view, cx, "v1-shop", Ok(()));
    assert!(search.read_with(cx, |search, _| search.value().is_empty()));
    assert!(rendered(cx, "desktop-vault-empty"));
    assert!(!rendered(cx, "desktop-vault-search"));
}

#[gpui::test]
fn a_late_delete_answer_leaves_focus_where_it_is(cx: &mut TestAppContext) {
    let (view, cx) = page(cx, Some(listing()));
    entry_action(cx, "v1-deploy", "delete");
    click(cx, "desktop-vault-confirm");
    // Settings closes and focus leaves the page (the test window has
    // nothing else to hold it, so it holds none).
    cx.update(|window, cx| view.update(cx, |view, cx| view.clear_editor(window, cx)));
    cx.update(|window, cx| {
        let elsewhere = cx.focus_handle();
        window.focus(&elsewhere, cx);
    });
    cx.run_until_parked();
    let before = focused(cx);
    let new_entry = view.read_with(cx, |view, _| view.new_focus.clone());
    deleted_answer(&view, cx, "v1-deploy", Ok(()));
    assert_eq!(focused(cx), before, "focus stays where the owner left it");
    assert_ne!(focused(cx), Some(new_entry.clone()));
    view.read_with(cx, |view, _| {
        assert!(!view
            .listing
            .entries
            .iter()
            .any(|entry| entry.id == "v1-deploy"));
    });
    // On the page, the same answer moves focus to New entry.
    entry_action(cx, "v1-token", "delete");
    click(cx, "desktop-vault-confirm");
    deleted_answer(&view, cx, "v1-token", Ok(()));
    assert_eq!(focused(cx), Some(new_entry));
}
