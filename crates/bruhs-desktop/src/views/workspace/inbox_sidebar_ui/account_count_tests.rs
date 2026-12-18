use super::{inbox_browse::Browse, view_count};
use bruhs_models::{InboxConversation, InboxDirectory, InboxFilter, InboxMessage, InboxSource};

#[test]
fn accounts_count_what_the_chosen_view_holds_and_add_up_to_it() {
    let conversation = |source, id: &str, unread: bool, archived: bool| {
        let mut item = InboxConversation::new(source, id, vec![], 1);
        item.id = id.into();
        item.receive(InboxMessage::incoming("Ada", "Hi", 1));
        item.mark_read(!unread);
        item.set_archived(archived);
        item
    };
    let records = [
        conversation(InboxSource::Email, "mail-unread", true, false),
        conversation(InboxSource::Email, "mail-read", false, false),
        conversation(InboxSource::Slack, "slack-unread", true, false),
        conversation(InboxSource::Slack, "slack-archived", false, true),
    ];
    let summary = Browse::new(InboxDirectory::new(&records)).summary(&records, 0);
    assert_eq!(summary.accounts.len(), 2);
    let account_counts = |filter| {
        (
            view_count(filter, summary.all),
            summary
                .each
                .iter()
                .map(|counts| view_count(filter, *counts))
                .collect::<Vec<_>>(),
        )
    };
    let sum = |each: &[Option<usize>]| each.iter().flatten().sum::<usize>();
    // Inbox counts what is open, so the read mail counts too.
    let (all, each) = account_counts(InboxFilter::Inbox);
    assert_eq!(all, Some(3));
    assert_eq!(sum(&each), 3);
    // Unread counts only what is unread.
    let (all, each) = account_counts(InboxFilter::Unread);
    assert_eq!(all, Some(2));
    assert_eq!(each, vec![Some(1), Some(1)]);
    // Archived shows no count, and neither do its accounts.
    let (all, each) = account_counts(InboxFilter::Archived);
    assert_eq!(all, None);
    assert_eq!(each, vec![None, None]);
}
