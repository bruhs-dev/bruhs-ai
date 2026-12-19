use super::*;

#[test]
fn the_inbox_copy_reads_as_written() {
    assert_eq!(calendar_synced("2m ago"), "Synced 2m ago");
    assert_eq!(
        add_provider_account(InboxProvider::Microsoft),
        "Add Microsoft account"
    );
    assert_eq!(
            disconnect_account_confirm("me@gmail.com", true, true),
            "Disconnect me@gmail.com? Bruhs signs out of it, stops reading its mail and removes its calendar events. Mail and drafts already on this computer stay."
        );
    // INBOX-14: the question says what disconnecting keeps.
    assert_eq!(
            disconnect_account_confirm("me@outlook.com", true, false),
            "Disconnect me@outlook.com? Bruhs signs out of it and stops reading its mail. Mail and drafts already on this computer stay."
        );
    assert_eq!(
        disconnect_account_confirm("me@gmail.com", false, true),
        "Disconnect me@gmail.com? Bruhs removes its calendar events."
    );
    for copy in [
        INBOX_DESCRIPTION,
        NO_INBOX_ACCOUNTS,
        NO_INBOX_ACCOUNTS_HINT,
        MAIL_SIGNING_IN,
        DISCONNECT_ACCOUNT,
    ] {
        assert!(
            !copy.contains(" - ") && !copy.contains('\u{2014}') && !copy.contains('\u{b7}'),
            "{copy}"
        );
    }
}

fn mail(provider: ServiceProvider, id: &str, account: &str) -> ServiceConnection {
    ServiceConnection {
        id: Some(id.into()),
        provider,
        configured: true,
        account: Some(account.into()),
        scopes: vec![],
        state: ConnectionState::Connected,
        mailbox_id: Some(format!("mailbox-{id}")),
    }
}

#[test]
fn gmail_and_calendar_of_one_address_merge_ignoring_case() {
    let rows = inbox_accounts(
        &[mail(ServiceProvider::Gmail, "a", "You@Example.test")],
        &[GoogleCalendarSyncState::connected(Some(
            "you@example.TEST".into(),
        ))],
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].provider, InboxProvider::Google);
    assert_eq!(rows[0].address, "You@Example.test");
    assert_eq!(rows[0].mail.as_ref().unwrap().id.as_deref(), Some("a"));
    assert!(rows[0].calendar.is_some());
}

#[test]
fn several_accounts_stay_separate_and_sorted() {
    let rows = inbox_accounts(
        &[
            mail(ServiceProvider::Outlook, "o", "work@example.test"),
            mail(ServiceProvider::Gmail, "b", "b@example.test"),
            mail(ServiceProvider::Gmail, "a", "a@example.test"),
        ],
        &[GoogleCalendarSyncState::connected(Some(
            "c@example.test".into(),
        ))],
    );
    let keys: Vec<_> = rows
        .iter()
        .map(|row| (row.provider, row.address.as_str()))
        .collect();
    assert_eq!(
        keys,
        [
            (InboxProvider::Google, "a@example.test"),
            (InboxProvider::Google, "b@example.test"),
            (InboxProvider::Google, "c@example.test"),
            (InboxProvider::Microsoft, "work@example.test"),
        ]
    );
    assert!(rows[2].mail.is_none() && rows[2].calendar.is_some());
}

#[test]
fn microsoft_never_takes_a_calendar_and_same_address_stays_per_family() {
    let rows = inbox_accounts(
        &[mail(ServiceProvider::Outlook, "o", "same@example.test")],
        &[GoogleCalendarSyncState::connected(Some(
            "same@example.test".into(),
        ))],
    );
    assert_eq!(rows.len(), 2);
    let microsoft = rows
        .iter()
        .find(|row| row.provider == InboxProvider::Microsoft)
        .unwrap();
    assert!(microsoft.calendar.is_none());
    assert!(!InboxProvider::Microsoft.has_calendar());
    assert!(InboxProvider::Google.has_calendar());
}

#[test]
fn disconnected_and_non_mail_rows_are_left_out() {
    let mut gone = mail(ServiceProvider::Gmail, "gone", "gone@example.test");
    gone.state = ConnectionState::Disconnected;
    let mut empty = mail(ServiceProvider::Gmail, "x", "x@example.test");
    empty.id = None;
    let rows = inbox_accounts(
        &[
            gone,
            empty,
            mail(ServiceProvider::Github, "gh", "octocat"),
            mail(ServiceProvider::Google, "g", "you@example.test"),
        ],
        &[GoogleCalendarSyncState::default()],
    );
    assert!(rows.is_empty());
}

#[test]
fn needs_sign_in_mail_still_has_a_row() {
    let mut stale = mail(ServiceProvider::Gmail, "s", "s@example.test");
    stale.state = ConnectionState::NeedsSignIn;
    let rows = inbox_accounts(&[stale], &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].mail.as_ref().unwrap().state,
        ConnectionState::NeedsSignIn
    );
}

#[test]
fn old_connection_json_without_a_mailbox_decodes() {
    let old = r#"{"id":"c","provider":"gmail","configured":true,"account":"a@example.test","scopes":[],"state":"connected"}"#;
    let connection: ServiceConnection = serde_json::from_str(old).unwrap();
    assert_eq!(connection.mailbox_id, None);
    assert_eq!(connection.provider, ServiceProvider::Gmail);
}
