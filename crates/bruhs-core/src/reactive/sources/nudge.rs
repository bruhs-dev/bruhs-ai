//! New-mail routines wait on their timer, but a mailbox check that saves new
//! mail wakes them early. A wake never polls faster than the minimum spacing.

use super::{ReactiveRuntime, SourceKind};
use bruhs_models::apps::{APP_POLL_MIN_MS, POLL_APP_MAIL};
use std::time::Duration;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::{sleep_until, Instant};

/// New-mail announcements for one routine's mailbox.
pub(super) struct MailNudges {
    pub(super) mailbox: String,
    pub(super) announcements: broadcast::Receiver<String>,
}

impl MailNudges {
    /// None for other sources, and while the server has no mail runtime.
    pub(super) fn subscribe(runtime: &ReactiveRuntime, kind: &SourceKind) -> Option<Self> {
        let SourceKind::AppPoll { app, account, .. } = kind else {
            return None;
        };
        if app != POLL_APP_MAIL {
            return None;
        }
        let mail = runtime.apps()?.mail()?;
        Some(Self {
            mailbox: account.clone(),
            announcements: mail.subscribe_new_mail(),
        })
    }

    /// Returns when the next poll is due: after `delay`, or sooner when this
    /// mailbox saves new mail, but not before the minimum spacing from
    /// `last_started`. False once announcements can no longer arrive; the
    /// timer has still run out by then.
    pub(super) async fn wait(&mut self, delay: Duration, last_started: Instant) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            let nudged = tokio::select! {
                () = sleep_until(deadline) => return true,
                received = self.announcements.recv() => match received {
                    Ok(mailbox) => mailbox == self.mailbox,
                    // Missed announcements may have named this mailbox.
                    Err(RecvError::Lagged(_)) => true,
                    Err(RecvError::Closed) => {
                        sleep_until(deadline).await;
                        return false;
                    }
                },
            };
            if nudged {
                let earliest = last_started + Duration::from_millis(APP_POLL_MIN_MS);
                sleep_until(earliest.min(deadline)).await;
                // Announcements that arrived during the spacing wait share this poll.
                while matches!(
                    self.announcements.try_recv(),
                    Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_))
                ) {}
                return true;
            }
        }
    }
}
