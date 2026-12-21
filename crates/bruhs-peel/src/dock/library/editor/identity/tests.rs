use super::*;
use bruhs_models::RelationshipProfile;
use peel::{Input, Session};
use serde_json::{json, Value};
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct Host(AtomicUsize);

impl PeopleHost for Host {
    fn change(
        &self,
        before: &PersonProfile,
        change: &PersonChange,
    ) -> Result<PersonProfile, &'static str> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let mut result = before.clone();
        match change {
            PersonChange::Rename(name) => result.display_name = name.clone(),
            PersonChange::Aliases(names) => result.aliases = names.clone(),
            PersonChange::Track(value) => result.tracked = *value,
            PersonChange::Merge(target) => {
                result = target.as_ref().clone();
                result.tracked &= before.tracked;
                result.aliases.push(before.display_name.clone());
                result.aliases.extend(before.aliases.clone());
            }
        }
        result.updated_at = before.updated_at.max(result.updated_at) + 1;
        Ok(result)
    }
}

fn workspace() -> Value {
    let source = PersonProfile {
        id: "duplicate".into(),
        tracked: false,
        aliases: vec!["Ren".into()],
        ..PersonProfile::new("Renee")
    };
    let mut people = vec![source];
    people.extend((0..bruhs_models::PEOPLE_PAGE_SIZE).map(|i| PersonProfile {
        id: format!("sibling-{i}"),
        ..PersonProfile::new("R. James")
    }));
    people.push(PersonProfile {
        id: "survivor".into(),
        aliases: vec!["Zürich".into()],
        ..PersonProfile::new("R. James")
    });
    let mut original = RelationshipProfile::new("duplicate", 1);
    original.company = "Orchard".into();
    let mut target = RelationshipProfile::new("survivor", 2);
    target.email = "r@example.invalid".into();
    let mut doc = KnowledgeDocument::new("Review", "Pending", 1);
    doc.links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Person,
        target_id: "duplicate".into(),
        label: "Renee".into(),
    });
    let mut data = json!({
        "inbox_conversations":[{"id":"import","source":"import","subject":"Plan","created_at_ms":1,"updated_at_ms":1,
            "participants":[{"id":"sender","display_name":"Renee","person_id":"duplicate","future":1}]}],
        "captures":[{"id":"contact","kind":"contact","title":"Renee","body":"Plans","target_id":"duplicate","created_at_ms":1,"updated_at_ms":2}],
        "people_cache":{"records":people},"relationships":[original,target],"knowledge_documents":[doc],"private":{"keep":42}});
    data["relationships"][0]["items"] =
        json!([{"id":"item","kind":"note","text":"Context","created_at_ms":1,"future":true}]);
    data
}

fn wait(ui: &mut Session<Sidebar>) {
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
}

fn open(path: &Path, host: Arc<Host>, writable: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.into());
    model.dock.library.people_host = Some(host);
    model.dock.library.writable = writable;
    let mut ui = Session::new(model, 1100., 760.);
    ui.take_requests();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(6)));
    wait(&mut ui);
    assert!(ui.input("people-search", Input::Edit("Ren".into())));
    let peel::Control::List { rows, .. } = &ui.node("people-list").unwrap().control else {
        panic!()
    };
    let first = rows.items()[0].id;
    assert!(ui.input("people-list", Input::Open(first)));
    ui
}

