use bruhs_models::{
    connections::ServiceProvider::Gmail, mail::*, InboxConversation, InboxMessage, InboxSource,
};

pub fn accounts(added: i64) -> MailboxesSnapshot {
    MailboxesSnapshot {
        host_id: "fixture".into(),
        mailboxes: vec![MailboxSummary {
            mailbox_id: "saved".into(),
            provider: Gmail,
            last_connection_id: "local".into(),
            account_label: "alex@example.test".into(),
            revision: added + 1,
            threads: (60 + added).try_into().expect("small fixture"),
            drafts: 0,
        }],
    }
}

pub fn rows(added: i64) -> MailThreadsPage {
    let rows: Vec<_> = (-added..60)
        .map(|id| {
            let thread = thread(id);
            MailThreadRow {
                external_id: thread.connected_mail.external_thread_id.clone(),
                card: connected_mail_card(&thread.conversation, &thread.connected_mail),
            }
        })
        .collect();
    MailThreadsPage {
        host_id: "fixture".into(),
        mailbox_id: "saved".into(),
        revision: added + 1,
        page: 0,
        total_matches: rows.len().try_into().expect("small fixture"),
        rows,
    }
}

pub fn thread(id: i64) -> ConnectedMailThread {
    let who = match id.rem_euclid(4) {
        0 => "Mira Stone",
        1 => "Kai Quinn",
        2 => "Robin Lane",
        _ => "Theo Moss",
    };
    let title = if id < 0 {
        format!("New invitation {}", -id)
    } else {
        format!("Studio review {id:02}")
    };
    let sent = 1_797_746_400_000 - id * 900_000;
    let mut conversation = InboxConversation::new(InboxSource::Email, &title, vec![], sent);
    conversation.id = format!("studio-{id}");
    let mut text =
        String::from("Could you review these notes before the next meeting?\n\nHi Alex,\n\n");
    for line in 1..=24 {
        text.push_str(&format!("Review {id:02}.{line}. Please confirm the room, timing, and materials for the workshop.\n\n"));
    }
    let mut incoming = InboxMessage::incoming(who, &text, sent);
    incoming.id = format!("note-{id}");
    conversation.receive(incoming);
    let detail = MailMessageDetail {
        id: format!("note-{id}"),
        external_id: format!("message-{id}"),
        label_ids: vec!["INBOX".into()],
        envelope: MailEnvelope {
            subject: title,
            from: vec![MailAddress {
                name: who.into(),
                address: format!("{}@example.test", who.replace(' ', ".").to_lowercase()),
            }],
            to: vec![MailAddress {
                name: String::new(),
                address: "alex@example.test".into(),
            }],
            ..Default::default()
        },
        attachments: vec![],
        body_from_html: false,
    };
    ConnectedMailThread {
        conversation,
        connected_mail: ConnectedMailMetadata {
            provider: Gmail,
            mailbox_id: "saved".into(),
            external_thread_id: id.to_string(),
            messages: vec![detail],
        },
    }
}
