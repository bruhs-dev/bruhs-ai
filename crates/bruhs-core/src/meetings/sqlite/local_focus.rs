use super::*;
use bruhs_models::{LocalFocusObservation, MAX_LOCAL_FOCUS_OBSERVATIONS};

pub(super) fn append(
    connection: &Connection,
    sample: &LocalFocusObservation,
) -> MeetingStoreResult<()> {
    if !sample.is_valid() {
        return Err(MeetingStoreError::InvalidInput(
            "Invalid local focus metadata.".into(),
        ));
    }
    records::required(
        records::meeting(connection, &sample.meeting_id)?,
        &sample.meeting_id,
    )?;
    if let Some(existing) = get::<LocalFocusObservation>(connection, "local_focus", &sample.id)? {
        return if &existing == sample {
            Ok(())
        } else {
            Err(MeetingStoreError::Conflict(
                "Local focus identity already used.".into(),
            ))
        };
    }
    let count: i64 = connection.query_row(
        "SELECT count(*) FROM local_focus WHERE meeting_id=?1",
        [&sample.meeting_id],
        |r| r.get(0),
    )?;
    if usize::try_from(count).is_ok_and(|count| count >= MAX_LOCAL_FOCUS_OBSERVATIONS) {
        return Err(MeetingStoreError::Conflict(
            "Local focus timeline is full; tracking must stop.".into(),
        ));
    }
    connection.execute(
        "INSERT INTO local_focus (id,meeting_id,observed,payload) VALUES (?1,?2,?3,?4)",
        rusqlite::params![
            sample.id,
            sample.meeting_id,
            sample.observed_at_ms,
            encode(sample)?
        ],
    )?;
    Ok(())
}

pub(super) fn list(
    connection: &Connection,
    meeting_id: &str,
) -> MeetingStoreResult<Vec<LocalFocusObservation>> {
    let mut statement = connection.prepare("SELECT id,observed,payload FROM local_focus WHERE meeting_id=?1 ORDER BY observed,id LIMIT ?2")?;
    let rows = statement.query_map(
        rusqlite::params![
            meeting_id,
            i64::try_from(MAX_LOCAL_FOCUS_OBSERVATIONS).unwrap_or(i64::MAX)
        ],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    rows.map(|row| {
        let (id, observed, payload) = row?;
        let sample: LocalFocusObservation = decode(payload)?;
        if !sample.is_valid()
            || sample.id != id
            || sample.meeting_id != meeting_id
            || sample.observed_at_ms != observed
        {
            return Err(MeetingStoreError::PersistenceFailed(
                "Invalid saved local focus metadata; original data preserved.".into(),
            ));
        }
        Ok(sample)
    })
    .collect()
}

#[cfg(test)]
mod tests;