#[test]
fn people_merge_requires_current_review_then_reopens_the_survivor_beyond_the_first_page() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    fs::write(&path, workspace().to_string()).unwrap();
    let host = Arc::new(Host::default());
    let mut ui = open(&path, host.clone(), true);
    assert!(ui.input("people-merge", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("ZÜR".into())));
    assert!(ui.node("knowledge-save").is_none());
    let library = &ui.model().dock.library;
    let Form::Identity(panel) = &library.editor.as_ref().unwrap().form else {
        panic!()
    };
    assert_eq!(panel.rows.items().len(), 1);
    let key = panel.rows.items()[0].id;
    assert!(ui.input(LIST, Input::Open(key)));
    assert_eq!(ui.take_focus(), Some(CANCEL));
    assert_eq!(host.0.load(Ordering::SeqCst), 0);
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-profile"));
    assert_eq!(
        ui.model().dock.library.people.selected_person().unwrap().id,
        "survivor"
    );
    let data: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["relationships"][0]["email"], "r@example.invalid");
    assert_eq!(data["relationships"][0]["company"], "Orchard");
    assert_eq!(
        data["knowledge_documents"][0]["links"][0]["target_id"],
        "survivor"
    );
    assert_eq!(
        data["people_cache"]["merge_archives"]["duplicate"]["target_id"],
        "survivor"
    );
    assert_eq!(data["private"]["keep"], 42);
    assert_eq!(
        data["inbox_conversations"][0]["participants"][0]["person_id"],
        "survivor"
    );
    assert_eq!(
        data["inbox_conversations"][0]["participants"][0]["future"],
        1
    );
    assert_eq!(data["captures"][0]["target_id"], "survivor");
    assert_eq!(data["relationships"][0]["items"][0]["future"], true);
    assert_eq!(
        data["people_cache"]["merge_archives"]["duplicate"]["links"]["participants"][0]
            ["participant_id"],
        "sender"
    );
    assert_eq!(
        data["people_cache"]["merge_archives"]["duplicate"]["links"]["document_links"][0]["link"]
            ["target_id"],
        "duplicate"
    );
    assert_eq!(host.0.load(Ordering::SeqCst), 1);
}

fn review(ui: &mut Session<Sidebar>) {
    assert!(ui.input("people-merge", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("Zürich".into())));
    let peel::Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    assert!(ui.input(LIST, Input::Open(rows.items()[0].id)));
    assert!(ui.node("people-review").is_some());
}

#[test]
fn stale_merge_review_and_changed_relationship_cannot_start_a_server_write() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    fs::write(&path, workspace().to_string()).unwrap();
    let host = Arc::new(Host::default());
    let mut ui = open(&path, host.clone(), true);
    review(&mut ui);
    let library = &ui.model().dock.library;
    let Form::Identity(panel) = &library.editor.as_ref().unwrap().form else {
        panic!()
    };
    let stale = command(Command::SaveIdentity(panel.id, panel.generation));
    assert!(ui.input("people-change-selection", Input::Activate));
    ui.dispatch(stale.clone());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input(CANCEL, Input::Activate));
    assert_eq!(ui.take_focus(), Some("people-profile"));
    review(&mut ui);
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    let mut changed = workspace();
    changed["relationships"][0]["company"] = json!("Changed elsewhere");
    let bytes = changed.to_string();
    fs::write(&path, &bytes).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    assert!(ui.node("people-review").is_some());
    assert_eq!(host.0.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read_to_string(path).unwrap(), bytes);
}

#[test]
fn read_only_and_pending_people_cannot_use_the_owner_actions() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    let host = Arc::new(Host::default());
    for pending in [true, false] {
        let mut data = workspace();
        if pending {
            data["people_cache"]["pending_creates"] = json!(["duplicate"]);
        }
        fs::write(&path, data.to_string()).unwrap();
        let mut ui = open(&path, host.clone(), pending);
        assert!(ui.node("people-merge").is_none());
        assert!(ui.node("people-identity").is_none());
        let key = ui.model().dock.library.people.selected_key().unwrap();
        ui.dispatch(command(Command::ShowIdentity(key, true)));
        assert!(!ui.model().dock.library.editing());
        assert!(ui.take_requests().is_empty());
    }
    assert_eq!(host.0.load(Ordering::SeqCst), 0);
}

#[test]
fn people_identity_rename_keeps_drafts_and_alias_tracking_require_separate_confirmation() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    fs::write(&path, workspace().to_string()).unwrap();
    let host = Arc::new(Host::default());
    let mut ui = open(&path, host.clone(), true);
    assert!(ui.input("people-identity", Input::Activate));
    assert!(ui.input(NAME, Input::Edit(" Renée James ".into())));
    assert!(ui.input(CANCEL, Input::Activate));
    assert!(ui.input("knowledge-resume", Input::Activate));
    assert_eq!(ui.take_focus(), Some(NAME));
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    let person = ui.model().dock.library.people.selected_person().unwrap();
    assert_eq!(person.id, "duplicate");
    assert_eq!(person.display_name, "Renée James");
    assert!(ui.input("people-identity", Input::Activate));
    assert!(ui.input(ALIAS, Input::Edit("ZÜRICH".into())));
    assert!(ui.node("people-problem").is_some());
    assert!(ui.node("knowledge-save").is_none());
    assert!(ui.input(ALIAS, Input::Edit(" Orchard ".into())));
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    assert!(ui.input("people-identity", Input::Activate));
    assert!(ui.input("people-aliases", Input::Open(2)));
    assert!(ui.node("people-review").is_some());
    assert_eq!(host.0.load(Ordering::SeqCst), 2);
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    assert!(ui.input("people-identity", Input::Activate));
    assert!(ui.input("people-track", Input::Activate));
    assert!(ui.node("people-review").is_some());
    assert_eq!(host.0.load(Ordering::SeqCst), 3);
    assert!(ui.input("knowledge-save", Input::Activate));
    wait(&mut ui);
    let person = ui.model().dock.library.people.selected_person().unwrap();
    assert!(person.tracked);
    assert_eq!(person.aliases, ["Ren"]);
    assert_eq!(host.0.load(Ordering::SeqCst), 4);
}

