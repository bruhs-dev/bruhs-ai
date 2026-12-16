//! The live mail stream: handshake, coalescing, spacing, lag and ownership.
use super::*;
use bruhs_core::mail::MAILBOX_CHANGES_CAPACITY;
use std::time::{Duration, Instant};

/// A stream's frames as they arrive, parsed from the shared model.
struct Frames {
    response: reqwest::Response,
    text: String,
}

impl Frames {
    async fn open(fixture: &Fixture, owner: bool) -> Self {
        let mut request = fixture
            .http
            .get(format!("{}{MAIL_EVENTS_STREAM}", fixture.base));
        if owner {
            request = request.header(fixture.owner.0, &fixture.owner.1);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        Self {
            response,
            text: String::new(),
        }
    }

    /// The next data frame, or `None` if the stream ends or nothing comes
    /// within `wait`.
    async fn next(&mut self, wait: Duration) -> Option<MailStreamEvent> {
        let deadline = Instant::now() + wait;
        loop {
            while let Some(end) = self.text.find("\n\n") {
                let frame: String = self.text.drain(..end + 2).collect();
                if let Some(data) = frame.lines().find_map(|line| line.strip_prefix("data: ")) {
                    return Some(serde_json::from_str(data).unwrap());
                }
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            let chunk = tokio::time::timeout(left, self.response.chunk())
                .await
                .ok()?
                .unwrap()?;
            self.text.push_str(&String::from_utf8_lossy(&chunk));
        }
    }

    /// Every frame that arrives within `wait`.
    async fn within(&mut self, wait: Duration) -> Vec<MailStreamEvent> {
        let deadline = Instant::now() + wait;
        let mut frames = Vec::new();
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match self.next(left).await {
                Some(frame) => frames.push(frame),
                None => break,
            }
        }
        frames
    }
}

fn changed(mailbox: &str, revision: i64) -> MailStreamEvent {
    MailStreamEvent::MailboxChanged(MailboxRevision {
        mailbox_id: mailbox.into(),
        revision,
    })
}

#[tokio::test]
async fn the_owner_gets_stream_opened_then_coalesced_changes() {
    let fixture = Fixture::new().await;
    let mut frames = Frames::open(&fixture, true).await;
    assert_eq!(
        frames.next(Duration::from_secs(2)).await,
        Some(MailStreamEvent::StreamOpened)
    );
    for revision in 1..=3 {
        fixture
            .runtime
            .announce_mailbox_change_for_tests("m", revision);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    fixture.runtime.announce_mailbox_change_for_tests("n", 7);
    let mut got = frames.within(Duration::from_millis(1000)).await;
    got.sort_by_key(|frame| format!("{frame:?}"));
    assert_eq!(got, vec![changed("m", 3), changed("n", 7)]);
}

#[tokio::test]
async fn a_non_owner_connection_gets_no_frames() {
    let fixture = Fixture::new().await;
    let mut frames = Frames::open(&fixture, false).await;
    fixture.runtime.announce_mailbox_change_for_tests("m", 1);
    assert_eq!(frames.within(Duration::from_millis(500)).await, vec![]);
}

#[tokio::test]
async fn frames_for_one_mailbox_are_at_least_the_window_apart() {
    let fixture = Fixture::new().await;
    let mut frames = Frames::open(&fixture, true).await;
    assert_eq!(
        frames.next(Duration::from_secs(2)).await,
        Some(MailStreamEvent::StreamOpened)
    );
    for revision in 1..=20 {
        fixture
            .runtime
            .announce_mailbox_change_for_tests("m", revision);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let got = frames.within(Duration::from_millis(600)).await;
    assert!(got.len() <= 5, "{got:?}");
    assert_eq!(got.last(), Some(&changed("m", 20)));
}

#[tokio::test]
async fn a_lagged_subscriber_gets_stream_opened_again() {
    let fixture = Fixture::new().await;
    let mut frames = Frames::open(&fixture, true).await;
    assert_eq!(
        frames.next(Duration::from_secs(2)).await,
        Some(MailStreamEvent::StreamOpened)
    );
    // No await between sends, so the stream cannot keep up.
    for revision in 0..MAILBOX_CHANGES_CAPACITY + 20 {
        fixture
            .runtime
            .announce_mailbox_change_for_tests("m", i64::try_from(revision).unwrap());
    }
    assert_eq!(
        frames.next(Duration::from_secs(2)).await,
        Some(MailStreamEvent::StreamOpened)
    );
}

#[tokio::test]
async fn coalescing_keeps_the_newest_revision_not_the_last_announced() {
    let fixture = Fixture::new().await;
    let mut frames = Frames::open(&fixture, true).await;
    assert_eq!(
        frames.next(Duration::from_secs(2)).await,
        Some(MailStreamEvent::StreamOpened)
    );
    // A slower sync page can announce after a newer one within the window.
    fixture.runtime.announce_mailbox_change_for_tests("m", 5);
    fixture.runtime.announce_mailbox_change_for_tests("m", 3);
    assert_eq!(
        frames.within(Duration::from_millis(600)).await,
        vec![changed("m", 5)]
    );
}
