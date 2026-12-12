//! A meeting's transcript as the server serves it: the capture daemon's
//! current copy, committed to the store before anyone sees it, or the saved
//! copy when capture is unavailable or its reply is rejected.

use crate::meetings::MeetingStoreError;
use crate::store::AppState;
use bruhs_models::ids::MeetingId;
use bruhs_models::TranscriptSegment;

/// Where the returned segments came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptSource {
    /// Capture's reply, now committed to the store.
    Capture,
    /// The store's copy.
    Saved,
}

impl TranscriptSource {
    /// Wire value of the `x-bruhs-transcript-source` header.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Saved => "saved",
        }
    }
}

/// What happened to the refresh from capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscriptRefresh {
    /// Capture answered and its copy was committed.
    Current,
    /// Capture did not answer.
    Unavailable,
    /// Capture answered but its copy was not committed (stale, or it would
    /// have dropped or rewritten saved speech).
    Rejected,
}

impl TranscriptRefresh {
    /// Wire value of the `x-bruhs-transcript-refresh` header.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Unavailable => "unavailable",
            Self::Rejected => "rejected",
        }
    }
}

/// The transcript and how fresh it is.
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshedTranscript {
    pub segments: Vec<TranscriptSegment>,
    pub source: TranscriptSource,
    pub refresh: TranscriptRefresh,
}

/// Why no transcript can be served.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TranscriptError {
    #[error("Meeting no longer exists.")]
    MeetingNotFound,
    /// Capture did not answer and nothing is saved. An empty list would
    /// claim the meeting had no speech.
    #[error("Capture transcript is unavailable and no saved transcript exists. Retry when capture is connected.")]
    Unavailable(#[source] crate::CaptureClientError),
    /// Reading the store failed, or capture's copy was rejected and nothing
    /// is saved to fall back on.
    #[error(transparent)]
    Store(#[from] MeetingStoreError),
}

impl AppState {
    /// The transcript of `meeting_id`, refreshed from capture first.
    /// Capture's copy is validated and committed before it is returned, so
    /// a reply the store refuses is never published; the saved copy is
    /// served instead, and a failed refresh never reads as an empty meeting.
    pub async fn refreshed_transcript(
        &self,
        meeting_id: &MeetingId,
    ) -> Result<RefreshedTranscript, TranscriptError> {
        let id = meeting_id.as_str();
        self.refresh_from(id, crate::capture_client::list_segments(id))
            .await
    }

    async fn refresh_from(
        &self,
        id: &str,
        capture: impl std::future::Future<
            Output = Result<Vec<TranscriptSegment>, crate::CaptureClientError>,
        >,
    ) -> Result<RefreshedTranscript, TranscriptError> {
        let store = self.meetings();
        if store.get_meeting(id).await?.is_none() {
            return Err(TranscriptError::MeetingNotFound);
        }
        let saved = store.list_segments(id).await?;
        let incoming = match capture.await {
            Ok(incoming) => incoming,
            Err(error) => {
                // The pre-fetch snapshot is only a compare-and-swap baseline.
                // Capture can stall while a user removes speech or the meeting.
                let guard = self.lock_transcript_events().await;
                if store.get_meeting(id).await?.is_none() {
                    return Err(TranscriptError::MeetingNotFound);
                }
                let current = store.list_segments(id).await?;
                drop(guard);
                if current.is_empty() {
                    return Err(TranscriptError::Unavailable(error));
                }
                tracing::debug!("capture transcript unavailable for {id}: {error}");
                return Ok(RefreshedTranscript {
                    segments: current,
                    source: TranscriptSource::Saved,
                    refresh: TranscriptRefresh::Unavailable,
                });
            }
        };
        match store.cache_transcript(id, saved, incoming).await {
            Ok(segments) => Ok(RefreshedTranscript {
                segments,
                source: TranscriptSource::Capture,
                refresh: TranscriptRefresh::Current,
            }),
            Err(error) => {
                // A competing fetch may have committed a newer snapshot. Never
                // publish the uncommitted reply or mistake a failed refresh
                // for empty.
                let current = store.list_segments(id).await?;
                if current.is_empty() {
                    return Err(error.into());
                }
                tracing::debug!("capture transcript rejected for {id}: {error}");
                Ok(RefreshedTranscript {
                    segments: current,
                    source: TranscriptSource::Saved,
                    refresh: TranscriptRefresh::Rejected,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn capture_failure_cannot_replay_speech_deleted_during_refresh() {
        let state = AppState::new();
        let store = state.meetings();
        let meeting = store
            .create_meeting(bruhs_models::Meeting::new("Synthetic", 1.0))
            .await
            .unwrap();
        let id = &meeting.id;
        for chunk in ["deleted", "retained"] {
            store
                .append_segment(TranscriptSegment {
                    id: chunk.into(),
                    meeting_id: id.clone(),
                    text: chunk.into(),
                    speaker_id: None,
                    start_ms: 0,
                    end_ms: 1,
                    confidence: 1.0,
                    partial: false,
                    speaker_confidence: None,
                })
                .await
                .unwrap();
        }
        let refresh = state
            .refresh_from(id, async {
                let _guard = state.lock_transcript_events().await;
                store.remove_segment(id, "deleted").await.unwrap();
                Err(crate::CaptureClientError::NotRunning)
            })
            .await
            .unwrap();
        assert_eq!(refresh.source, TranscriptSource::Saved);
        assert_eq!(refresh.segments.len(), 1);
        assert_eq!(refresh.segments[0].id, "retained");
        let missing = state
            .refresh_from(id, async {
                let _guard = state.lock_transcript_events().await;
                assert!(store.delete_meeting(&id.parse().unwrap()).await.unwrap());
                Err(crate::CaptureClientError::NotRunning)
            })
            .await;
        assert!(matches!(missing, Err(TranscriptError::MeetingNotFound)));
    }
}
