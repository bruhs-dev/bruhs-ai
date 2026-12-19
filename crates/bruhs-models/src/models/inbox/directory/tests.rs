use super::*;
use crate::InboxMessage;

#[test]
fn displayed_message_date_does_not_change_when_a_draft_is_saved() {
    let mut conversation = InboxConversation::new(InboxSource::Email, "Launch", vec![], 10);
    assert_eq!(InboxCard::from(&conversation).message_at_ms, 10);
    conversation.receive(InboxMessage::incoming("Ada", "Original message", 20));
    conversation.upsert_draft("Unsent reply", 40);
    let card = InboxCard::from(&conversation);
    assert_eq!(card.message_at_ms, 20);
    assert_eq!(card.preview, "Original message");
    conversation.send_draft(50);
    assert_eq!(InboxCard::from(&conversation).message_at_ms, 50);
}

fn records(count: usize) -> Vec<InboxConversation> {
    (0..count)
        .map(|i| {
            let at = i64::try_from(i).unwrap();
            let mut item =
                InboxConversation::new(InboxSource::Email, format!("Subject {i}"), vec![], at);
            item.id = format!("conversation-{i:04}");
            item.receive(InboxMessage::incoming(
                "Person",
                format!("{}\nDeep CAFÉ 世界 {i}", "🦀".repeat(200)),
                at,
            ));
            item
        })
        .collect()
}

#[test]
fn a_refresh_equals_a_fresh_directory_after_any_edit() {
    let mut items = records(6);
    let mut directory = InboxDirectory::new(&items);
    let edits: [fn(&mut Vec<InboxConversation>); 10] = [
        // Same length, one character changed: no timestamp or count moves.
        |items| {
            let body = &mut items[0].messages[0].body;
            *body = body.replacen('🦀', "🦞", 1);
        },
        // The same, in ASCII text.
        |items| items[4].subject = items[4].subject.replace("Subject", "Subjekt"),
        // Case only: the lowercased search text stays the same.
        |items| items[1].subject = items[1].subject.to_uppercase(),
        |items| items[2].upsert_draft("Unsent ΟΔΟΣ reply", 7),
        |items| items[2].upsert_draft("Unsent ΟΔΟΣ reply, longer", 8),
        |items| {
            items[3].receive(InboxMessage::incoming("Person", "A new Σ message", 9));
        },
        |items| {
            items[4].participants.push(super::super::InboxParticipant {
                id: "added".into(),
                display_name: "Zoë".into(),
                address: "ZOE@EXAMPLE.COM".into(),
                person_id: None,
            })
        },
        |items| items[5].mark_read(true),
        |items| {
            items.remove(1);
        },
        |items| items.reverse(),
    ];
    for edit in edits {
        edit(&mut items);
        directory = directory.refresh(&items);
        assert!(directory == InboxDirectory::new(&items));
    }
    // The draft's final sigma lowercases as `str::to_lowercase` does.
    let found = |query: &str| directory.matching(query, InboxFilter::All, None, 10).len();
    assert_eq!(found("οδος reply, longer"), 1);
    assert_eq!(found("οδοσ reply"), 0);
    assert_eq!(found("unsent οδος reply,"), 1);
}

#[test]
fn set_unread_matches_a_fresh_directory() {
    let mut items = records(4);
    let mut directory = InboxDirectory::new(&items);
    items[1].mark_read(true);
    assert!(directory.set_unread(&items[1].id, false));
    assert!(directory == InboxDirectory::new(&items));
    items[1].mark_read(false);
    assert!(directory.set_unread(&items[1].id, true));
    assert!(directory == InboxDirectory::new(&items));
    assert!(!directory.set_unread("missing", false));
}

#[test]
fn previews_keep_160_characters_on_one_line() {
    assert_eq!(preview("a\nb"), "a b");
    let long = format!("{}\n{}", "é".repeat(159), "x".repeat(10));
    let short = preview(&long);
    assert_eq!(short.chars().count(), PREVIEW_CHARS);
    assert!(short.ends_with(' '));
    assert_eq!(preview(""), "");
}

