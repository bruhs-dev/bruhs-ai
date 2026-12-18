use super::*;
use crate::{InboxMessage, InboxParticipant, InboxSource};

#[test]
fn suggestions_join_due_commitments_and_unanswered_conversations() {
    let mut relationship = RelationshipProfile::new("person-1", 1);
    let mut commitment =
        RelationshipItem::new(RelationshipItemKind::Commitment, "Send the brief", 1);
    commitment.due_at_ms = Some(10);
    relationship.add_item(commitment, 1);

    let mut conversation = InboxConversation::new(
        InboxSource::Slack,
        "Launch",
        vec![InboxParticipant {
            id: "participant-1".into(),
            display_name: "Ada".into(),
            address: String::new(),
            person_id: Some("person-1".into()),
        }],
        1,
    );
    conversation.receive(InboxMessage::incoming("Ada", "Any update?", 20));

    let suggestions = suggested_follow_ups(&[relationship], &[conversation], 30);
    assert_eq!(suggestions.len(), 2);
    assert_eq!(suggestions[0].reason, "Send the brief");
    assert_eq!(suggestions[1].reason, "Reply to Launch");
}

fn unanswered(subject: &str, person_id: &str, at: i64) -> InboxConversation {
    let mut conversation = InboxConversation::new(
        InboxSource::Email,
        subject,
        vec![InboxParticipant {
            id: format!("participant-{person_id}"),
            display_name: person_id.into(),
            address: String::new(),
            person_id: Some(person_id.into()),
        }],
        at,
    );
    conversation.receive(InboxMessage::incoming(person_id, "Any update?", at));
    conversation
}

/// A profile lists only its own person's follow ups, with or without
/// saved relationship details.
#[test]
fn a_profile_suggests_only_its_own_follow_ups() {
    let mut ada = RelationshipProfile::new("ada", 1);
    let mut reminder = RelationshipItem::new(RelationshipItemKind::Reminder, "Call Ada", 1);
    reminder.due_at_ms = Some(5);
    ada.add_item(reminder, 1);
    let conversations = [
        unanswered("Ada's question", "ada", 10),
        unanswered("Grace's question", "grace", 20),
    ];
    let relationships = [ada];

    let reasons = |person: &str| {
        person_follow_ups(person, &relationships, &conversations, 30)
            .into_iter()
            .map(|suggestion| suggestion.reason)
            .collect::<Vec<_>>()
    };
    assert_eq!(reasons("ada"), ["Call Ada", "Reply to Ada's question"]);
    assert_eq!(
        reasons("grace"),
        ["Reply to Grace's question"],
        "no saved details is no reason to hide a reply"
    );
    assert!(reasons("nobody").is_empty());
}

#[test]
fn items_can_be_edited_and_removed_with_the_same_due_options() {
    let mut profile = RelationshipProfile::new("person-1", 1);
    let item = RelationshipItem::with_due(
        RelationshipItemKind::Reminder,
        "  Call back ",
        RelationshipDue::Tomorrow,
        100,
    );
    assert_eq!(item.text, "Call back");
    assert_eq!(
        item.due_at_ms,
        Some(100 + crate::RELATIONSHIP_DUE_TOMORROW_MS)
    );
    let note = RelationshipItem::with_due(
        RelationshipItemKind::Note,
        "Likes tea",
        RelationshipDue::Tomorrow,
        100,
    );
    assert_eq!(note.due_at_ms, None, "notes are never due");
    let id = item.id.clone();
    profile.add_item(item, 100);
    profile.add_item(note.clone(), 101);
    profile.toggle_item(&id, 102);

    assert!(!profile.edit_item(
        &id,
        RelationshipItemEdit {
            kind: RelationshipItemKind::Commitment,
            text: "   ".into(),
            due: RelationshipDue::None,
        },
        103,
    ));
    assert_eq!(profile.updated_at_ms, 102, "a blank edit changes nothing");

    assert!(profile.edit_item(
        &id,
        RelationshipItemEdit {
            kind: RelationshipItemKind::Commitment,
            text: "Send the deck".into(),
            due: RelationshipDue::Tomorrow,
        },
        104,
    ));
    let edited = profile.items.iter().find(|item| item.id == id).unwrap();
    assert_eq!(edited.kind, RelationshipItemKind::Commitment);
    assert_eq!(edited.text, "Send the deck");
    assert_eq!(
        edited.due_at_ms,
        Some(100 + crate::RELATIONSHIP_DUE_TOMORROW_MS),
        "an existing due time is kept"
    );
    assert_eq!(edited.completed_at_ms, Some(102), "completion is kept");

    assert!(profile.edit_item(
        &id,
        RelationshipItemEdit {
            kind: RelationshipItemKind::Interaction,
            text: "Send the deck".into(),
            due: RelationshipDue::Tomorrow,
        },
        105,
    ));
    assert_eq!(
        profile
            .items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .due_at_ms,
        None,
        "interactions are never due"
    );

    assert!(profile.remove_item(&id, 106));
    assert!(!profile.remove_item(&id, 107));
    assert_eq!(profile.items, vec![note]);
    assert_eq!(profile.updated_at_ms, 106);
}
