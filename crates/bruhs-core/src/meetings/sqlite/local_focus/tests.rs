use super::*;
use crate::meetings::MeetingRecords;

#[tokio::test]
async fn local_focus_schema_three_upgrade_and_quota_preserve_old_data() {
    let directory = bruhs_os::temp::tempdir().unwrap();
    let path = directory.path().join("synthetic.sqlite3");
    let store = SqliteMeetingStore::open(&path).await.unwrap();
    let meeting = bruhs_models::Meeting::new("Retained meeting", 1.0);
    store.create_meeting(meeting.clone()).await.unwrap();
    store
        .call(|connection| {
            connection.execute_batch(
                "DROP TABLE segment_removals; DROP TABLE local_focus; PRAGMA user_version=3;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    drop(store);
    let store = SqliteMeetingStore::open(&path).await.unwrap();
    assert_eq!(
        store.get_meeting(&meeting.id).await.unwrap(),
        Some(meeting.clone())
    );
    let id = meeting.id.clone();
    store
        .call(move |connection| {
            write(connection, |connection| {
                let mut insert = connection.prepare(
                    "INSERT INTO local_focus (id,meeting_id,observed,payload) VALUES (?1,?2,1,?3)",
                )?;
                for index in 0..MAX_LOCAL_FOCUS_OBSERVATIONS {
                    let sample = LocalFocusObservation {
                        id: index.to_string(),
                        meeting_id: id.clone(),
                        observed_at_ms: 1,
                        focus: bruhs_models::LocalFocus::Unavailable {},
                    };
                    insert.execute(rusqlite::params![sample.id, id, encode(&sample)?])?;
                }
                Ok(())
            })
        })
        .await
        .unwrap();
    let sample = LocalFocusObservation {
        id: "over-limit".into(),
        meeting_id: meeting.id.clone(),
        observed_at_ms: 2,
        focus: bruhs_models::LocalFocus::Unavailable {},
    };
    assert!(matches!(
        store.append_local_focus(sample).await,
        Err(MeetingStoreError::Conflict(_))
    ));
    assert_eq!(
        store.list_local_focus(&meeting.id).await.unwrap().len(),
        MAX_LOCAL_FOCUS_OBSERVATIONS
    );
}