#[test]
fn pages_reach_every_record_and_clamp_after_filters_or_deletion() {
    let directory = InboxDirectory::new(&records(205));
    let matches = directory.matching("", InboxFilter::All, None, 500);
    let all = (0..3)
        .flat_map(|page| directory.page(&matches, page))
        .map(|card| card.id)
        .collect::<Vec<_>>();
    assert_eq!(all.len(), 205);
    assert_eq!(
        all.iter().collect::<std::collections::HashSet<_>>().len(),
        205
    );
    assert_eq!(all[0], "conversation-0204");
    assert_eq!(all[204], "conversation-0000");
    assert_eq!(directory.page(&matches, usize::MAX).len(), 5);
    let narrowed = directory.matching("DEEP café 世界 204", InboxFilter::All, None, 500);
    assert_eq!(
        directory.page(&narrowed, usize::MAX)[0].id,
        "conversation-0204"
    );
    assert!(directory.page(&[], usize::MAX).is_empty());
    assert_eq!(InboxDirectory::page_start(0, usize::MAX), 0);
}

#[test]
fn previews_are_bounded_but_search_keeps_full_message_and_participant_fields() {
    let mut items = records(1);
    items[0].participants.push(super::super::InboxParticipant {
        id: "person".into(),
        display_name: "Renée".into(),
        address: "ADDRESS@EXAMPLE.COM".into(),
        person_id: None,
    });
    let directory = InboxDirectory::new(&items);
    for query in ["renée", "address@example.com", "DEEP café 世界 0"] {
        assert_eq!(directory.matching(query, InboxFilter::All, None, 1), [0]);
    }
    let card = &directory.page(&[0], 0)[0];
    assert_eq!(card.preview.chars().count(), PREVIEW_CHARS);
    assert_eq!(card.sender, "Renée");
    assert!(!card.preview.contains("Deep"));
    assert!(directory
        .matching("Renée Subject", InboxFilter::All, None, 1)
        .is_empty());
}

#[test]
fn counts_and_filter_membership_follow_snooze_deadlines_and_triage() {
    let mut items = records(3);
    items[0].set_archived(true);
    items[1].snooze_until(Some(10));
    items[2].mark_read(true);
    let directory = InboxDirectory::new(&items);
    assert_eq!(
        directory.counts(None, 5),
        InboxCounts {
            open: 1,
            unread: 1,
            needs_reply: 2,
            snoozed: 1
        }
    );
    assert_eq!(directory.counts(None, 10).open, 2);
    for (filter, expected) in [
        (InboxFilter::Inbox, 1),
        (InboxFilter::Unread, 1),
        (InboxFilter::Snoozed, 1),
        (InboxFilter::Archived, 1),
        (InboxFilter::All, 3),
    ] {
        assert_eq!(directory.matching("", filter, None, 5).len(), expected);
    }
}

#[test]
fn each_account_lists_once_with_its_unread_and_narrows_the_list() {
    let conversation = |source, account: &str, unread, at| {
        let mut conversation = InboxConversation::new(source, "Hello", vec![], at);
        conversation.account_label = account.into();
        conversation.unread = unread;
        conversation
    };
    let directory = InboxDirectory::new(&[
        conversation(InboxSource::Slack, "", true, 1),
        conversation(InboxSource::Email, "work@example.com", true, 2),
        conversation(InboxSource::Email, " home@example.com ", false, 3),
        conversation(InboxSource::Email, "work@example.com", true, 4),
    ]);
    let rows = directory.accounts();
    let names: Vec<_> = rows
        .iter()
        .map(|row| (row.account.name().into_owned(), row.unread))
        .collect();
    // Email before Slack, as the sources are ordered; a blank account is
    // named for its source.
    assert_eq!(
        names,
        [
            ("home@example.com".to_string(), 0),
            ("work@example.com".to_string(), 2),
            ("Slack account".to_string(), 1)
        ]
    );
    let work = &rows[1].account;
    assert_eq!(
        directory
            .matching("", InboxFilter::All, Some(work), 0)
            .len(),
        2
    );
    assert_eq!(directory.counts(Some(work), 0).unread, 2);
    assert_eq!(directory.counts(None, 0).unread, 3);
}
