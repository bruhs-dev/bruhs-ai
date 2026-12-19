use super::*;
use crate::mail::MailSendStatus;

#[test]
fn phase_blocking_and_status_text_cover_all_branches() {
    for phase in [
        ComposePhase::Review,
        ComposePhase::Send,
        ComposePhase::Status,
        ComposePhase::Reconcile,
    ] {
        assert!(phase.is_blocking());
    }
    for phase in [
        ComposePhase::Ready,
        ComposePhase::Local,
        ComposePhase::Server,
        ComposePhase::Upload,
        ComposePhase::SentUnconfirmed,
        ComposePhase::SentError,
        ComposePhase::Error,
    ] {
        assert!(!phase.is_blocking());
    }

    let base = ComposeStatusContext {
        phase: ComposePhase::Ready,
        selecting_files: false,
        local_saved: true,
        consumed: false,
        dirty: false,
        server_revision: 1,
        has_pending_send: false,
        latest_send: None,
        distinguish_local_only: true,
    };
    assert_eq!(
        compose_status_text(ComposeStatusContext {
            selecting_files: true,
            ..base
        }),
        "Reading the selected files…"
    );
    for phase in [
        ComposePhase::Local,
        ComposePhase::Server,
        ComposePhase::Upload,
        ComposePhase::Review,
        ComposePhase::Send,
        ComposePhase::Status,
        ComposePhase::Reconcile,
        ComposePhase::SentUnconfirmed,
        ComposePhase::SentError,
        ComposePhase::Error,
    ] {
        assert!(!compose_status_text(ComposeStatusContext { phase, ..base }).is_empty());
    }
    assert!(compose_status_text(ComposeStatusContext {
        local_saved: false,
        ..base
    })
    .contains("Waiting to save"));
    assert!(compose_status_text(ComposeStatusContext {
        consumed: true,
        ..base
    })
    .contains("accepted"));
    let accepted = MailSendStatus {
        host_id: "h1".into(),
        mailbox_id: "m1".into(),
        operation_id: "op1".into(),
        draft_id: "d1".into(),
        draft_revision: 1,
        state: MailDispatchState::Accepted,
        provider_message_id: None,
        provider_thread_id: None,
        problem: None,
    };
    assert!(compose_status_text(ComposeStatusContext {
        dirty: true,
        latest_send: Some(&accepted),
        ..base
    })
    .contains("Newer edits"));
    assert!(compose_status_text(ComposeStatusContext {
        has_pending_send: true,
        ..base
    })
    .contains("needs checking"));
    assert!(compose_status_text(ComposeStatusContext {
        dirty: true,
        ..base
    })
    .contains("Waiting for the mail server"));
    assert_eq!(
        compose_status_text(ComposeStatusContext {
            server_revision: 0,
            ..base
        }),
        "Saved on this device."
    );
    assert_eq!(
        compose_status_text(base),
        "Saved on this device and the mail server."
    );
}

#[test]
fn dispatch_messages_and_address_formatting() {
    for state in [
        MailDispatchState::Queued,
        MailDispatchState::Dispatching,
        MailDispatchState::Accepted,
        MailDispatchState::Uncertain,
        MailDispatchState::NeedsReview,
        MailDispatchState::Cancelled,
        MailDispatchState::Rejected,
    ] {
        assert!(!mail_dispatch_message(state, false).is_empty());
        assert!(!mail_dispatch_message(state, true).is_empty());
    }
    assert_ne!(
        mail_dispatch_message(MailDispatchState::Accepted, false),
        mail_dispatch_message(MailDispatchState::Accepted, true)
    );
    let formatted = format_mail_addresses(&[
        MailAddress {
            name: "Alice".into(),
            address: "a@example.com".into(),
        },
        MailAddress {
            name: String::new(),
            address: "b@example.com".into(),
        },
    ]);
    assert_eq!(formatted, "Alice <a@example.com>, b@example.com");
}
