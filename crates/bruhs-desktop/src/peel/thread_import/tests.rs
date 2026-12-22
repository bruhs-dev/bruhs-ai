use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
fn thread_import_codex_uses_only_the_configured_synthetic_root() {
    let home = bruhs_os::temp::tempdir().unwrap();
    let reader = Reader(ImportRoots::under(home.path()));
    let root = reader.0.codex.join("sessions/2026/08/09");
    fs::create_dir_all(&root).unwrap();
    let file = root.join("rollout-synthetic-002.jsonl");
    let data = r#"{"type":"session_meta","payload":{"id":"002","cwd":"/test/orchard"}}
{"type":"event_msg","payload":{"type":"user_message","message":"What is growing?"}}
{"type":"event_msg","payload":{"type":"agent_message","message":"Peaches."}}
"#;
    fs::write(&file, data).unwrap();
    let list = reader.list(ImportSource::Codex, "ORCHARD").unwrap();
    assert_eq!(list.len(), 1);
    assert!(reader
        .list(ImportSource::Codex, "desert")
        .unwrap()
        .is_empty());
    let thread = reader.load(&list[0]).unwrap();
    assert_eq!(thread.candidate.session_id.as_deref(), Some("002"));
    assert_eq!(thread.messages[0].text(), "What is growing?");
    assert_eq!(fs::read_to_string(&file).unwrap(), data);
}

#[test]
fn thread_import_exports_use_the_guarded_batch_reader() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let reader = Reader(ImportRoots::under(dir.path()));
    let data = import::test_support::fixture("chatgpt-conversations.json");
    let path = dir.path().join("conversations.json");
    fs::write(&path, data).unwrap();
    assert!(reader.read(vec![PathBuf::from("relative.json")]).is_err());
    let batch = reader.read(vec![path.clone()]).unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        match batch.poll().unwrap() {
            ImportJobState::Reading { .. } => {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(15));
            }
            ImportJobState::Failed { message } => panic!("{message}"),
            ImportJobState::Ready { batch: ready } => {
                let candidate = ready
                    .candidates
                    .iter()
                    .find(|c| c.title == "Lisbon on a budget")
                    .unwrap();
                let loaded = batch.load(candidate).unwrap();
                assert!(loaded.context.is_some());
                assert_eq!(loaded.candidate.source, ImportSource::ChatGpt);
                assert!(loaded.candidate.session_id.is_none());
                assert!(!loaded.messages.is_empty());
                break;
            }
        }
    }
    drop(batch);
    assert_eq!(fs::read(path).unwrap(), data);
}
