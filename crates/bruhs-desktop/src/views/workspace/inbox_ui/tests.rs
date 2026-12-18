use super::{
    conversation_people, element_key, inbox_date, inbox_day, inbox_row_label, AppView, Date,
    InboxCard, InboxConversation, InboxMessage, InboxSource,
};
use gpui::{Modifiers, TestAppContext};

#[gpui::test]
fn inbox_search_and_filters_reach_archived_full_text_and_refresh_after_edits(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = super::super::performance_tests::fixture(cx);
    workspace.update(cx, |workspace, cx| {
        workspace.active_view = AppView::Inbox;
        workspace.inbox_conversations.clear();
        for (id, archived) in [("open", false), ("archived", true)] {
            let mut conversation = InboxConversation::new(InboxSource::Email, id, vec![], 10);
            conversation.id = id.into();
            conversation.receive(InboxMessage::incoming(
                "Ada",
                format!("{} Deep CAFÉ 世界", "x".repeat(300)),
                20,
            ));
            conversation.set_archived(archived);
            workspace.inbox_conversations.push(conversation);
        }
        workspace.persist_and_notify(cx);
    });
    cx.run_until_parked();
    let archived_row =
        Box::leak(format!("desktop-inbox-card-{}", element_key("archived")).into_boxed_str());
    let open_row =
        Box::leak(format!("desktop-inbox-card-{}", element_key("open")).into_boxed_str());
    assert!(cx.debug_bounds(open_row).is_some());
    assert!(cx.debug_bounds(archived_row).is_none());
    let archived = cx.debug_bounds("desktop-inbox-view-Archived").unwrap();
    cx.simulate_click(archived.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(archived_row).is_some(),
        "archived conversations must remain reachable"
    );
    assert!(cx.debug_bounds(open_row).is_none());
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.inbox_page = usize::MAX;
        workspace
            .inbox_search_input
            .update(cx, |input, cx| input.focus(window, cx));
    });
    cx.simulate_input("deep café 世界");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(archived_row).is_some(),
        "search includes full text beyond the row preview"
    );
    workspace.read_with(cx, |workspace, _| assert_eq!(workspace.inbox_page, 0));
    workspace.update(cx, |workspace, cx| {
        workspace.inbox_conversations[1].messages[0].body =
            "Changed without changing the record count or timestamp".into();
        workspace.persist_and_notify(cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(archived_row).is_none(),
        "saved edits must invalidate the full-text index"
    );
    assert!(cx.debug_bounds("desktop-inbox-empty").is_some());
    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .inbox_search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
    });
    cx.run_until_parked();
    let all = cx.debug_bounds("desktop-inbox-view-All").unwrap();
    cx.simulate_click(all.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds(open_row).is_some());
    assert!(cx.debug_bounds(archived_row).is_some());
}

/// A row reads as the web's row does, from its content: read state,
/// sender, date, subject, Important, preview and source.
#[test]
fn inbox_rows_read_their_content_in_order() {
    let card = InboxCard {
        id: "launch".into(),
        source: InboxSource::Email,
        subject: "Launch review".into(),
        sender: "Ada".into(),
        preview: "Can we walk through it?".into(),
        unread: true,
        important: true,
        has_draft: true,
        message_at_ms: i64::MAX,
    };
    assert_eq!(
            inbox_row_label(&card),
            "Unread conversation: Ada Unknown date Launch review Important Draft Can we walk through it? Email"
        );
    let read = InboxCard {
        subject: " ".into(),
        unread: false,
        important: false,
        has_draft: false,
        source: InboxSource::Import,
        ..card
    };
    assert_eq!(
        inbox_row_label(&read),
        "Read conversation: Ada Unknown date (No subject) Can we walk through it? Other"
    );
}

#[test]
fn inbox_days_read_as_words_near_today() {
    let today = Date::new(2026, 12, 8).unwrap();
    let day = |y, m, d| inbox_day(Date::new(y, m, d).unwrap(), today);
    assert_eq!(day(2026, 12, 8), None, "today shows the time");
    assert_eq!(day(2026, 12, 7).as_deref(), Some("Yesterday"));
    assert_eq!(day(2026, 12, 4).as_deref(), Some("Fri"));
    assert_eq!(day(2026, 12, 2).as_deref(), Some("Wed"));
    assert_eq!(day(2026, 12, 1).as_deref(), Some("Dec 1"));
    assert_eq!(day(2025, 12, 1).as_deref(), Some("Dec 1, 2025"));
    assert_eq!(day(2026, 12, 9).as_deref(), Some("Dec 9"), "a later day");
}

#[test]
fn conversation_people_show_email_addresses_then_the_source() {
    let person = |name: &str, address: &str| bruhs_models::InboxParticipant {
        id: name.into(),
        display_name: name.into(),
        address: address.into(),
        person_id: None,
    };
    let mut mail = InboxConversation::new(
        InboxSource::Email,
        "Notes",
        vec![person("Ada", "ada@example.com"), person("Grace", "")],
        0,
    );
    assert_eq!(conversation_people(&mail), "Ada <ada@example.com>, Grace");
    mail.source = InboxSource::Slack;
    assert_eq!(conversation_people(&mail), "Ada, Grace");
    mail.participants.clear();
    assert_eq!(conversation_people(&mail), "");
}

#[test]
fn inbox_rejects_dates_outside_the_calendar_range() {
    assert_eq!(inbox_date(i64::MAX), "Unknown date");
    assert_eq!(inbox_date(i64::MIN), "Unknown date");
}
