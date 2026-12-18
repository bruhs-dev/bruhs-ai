use super::*;
use bruhs_models::{InboxMessage, InboxSource};

#[test]
fn inbox_reuses_unchanged_rows_and_counts_until_the_exact_snooze_boundary() {
    let mut mail = InboxConversation::new(InboxSource::Email, "Alpha", vec![], 1);
    mail.id = "mail".into();
    mail.receive(InboxMessage::incoming("Ada", "first", 1));
    let mut chat = InboxConversation::new(InboxSource::Slack, "Beta", vec![], 2);
    chat.id = "chat".into();
    chat.receive(InboxMessage::incoming("Bob", "second", 2));
    chat.snoozed_until_ms = Some(20);
    let rows = [mail, chat];
    let mut browse = Browse::new(InboxDirectory::new(&rows));
    let summary = browse.summary(&rows, 10);
    assert_eq!(summary.next_wake, Some(20));
    assert_eq!(summary.all.open, 1);
    let page = browse.page("", InboxFilter::Inbox, None, 0, 10);
    assert_eq!(page.total, 1);
    assert_eq!(page.cards[0].id, "mail");
    assert!(Rc::ptr_eq(&summary, &browse.summary(&rows, 19)));
    assert!(Rc::ptr_eq(
        &page,
        &browse.page("", InboxFilter::Inbox, None, 0, 19)
    ));
    let awake = browse.summary(&rows, 20);
    assert_eq!(awake.next_wake, None);
    assert_eq!(awake.all.open, 2);
    assert_eq!(browse.page("", InboxFilter::Inbox, None, 0, 20).total, 2);
    let account = InboxAccount::of(&rows[1]);
    assert_eq!(awake.counts(awake.selected(Some(&account))).open, 1);
    assert_eq!(
        browse
            .page("", InboxFilter::Inbox, Some(&account), 0, 20)
            .cards[0]
            .id,
        "chat"
    );
    assert_eq!(
        browse
            .page("first", InboxFilter::Inbox, Some(&account), 0, 20)
            .total,
        0
    );
    assert_eq!(browse.page("", InboxFilter::Unread, None, 0, 20).total, 2);
    browse.mark_read("mail");
    assert_eq!(browse.summary(&rows, 20).all.unread, 1);
    assert_eq!(browse.page("", InboxFilter::Unread, None, 0, 20).total, 1);
    assert_eq!(browse.summary(&rows, 19).all.open, 1);
    assert_eq!(browse.page("", InboxFilter::Inbox, None, 0, 19).total, 1);
}
