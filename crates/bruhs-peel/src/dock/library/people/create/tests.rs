use super::*;
use serde_json::{json, Value};
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Memory {
    calls: AtomicUsize,
    path: PathBuf,
    expected: PersonProfile,
}

impl PeopleHost for Memory {
    fn change(&self, _: &PersonProfile, _: &PersonChange) -> Result<PersonProfile, &'static str> {
        panic!("not an edit")
    }
    fn create(&self, person: &PersonProfile) -> Result<PersonProfile, &'static str> {
        assert_eq!(person, &self.expected);
        let mut response = person.clone();
        let mut data: Value = serde_json::from_slice(&fs::read(&self.path).unwrap()).unwrap();
        assert_eq!(data["people_cache"]["records"].as_array().unwrap().len(), 1);
        match self.calls.fetch_add(1, Ordering::SeqCst) {
            0 => return Err("no confirmation"),
            1 => response.tracked = false,
            2 => {
                data["people_cache"]["records"][0]["display_name"] = "Changed".into();
                fs::write(&self.path, data.to_string()).unwrap();
            }
            3 => {}
            _ => panic!("extra write"),
        }
        Ok(response)
    }
}

#[test]
fn pending_creates_keep_the_reviewed_identity_through_ambiguous_responses_and_concurrent_changes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fs::write(&path, r#"{"people_cache":{"future":42}}"#).unwrap();
    let mut request = Request {
        profile: Arc::new(PersonProfile::new("Synthetic")),
        retry: false,
        path: path.clone(),
        selection: None,
        rows: 0,
        query: String::new(),
        filter: 0,
    };
    let host = Arc::new(Memory {
        calls: AtomicUsize::new(0),
        path: path.clone(),
        expected: request.profile.as_ref().clone(),
    });
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(request.save(Some(host.clone())).unwrap().1, LOCAL);
    request.retry = true;
    let mut data = read();
    data["people_cache"]["records"][0]["future"] = "private".into();
    data["people_cache"]["pending_creates"] = json!([request.profile.id, "unrelated"]);
    fs::write(&path, data.to_string()).unwrap();
    assert_eq!(request.save(Some(host.clone())).unwrap().1, LOCAL);
    assert_eq!(read(), data);
    assert_eq!(request.save(Some(host.clone())).err(), Some(STALE));
    assert_eq!(
        read()["people_cache"]["records"][0]["display_name"],
        "Changed"
    );
    assert_eq!(request.save(Some(host.clone())).err(), Some(STALE));
    assert_eq!(host.calls.load(Ordering::SeqCst), 3);
    fs::write(&path, data.to_string()).unwrap();
    assert_eq!(request.save(Some(host.clone())).unwrap().1, SAVED);
    data["people_cache"]["pending_creates"] = json!(["unrelated"]);
    assert_eq!(read(), data);
    assert_eq!(request.save(Some(host.clone())).err(), Some(STALE));
    assert_eq!(host.calls.load(Ordering::SeqCst), 4);
}

#[cfg(target_os = "macos")]
#[test]
fn create_completion_does_not_clear_a_new_search_or_reopen_a_closed_directory() {
    use peel::{Input, Session};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fs::write(&path, "{}").unwrap();
    let mut ui = super::super::super::tests::editable(&path);
    let complete = |ui: &mut Session<Sidebar>| {
        let mut jobs = ui.take_requests();
        assert_eq!(jobs.len(), 1);
        assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    };
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(6)));
    complete(&mut ui);
    assert!(ui.input(NAME, Input::Edit("Avery".into())));
    assert!(ui.input(NAME, Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("Another".into())));
    ui.take_focus();
    complete(&mut ui);
    assert_eq!(ui.model().dock.library.people.query, "Another");
    assert_eq!(ui.take_focus(), None);
    assert!(ui.input(NAME, Input::Edit("Bee".into())));
    assert!(ui.input(NAME, Input::Activate));
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    complete(&mut ui);
    assert!(ui.node("draft").is_some());
    assert_eq!(ui.take_focus(), None);
    let data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["people_cache"]["records"].as_array().unwrap().len(), 2);
}
