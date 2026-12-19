//! Final-pass segments are published only after a successful append. The first
//! write error is sticky: later callback success cannot hide a missing segment.
use super::segments_log::{append_segment, LogError};
use crate::state::CaptureState;
use bruhs_models::{MeetingEvent, TranscriptSegment};
use std::path::Path;

pub(super) struct SegmentSink<'a> {
    state: &'a CaptureState,
    path: &'a Path,
    error: Option<LogError>,
}

impl<'a> SegmentSink<'a> {
    pub fn new(state: &'a CaptureState, path: &'a Path) -> Self {
        Self {
            state,
            path,
            error: None,
        }
    }

    pub fn push(&mut self, segment: TranscriptSegment) {
        if self.error.is_some() {
            return;
        }
        if let Err(error) = append_segment(self.path, &segment) {
            self.error = Some(error);
            return;
        }
        self.state.emit(MeetingEvent::Segment {
            meeting_id: segment.meeting_id.clone(),
            segment,
        });
    }

    pub fn finish(self) -> Result<(), LogError> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
