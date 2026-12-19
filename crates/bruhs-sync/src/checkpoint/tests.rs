use super::*;
#[test]
fn remote_sync_checkpoint_replays_only_current_bytes() {
    let common = "☕".repeat(850);
    let mut old = View::encode(&format!("{common}obsolete decision{common}"), 8192).unwrap();
    let current = format!("{common}granted{common}");
    let new = View::encode(&current, 8192).unwrap();
    let persisted = serde_json::to_string(&old.checkpoint()).unwrap();
    assert!(!persisted.contains("obsolete"));
    let checkpoint = serde_json::from_str(&persisted).unwrap();
    assert!(matches!(
        new.resume("other", &checkpoint),
        Update::Reset { .. }
    ));
    let patch = new.resume(old.cursor(), &checkpoint);
    assert!(
        matches!(&patch,Update::Splice{text,..} if text.len()<1024 && !text.contains("obsolete"))
    );
    assert_eq!(
        old.apply::<String>(patch, 8192, |_| true),
        Ok(Some(current))
    );
}