#[test]
fn people_follow_ups_and_related_records_route_by_contact_id_and_return_to_that_profile() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    let mut data = workspace();
    let mut meeting = bruhs_models::Meeting::new("Garden review", 1234.);
    let mut speaker = bruhs_models::Speaker::new("Renee");
    speaker.person_id = Some("retired".into());
    meeting.speakers.push(speaker);
    let mut unrelated = bruhs_models::Meeting::new("Different namesake", 1235.);
    unrelated.speakers.push(bruhs_models::Speaker::new("Renee"));
    data["meeting_cache"] =
        json!({"records":{(meeting.id.clone()):meeting,(unrelated.id.clone()):unrelated}});
    data["people_cache"]["merge_archives"] =
        json!({"retired":{"target_id":"duplicate","source_was_pending":false}});
    data["relationships"][0]["items"][0]["kind"] = json!("reminder");
    data["relationships"][0]["items"][0]["due_at_ms"] = json!(5);
    data["inbox_conversations"][0]["messages"] = json!([bruhs_models::InboxMessage::incoming(
        "Renee",
        "Check the garden",
        10
    )]);
    let mut another = data["inbox_conversations"][0].clone();
    another["id"] = json!("unrelated");
    another["subject"] = json!("Private namesake reply");
    another["participants"][0]["person_id"] = json!("survivor");
    data["inbox_conversations"]
        .as_array_mut()
        .unwrap()
        .push(another);
    fs::write(&path, data.to_string()).unwrap();
    let mut ui = open(&path, Arc::new(Host::default()), true);
    for destination in [0, 1] {
        let peel::Control::Document { text, .. } = &ui.node("people-profile").unwrap().control
        else {
            panic!()
        };
        assert!(text
            .text()
            .contains("Suggested follow ups\n• Context\n• Reply to Plan"));
        assert!(!text.text().contains("Private namesake"));
        assert!(ui.input("people-related", Input::Activate));
        wait(&mut ui);
        assert_eq!(ui.take_focus(), Some("people-related-list"));
        let peel::Control::List { rows, .. } = &ui.node("people-related-list").unwrap().control
        else {
            panic!()
        };
        assert_eq!(rows.items().len(), 2);
        let key = rows.items()[destination].id;
        assert!(ui.input("people-related-list", Input::Open(key)));
        wait(&mut ui);
        if destination == 0 {
            let peel::Control::Document { text, .. } = &ui.node("meeting-summary").unwrap().control
            else {
                panic!()
            };
            assert!(text.text().contains("Garden review"));
            assert!(ui.input("meeting-summary-close", Input::Activate));
        } else {
            let peel::Control::Document { text, .. } =
                &ui.node("local-transcript").unwrap().control
            else {
                panic!()
            };
            assert!(text.text().contains("Check the garden"));
        }
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(6)));
        wait(&mut ui);
        assert_eq!(ui.take_focus(), Some("people-profile"));
        assert_eq!(
            ui.model().dock.library.people.selected_person().unwrap().id,
            "duplicate"
        );
    }
}

#[test]
fn people_cyclic_and_duplicate_redirects_never_resolve_to_a_namesake() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let path = temp.path().join("workspace.json");
    fs::write(&path,r#"{"people_cache":{"merge_archives":{"old":{"target_id":"other"},"old":{"target_id":"current"}}}}"#).unwrap();
    assert!(load::read(&path, Page::People).is_err());
    let metadata = people::Metadata {
        redirects: [
            ("retired".into(), "old".into()),
            ("old".into(), "retired".into()),
        ]
        .into_iter()
        .collect(),
        ..Default::default()
    };
    assert!(metadata.resolve("retired").is_none());
}
