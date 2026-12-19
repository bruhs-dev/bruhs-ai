//! Owned transcript rows with validation invalidated by every mutable borrow.
//! Segments own plain data; immutable access cannot change their validation fields.
use bruhs_models::{TranscriptSegment, TranscriptValidationError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::Mutex;

type Records = BTreeMap<String, Vec<TranscriptSegment>>;
type Validation = Option<(String, Result<(), TranscriptValidationError>)>;

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TranscriptMap {
    records: Records,
    // One result only; unrelated meeting reads may replace it. Never persisted.
    #[serde(skip)]
    validation: Mutex<Validation>,
}

impl TranscriptMap {
    #[cfg(any(unix, test))]
    pub(crate) fn validate(&self, meeting_id: &str) -> Result<(), TranscriptValidationError> {
        let records = self
            .records
            .get(meeting_id)
            .ok_or(TranscriptValidationError::InvalidSegments)?;
        let mut validation = self
            .validation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((id, result)) = validation.as_ref() {
            if id == meeting_id {
                return *result;
            }
        }
        let result = bruhs_models::validate_transcript_records(meeting_id, records);
        *validation = Some((meeting_id.to_owned(), result));
        result
    }
}

impl Deref for TranscriptMap {
    type Target = Records;
    fn deref(&self) -> &Self::Target {
        &self.records
    }
}

impl DerefMut for TranscriptMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // All mutable map/Vec/segment access passes through here. Outstanding
        // mutable borrows prevent validation until they end, even after panic.
        *self
            .validation
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        &mut self.records
    }
}

impl Clone for TranscriptMap {
    fn clone(&self) -> Self {
        Self {
            records: self.records.clone(),
            validation: Mutex::default(),
        }
    }
}

impl std::fmt::Debug for TranscriptMap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.records.fmt(formatter)
    }
}

impl FromIterator<(String, Vec<TranscriptSegment>)> for TranscriptMap {
    fn from_iter<T: IntoIterator<Item = (String, Vec<TranscriptSegment>)>>(iter: T) -> Self {
        Self {
            records: iter.into_iter().collect(),
            validation: Mutex::default(),
        }
    }
}

impl<'a> IntoIterator for &'a TranscriptMap {
    type Item = (&'a String, &'a Vec<TranscriptSegment>);
    type IntoIter = std::collections::btree_map::Iter<'a, String, Vec<TranscriptSegment>>;
    fn into_iter(self) -> Self::IntoIter {
        self.records.iter()
    }
}

impl<'a> IntoIterator for &'a mut TranscriptMap {
    type Item = (&'a String, &'a mut Vec<TranscriptSegment>);
    type IntoIter = std::collections::btree_map::IterMut<'a, String, Vec<TranscriptSegment>>;
    fn into_iter(self) -> Self::IntoIter {
        self.deref_mut().iter_mut()
    }
}

#[cfg(test)]
mod tests;
