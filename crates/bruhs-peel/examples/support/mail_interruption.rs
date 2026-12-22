use super::mail_recovery;
pub(super) fn interrupted_save(
    op: &bruhs_peel::chat::mail::Operation,
    failed: &std::cell::Cell<bool>,
) -> Option<bruhs_peel::chat::InboxData> {
    use bruhs_peel::chat::{mail::Operation, InboxData};
    if let Operation::Save {
        client,
        local: Some(2),
        reply: None,
        content,
    } = op
    {
        assert_eq!(client, "attachments");
        assert_eq!(content.body, "Keep the latest plan for Wednesday.");
        assert_eq!(content.attachments, ["server-file"]);
        if !failed.replace(true) {
            return Some(InboxData {
                error: Some("Couldn’t access drafts on this device.".into()),
                ..Default::default()
            });
        }
        let mut saved = mail_recovery(&Operation::Open(client.clone())).expect("fixture draft");
        saved.files.truncate(1);
        let draft = saved.draft.as_mut().expect("saved response");
        draft.content = content.clone();
        draft.local = Some(3);
        draft.revision = 3;
        draft.dirty = false;
        return Some(InboxData {
            compose: Some(Box::new(saved)),
            ..Default::default()
        });
    }
    if failed.get() && matches!(op, Operation::List { .. }) {
        return Some(InboxData {
            compose: mail_recovery(op).map(Box::new),
            error: Some("Reconnect this email account.".into()),
            ..Default::default()
        });
    }
    None
}
