use super::*;
use bruhs_models::{InboxMessage, InboxParticipant};
use peel::{Control, Input, Session, Shortcut};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn row(id: &str) -> Conversation {
    let mut row = Conversation::new(
        InboxSource::Email,
        "Field notes",
        vec![InboxParticipant {
            id: "a".into(),
            display_name: "Ada".into(),
            address: "ada@example.test".into(),
            person_id: None,
        }],
        1,
    );
    row.id = id.to_owned();
    row.receive(InboxMessage::incoming("Ada", "Inspect the orchard", 2));
    row.mark_read(true);
    row
}

fn sidebar(path: &Path, writable: bool) -> Sidebar {
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.to_owned());
    app.dock.library.writable = writable;
    app
}

fn open(path: &Path, writable: bool) -> Session<Sidebar> {
    let mut ui = Session::new(sidebar(path, writable), 1160., 750.);
    ui.take_requests();
    launch(&mut ui);
    ui
}

fn launch(ui: &mut Session<Sidebar>) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(9)));
    assert!(ui.node("local-loading").is_some());
    settle(ui);
}

fn settle(ui: &mut Session<Sidebar>) {
    for _ in 0..6 {
        let mut ran = false;
        for job in ui.take_requests() {
            if job.delay().is_none() {
                if let Some(work) = job.run() {
                    ui.complete(work);
                    ran = true;
                }
            }
        }
        if !ran {
            return;
        }
    }
    panic!("local Inbox did not settle");
}

fn local(ui: &Session<Sidebar>) -> &Local {
    ui.model().dock.inbox.local.as_ref().unwrap()
}

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn select(ui: &mut Session<Sidebar>, index: usize) {
    let id = local(ui).rows.items()[index].id;
    assert!(ui.input(LIST, Input::Open(id)));
    settle(ui);
}

fn activate(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "missing {key}");
    settle(ui);
}

#[test]
fn local_inbox_import_validates_sources_and_links_only_an_unambiguous_person() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let ada = PersonProfile::new("Ada");
    let sam = PersonProfile::new("Sam");
    fs::write(
        &path,
        json!({"threads":[],"people_cache":{"records":[ada,sam,PersonProfile::new("Sam")]}})
            .to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    assert!(ui.node("local-empty").is_some());
    activate(&mut ui, "local-import");
    activate(&mut ui, "local-import-save");
    assert_eq!(ui.take_focus(), Some("local-from"));
    assert!(ui.node("local-error").is_some());
    assert!(ui.input("local-from", Input::Edit(" ADA  ".into())));
    activate(&mut ui, "local-import-save");
    assert_eq!(ui.take_focus(), Some("local-body"));
    assert!(ui.input("local-address", Input::Edit("ignored@example.test".into())));
    activate(&mut ui, "local-slack");
    assert!(ui.node("local-address").is_none());
    assert!(ui.input(
        "local-body",
        Input::Edit("  Inspect the orchard\nPlease  ".into())
    ));
    activate(&mut ui, "local-import-save");
    let disk = read(&path);
    let record = &disk["inbox_conversations"][0];
    assert_eq!(record["source"], "slack");
    assert_eq!(record["participants"][0]["address"], "");
    assert_eq!(record["participants"][0]["person_id"], ada.id);
    assert_eq!(record["messages"][0]["body"], "Inspect the orchard\nPlease");
    assert_eq!(record["unread"], false);
    activate(&mut ui, BACK);
    activate(&mut ui, "local-import");
    assert!(ui.input("local-from", Input::Edit("Sam".into())));
    assert!(ui.input("local-address", Input::Edit("  s@example.test ".into())));
    assert!(ui.input("local-body", Input::Edit("Hello".into())));
    activate(&mut ui, "local-import-save");
    let disk = read(&path);
    let person = &disk["inbox_conversations"][0]["participants"][0];
    assert_eq!(person["address"], "s@example.test");
    assert!(person["person_id"].is_null());
    activate(&mut ui, "local-person");
    assert!(ui.input("local-people", Input::Open(1)));
    settle(&mut ui);
    assert_eq!(
        local(&ui).current().unwrap().linked_person_id(),
        Some(ada.id.as_str())
    );
    activate(&mut ui, "local-person");
    assert!(ui.input("local-people", Input::Open(0)));
    settle(&mut ui);
    assert!(local(&ui).current().unwrap().linked_person_id().is_none());
}

#[test]
fn local_inbox_conversation_uses_the_saved_id_from_search_then_logs_without_provider_access() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut record = row("second");
    record.upsert_draft("Unique pear orchard", 10);
    record.set_archived(true);
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("first"),record]}).to_string(),
    )
    .unwrap();
    let mut app = sidebar(&path, true);
    app.dock.inbox.service = Some(InboxService::new(|_| async {
        panic!("local Inbox contacted a provider")
    }));
    let mut ui = Session::new(app, 1160., 750.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Keep this".into())));
    assert!(ui.shortcut(Shortcut::character('f', true, false), Some("draft")));
    assert!(ui.input("search-query", Input::Edit("pear".into())));
    settle(&mut ui);
    activate(&mut ui, "search-query");
    assert_eq!(ui.take_focus(), Some(REPLY));
    assert_eq!(local(&ui).selected.as_deref(), Some("second"));
    assert_eq!(local(&ui).reply, "Unique pear orchard");
    let shortcut = Shortcut {
        key: peel::ShortcutKey::Enter,
        primary: true,
        shift: false,
        alt: false,
    };
    assert!(ui.shortcut(shortcut, Some(REPLY)));
    settle(&mut ui);
    ui.poll_local(|| {});
    let disk = read(&path);
    let logged = &disk["inbox_conversations"][1]["messages"][1];
    assert_eq!(logged["send_state"], "sent");
    assert!(logged["external_id"].is_null());
    assert_eq!(
        disk["inbox_conversations"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(local(&ui).reply.is_empty());
    let Control::Document { text, .. } = &ui.node("local-transcript").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Logged here, not sent"));
    activate(&mut ui, "local-ask");
    let thread = &ui.model().threads[&ui.model().current];
    assert!(thread.draft.starts_with("Keep this"));
    assert!(thread.draft.contains("Inspect the orchard"));
}

#[test]
fn local_inbox_reader_maintains_controls_triage_and_delete_confirmation_across_resize() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut item = row("one");
    item.mark_read(false);
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[item]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    ui.resize(390., 690.);
    select(&mut ui, 0);
    assert_eq!(read(&path)["inbox_conversations"][0]["unread"], false);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-important");
    assert_eq!(
        read(&path)["inbox_conversations"][0]["labels"],
        json!(["important"])
    );
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-read");
    assert_eq!(read(&path)["inbox_conversations"][0]["unread"], true);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-snooze");
    activate(&mut ui, BACK);
    assert!(ui.node("local-empty").is_some());
    activate(&mut ui, "local-snoozed");
    select(&mut ui, 0);
    activate(&mut ui, "local-archive");
    activate(&mut ui, BACK);
    activate(&mut ui, "local-archived");
    select(&mut ui, 0);
    ui.resize(1100., 740.);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    assert_eq!(ui.take_focus(), Some("local-keep"));
    activate(&mut ui, "local-keep");
    assert_eq!(
        read(&path)["inbox_conversations"].as_array().unwrap().len(),
        1
    );
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    activate(&mut ui, "local-confirm");
    assert_eq!(read(&path)["inbox_conversations"], json!([]));
    assert!(ui.node("local-empty").is_some());
}

#[test]
fn local_inbox_saves_only_the_open_reply_on_back_switch_or_quit_preserving_future_fields() {
    for exit in [BACK, "local-chat", "quit"] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("desktop.json");
        let mut record = row("first");
        record.upsert_draft("Initial", 3);
        let mut workspace =
            json!({"threads":[],"future":"DECIMAL","inbox_conversations":[record,row("second")]});
        workspace["inbox_conversations"][0]["messages"][1]["future"] = json!({"untouched":true});
        fs::write(
            &path,
            workspace
                .to_string()
                .replace("\"DECIMAL\"", "1.005000000000000000000002"),
        )
        .unwrap();
        let mut ui = open(&path, true);
        select(&mut ui, 0);
        assert!(ui.input(REPLY, Input::Edit("A revised reply 🍊".into())));
        if exit != "quit" {
            activate(&mut ui, exit);
        }
        drop(ui);
        let updated = read(&path);
        let draft = &updated["inbox_conversations"][0]["messages"][1];
        assert_eq!(draft["future"]["untouched"], true);
        assert_eq!(draft["send_state"], "draft");
        assert_eq!(draft["body"], "A revised reply 🍊");
        assert_eq!(
            updated["inbox_conversations"][1],
            workspace["inbox_conversations"][1]
        );
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("1.005000000000000000000002"));
    }
}

#[test]
fn local_inbox_rejects_stale_and_malformed_records_and_never_modifies_read_only_data() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let first = row("one");
    let before = json!({"threads":[],"inbox_conversations":[first]}).to_string();
    fs::write(&path, &before).unwrap();
    let mut ui = open(&path, false);
    assert!(ui.node("local-import").is_none());
    select(&mut ui, 0);
    assert!(ui.node(REPLY).is_none());
    let mut writer = open(&path, true);
    select(&mut writer, 0);
    activate(&mut writer, "local-more");
    for key in ["local-delete", "local-confirm"] {
        let Control::Button { action, .. } = &writer.node(key).unwrap().control else {
            panic!("missing writable conversation action");
        };
        ui.dispatch(action.clone());
        if key == "local-delete" {
            activate(&mut writer, key);
        }
    }
    drop(writer);
    drop(ui);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Unpublished".into())));
    let mut other = first.clone();
    other.upsert_draft("Concurrent edit", 30);
    let changed = json!({"threads":[],"inbox_conversations":[other]}).to_string();
    fs::write(&path, &changed).unwrap();
    activate(&mut ui, "local-save");
    assert!(ui.node("local-error").is_some());
    assert_eq!(local(&ui).reply, "Unpublished");
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    activate(&mut ui, "local-discard");
    assert_eq!(local(&ui).reply, "Concurrent edit");
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    drop(ui);
    let duplicate = json!({"threads":[],"inbox_conversations":[first,first]}).to_string();
    fs::write(&path, &duplicate).unwrap();
    let mut ui = open(&path, true);
    assert!(ui.node("local-failed").is_some());
    assert_eq!(fs::read_to_string(&path).unwrap(), duplicate);
    fs::write(&path, b"{}").unwrap();
    activate(&mut ui, "local-refresh");
    assert!(ui.node("local-empty").is_some());
}

#[test]
fn local_inbox_full_text_account_filter_and_pagination_keep_ids_stable() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut items = (0..=INBOX_PAGE_SIZE)
        .map(|i| row(&format!("{i:03}")))
        .collect::<Vec<_>>();
    let last = items.last_mut().unwrap();
    last.account_label = "Zed".into();
    last.messages[0].body = format!("{}needle", "a".repeat(260));
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":items}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    let stale = local(&ui).rows.items()[0].id;
    activate(&mut ui, "local-next");
    assert_eq!(local(&ui).ids, ["100"]);
    ui.dispatch(command(Command::Open(stale)));
    assert!(local(&ui).selected.is_none());
    activate(&mut ui, "local-prev");
    assert!(ui.input(QUERY, Input::Edit("needle".into())));
    assert_eq!(local(&ui).ids, ["100"]);
    let key = local(&ui).account_rows.items()[1].id;
    assert!(ui.input("local-accounts", Input::Open(key)));
    assert!(ui.node("local-empty").is_some());
}

#[test]
fn local_inbox_switches_readers_by_id_after_saving_the_previous_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut second = row("two");
    second.upsert_draft("Other reply", 1);
    second.mark_read(false);
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one"),second]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert_eq!(local(&ui).selected.as_deref(), Some("one"));
    assert!(ui.input(REPLY, Input::Edit("First reply".into())));
    let key = local(&ui).rows.items()[1].id;
    assert!(ui.input("local-neighbours", Input::Open(key)));
    settle(&mut ui);
    assert_eq!(local(&ui).selected.as_deref(), Some("two"));
    assert_eq!(local(&ui).reply, "Other reply");
    let disk = read(&path);
    assert_eq!(
        disk["inbox_conversations"][0]["messages"][1]["body"],
        "First reply"
    );
    assert_eq!(disk["inbox_conversations"][1]["unread"], false);
}

#[test]
fn local_inbox_opens_connected_email_only_on_explicit_request_and_returns_to_local() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut app = sidebar(&path, true);
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let requests = calls.clone();
    app.dock.inbox.service = Some(InboxService::new(move |request| {
        assert_eq!(request, InboxRequest::Mailboxes);
        requests.set(requests.get() + 1);
        async { InboxData::default() }
    }));
    let mut ui = Session::new(app, 1160., 750.);
    ui.take_requests();
    launch(&mut ui);
    assert_eq!(calls.get(), 0);
    assert!(ui.input("local-connected", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(calls.get(), 1);
    activate(&mut ui, "mail-local");
    assert!(ui.node("local-empty").is_some());
    assert_eq!(calls.get(), 1);
}

#[test]
fn dispatch_inbox_and_knowledge_respect_availability_and_keep_the_chat_draft() {
    let inbox = Shortcut::character('i', true, false);
    let knowledge = Shortcut::character('k', true, false);
    let mut offline = Session::new(Sidebar::fixture(), 1160., 750.);
    assert!(!offline.shortcut(inbox, Some("threads")));
    assert!(!offline.shortcut(knowledge, Some("threads")));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[],"inbox_conversations":[]}"#).unwrap();
    let mut ui = Session::new(sidebar(&path, false), 1160., 750.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Unsent".into())));
    assert!(
        ui.shortcut(inbox, Some("threads")),
        "Inbox shortcut did not reach the saved conversations"
    );
    settle(&mut ui);
    assert!(ui.model().dock.inbox.local.is_some());
    assert!(
        ui.shortcut(knowledge, None),
        "Knowledge shortcut did not open from Inbox"
    );
    settle(&mut ui);
    assert!(ui.node("knowledge-search").is_some());
    assert!(ui.shortcut(
        Shortcut::character('[', false, false),
        Some("knowledge-search")
    ));
    settle(&mut ui);
    assert!(ui.model().dock.inbox.local.is_some());
    assert!(ui.shortcut(Shortcut::character('[', false, false), None));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "Unsent");
}

#[test]
fn local_inbox_opens_the_linked_profile_and_returns_to_the_saved_reply() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = PersonProfile {
        aliases: vec!["orchard team".into()],
        ..PersonProfile::new("Ada")
    };
    let mut conversation = row("source");
    conversation.link_person(Some(person.id.clone()));
    fs::write(&path,json!({"threads":[],"people_cache":{"records":[PersonProfile::new("Ada"),person]},"inbox_conversations":[conversation],"future":{"keep":true}}).to_string()).unwrap();
    let mut ui = open(&path, true);
    assert!(ui.input(QUERY, Input::Edit("orchard".into())));
    select(&mut ui, 0);
    let button = "local-open-person";
    assert!(
        ui.node(button).is_some(),
        "The linked conversation omitted Open in People"
    );
    assert!(ui.input(REPLY, Input::Edit("Plan tomorrow".into())));
    activate(&mut ui, button);
    assert_eq!(ui.take_focus(), Some("people-profile"));
    let Control::Document { text, .. } = &ui.node("people-profile").unwrap().control else {
        panic!("Expected profile document")
    };
    assert!(text.text().contains("orchard team"));
    let disk = read(&path);
    assert_eq!(disk["future"]["keep"], true);
    assert_eq!(
        disk["inbox_conversations"][0]["messages"][1]["send_state"],
        "draft"
    );
    assert_eq!(
        disk["inbox_conversations"][0]["messages"][1]["body"],
        "Plan tomorrow"
    );
    activate(&mut ui, "people-return-inbox");
    assert_eq!(local(&ui).selected.as_deref(), Some("source"));
    assert_eq!(local(&ui).query, "orchard");
    assert_eq!(local(&ui).reply, "Plan tomorrow");
    assert_eq!(ui.take_focus(), Some(button));
    assert_eq!(read(&path), disk);
}

#[test]
fn local_inbox_refuses_a_changed_link_before_opening_a_read_only_profile() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = PersonProfile::new("Ada");
    let mut conversation = row("source");
    conversation.link_person(Some(person.id.clone()));
    let mut disk = json!({"threads":[],"people_cache":{"records":[person]},"inbox_conversations":[conversation]});
    fs::write(&path, disk.to_string()).unwrap();
    let mut ui = open(&path, false);
    select(&mut ui, 0);
    let button = "local-open-person";
    assert!(
        ui.node(button).is_some(),
        "Read-only conversations hid their linked person"
    );
    assert!(ui.node("local-person").is_none());
    disk["inbox_conversations"][0]["participants"][0]["person_id"] = Value::Null;
    fs::write(&path, disk.to_string()).unwrap();
    activate(&mut ui, button);
    assert!(ui.node("people-profile").is_none());
    assert!(ui.node("local-error").is_some());
    assert_eq!(read(&path), disk);
}

#[test]
fn local_inbox_read_only_profile_never_reopens_a_replaced_conversation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = PersonProfile::new("Ada");
    let mut conversation = row("source");
    conversation.link_person(Some(person.id.clone()));
    let mut disk = json!({"threads":[],"people_cache":{"records":[person]},"inbox_conversations":[conversation]});
    fs::write(&path, disk.to_string()).unwrap();
    let mut ui = open(&path, false);
    select(&mut ui, 0);
    activate(&mut ui, "local-open-person");
    assert_eq!(ui.take_focus(), Some("people-profile"));
    assert_eq!(read(&path), disk);
    disk["inbox_conversations"][0]["subject"] = json!("Replacement");
    fs::write(&path, disk.to_string()).unwrap();
    activate(&mut ui, "people-return-inbox");
    assert!(ui.node("local-transcript").is_none());
    assert!(ui.node("local-error").is_some());
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert_eq!(read(&path), disk);
}

#[test]
fn local_inbox_person_lookup_keeps_the_reply_if_the_conversation_changed() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = PersonProfile::new("Ada");
    let mut conversation = row("source");
    conversation.link_person(Some(person.id.clone()));
    let mut disk = json!({"threads":[],"people_cache":{"records":[person]},"inbox_conversations":[conversation]});
    fs::write(&path, disk.to_string()).unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Keep my words".into())));
    disk["inbox_conversations"][0]["subject"] = json!("Another writer");
    fs::write(&path, disk.to_string()).unwrap();
    activate(&mut ui, "local-open-person");
    assert!(ui.node("people-profile").is_none());
    assert!(ui.node("local-error").is_some());
    assert_eq!(ui.take_focus(), Some(REPLY));
    assert_eq!(local(&ui).reply, "Keep my words");
    assert_eq!(read(&path), disk);
}

#[test]
fn local_inbox_split_filters_leave_the_reader_and_unsaved_reply_intact() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut second = row("two");
    second.account_label = "Zed".into();
    second.subject = "Raspberry".into();
    second.mark_read(false);
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one"),second]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert_eq!(local(&ui).selected.as_deref(), Some("one"));
    assert!(ui.input(REPLY, Input::Edit("First draft".into())));
    assert!(
        ui.node(QUERY).is_some(),
        "Opening a local conversation hid search"
    );
    assert!(ui
        .node("local-participants")
        .unwrap()
        .control
        .name()
        .contains("ada@example.test"));
    assert_eq!(
        local(&ui).account_rows.items()[1].trailing.as_deref(),
        Some("1")
    );
    let stale = local(&ui).rows.items()[1].id;
    assert!(ui.input(QUERY, Input::Edit("raspberry".into())));
    assert_eq!(local(&ui).ids, ["two"]);
    activate(&mut ui, "local-unread");
    let first = local(&ui).account_rows.items()[1].id;
    assert!(ui.input("local-accounts", Input::Open(first)));
    assert!(ui.node("local-empty").is_some());
    ui.dispatch(command(Command::Open(stale)));
    assert_eq!(local(&ui).selected.as_deref(), Some("one"));
    assert_eq!(local(&ui).reply, "First draft");
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let all = local(&ui).account_rows.items()[0].id;
    assert!(ui.input("local-accounts", Input::Open(all)));
    let next = local(&ui).rows.items()[0].id;
    assert!(ui.input("local-neighbours", Input::Open(next)));
    settle(&mut ui);
    assert_eq!(local(&ui).selected.as_deref(), Some("two"));
    assert!(local(&ui).ids.is_empty());
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "First draft"
    );
    activate(&mut ui, BACK);
    assert_eq!(local(&ui).query, "raspberry");
    assert_eq!(ui.take_focus(), Some(QUERY));
}

#[test]
fn local_inbox_split_paging_keeps_read_only_conversation_across_resizes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let items = (0..=INBOX_PAGE_SIZE)
        .map(|i| row(&format!("{i:03}")))
        .collect::<Vec<_>>();
    let bytes = json!({"threads":[],"inbox_conversations":items}).to_string();
    fs::write(&path, &bytes).unwrap();
    let mut ui = open(&path, false);
    select(&mut ui, 0);
    assert!(
        ui.node("local-next").is_some(),
        "A read-only conversation hid pagination"
    );
    activate(&mut ui, "local-next");
    assert_eq!(local(&ui).ids, ["100"]);
    assert_eq!(ui.take_focus(), Some("local-neighbours"));
    assert_eq!(local(&ui).selected.as_deref(), Some("000"));
    ui.resize(390., 690.);
    assert!(ui.node(QUERY).is_none());
    assert!(ui.node("local-transcript").is_some());
    ui.resize(1280., 900.);
    assert!(ui.node("local-prev").is_some());
    activate(&mut ui, "local-prev");
    assert_eq!(local(&ui).page, 0);
    assert!(ui.node("local-import").is_none());
    assert!(ui.node(REPLY).is_none());
    activate(&mut ui, "local-all");
    assert_eq!(local(&ui).filter, InboxFilter::All);
    assert_eq!(fs::read_to_string(path).unwrap(), bytes);
}

#[test]
fn local_inbox_split_destinations_wait_for_a_checked_draft_save() {
    for destination in ["local-import", "local-connected"] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("desktop.json");
        let mut first = row("one");
        fs::write(
            &path,
            json!({"threads":[],"inbox_conversations":[first]}).to_string(),
        )
        .unwrap();
        let mut app = sidebar(&path, true);
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let requests = calls.clone();
        app.dock.inbox.service = Some(InboxService::new(move |request| {
            assert_eq!(request, InboxRequest::Mailboxes);
            requests.set(requests.get() + 1);
            async { InboxData::default() }
        }));
        let mut ui = Session::new(app, 1160., 750.);
        ui.take_requests();
        launch(&mut ui);
        select(&mut ui, 0);
        assert!(
            ui.node(destination).is_some(),
            "The split reader hid a destination"
        );
        assert!(ui.input(REPLY, Input::Edit("Unpublished".into())));
        first.upsert_draft("Concurrent edit", 30);
        let changed = json!({"threads":[],"inbox_conversations":[first]}).to_string();
        fs::write(&path, &changed).unwrap();
        activate(&mut ui, destination);
        ui.poll_local(|| {});
        assert_eq!(calls.get(), 0);
        assert!(ui.node("local-error").is_some());
        assert_eq!(local(&ui).reply, "Unpublished");
        assert_eq!(fs::read_to_string(&path).unwrap(), changed);
        activate(&mut ui, "local-discard");
        assert!(ui.input(REPLY, Input::Edit("Keep locally".into())));
        activate(&mut ui, destination);
        ui.poll_local(|| {});
        assert_eq!(
            read(&path)["inbox_conversations"][0]["messages"][1]["body"],
            "Keep locally"
        );
        if destination == "local-import" {
            assert_eq!(calls.get(), 0);
            assert!(ui.node("local-from").is_some());
            assert_eq!(ui.take_focus(), Some("local-from"));
        } else {
            assert_eq!(calls.get(), 1);
            assert!(ui.node("mail-local").is_some());
        }
    }
}

#[test]
fn local_inbox_empty_actions_restore_search_and_respect_workspace_access() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(&path, b"{}").unwrap();
    let ui = open(&path, false);
    assert!(ui.node("local-empty-import").is_none());
    drop(ui);
    let mut ui = open(&path, true);
    assert!(
        ui.node("local-empty-import").is_some(),
        "An empty Inbox omitted the import action"
    );
    activate(&mut ui, "local-empty-import");
    assert_eq!(ui.take_focus(), Some("local-from"));
    drop(ui);
    let bytes = json!({"threads":[],"inbox_conversations":[row("one")]}).to_string();
    fs::write(&path, &bytes).unwrap();
    let mut ui = open(&path, false);
    activate(&mut ui, "local-unread");
    assert!(ui.input(QUERY, Input::Edit("missing".into())));
    assert!(ui.node("local-empty-all").is_none());
    activate(&mut ui, "local-empty-clear");
    assert_eq!(ui.take_focus(), Some(QUERY));
    assert_eq!(local(&ui).query, "");
    assert_eq!(local(&ui).filter, InboxFilter::Unread);
    activate(&mut ui, "local-empty-all");
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(local(&ui).ids, ["one"]);
    assert_eq!(local(&ui).filter, InboxFilter::All);
    assert_eq!(fs::read_to_string(&path).unwrap(), bytes);
}

#[test]
fn local_inbox_short_reader_scrolls_without_compressing_reply_or_losing_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = Session::with_scroll_areas(sidebar(&path, true), 1160., 750.);
    ui.take_requests();
    launch(&mut ui);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Water tomorrow".into())));
    for (width, height) in [(440., 360.), (1160., 380.)] {
        ui.resize(width, height);
        let editor = ui.node(REPLY).unwrap();
        assert!(
            editor.scroll.is_some(),
            "A short window left the reply outside a scroll area"
        );
        assert!(editor.bounds.height >= 76.);
        assert!(ui.node("local-transcript").unwrap().bounds.height >= 120.);
        assert_eq!(ui.node("local-log").unwrap().scroll, editor.scroll);
        let area = ui
            .scroll_areas()
            .iter()
            .find(|area| Some(area.key) == editor.scroll)
            .unwrap();
        assert!(area.content_height > area.viewport.height);
        assert_eq!(area.label, "Conversation");
    }
    ui.resize(1280., 900.);
    assert!(ui.node(REPLY).unwrap().scroll.is_none());
    assert_eq!(local(&ui).reply, "Water tomorrow");
    activate(&mut ui, BACK);
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "Water tomorrow"
    );
}

#[test]
fn local_inbox_message_directions_share_one_selectable_document_across_resizes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut item = row("one");
    item.upsert_draft("Arrive at noon 🍐", 3);
    assert!(item.send_draft(4));
    item.upsert_draft("Unpublished", 5);
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[item]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    let mut original = None;
    for width in [1160., 1280., 570.] {
        ui.resize(width, 750.);
        let Control::Document { text, .. } = &ui.node("local-transcript").unwrap().control else {
            panic!("Missing conversation transcript")
        };
        let shown = text.text();
        assert!(!shown.contains("Unpublished"));
        assert!(shown.contains("Logged here, not sent"));
        let style = |value: &str| {
            let at = shown.find(value).unwrap();
            let layout = text
                .runs()
                .into_iter()
                .find(|run| run.bytes.contains(&at))
                .and_then(|run| run.paragraph)
                .expect("Local messages lost their directional bubbles");
            assert!(matches!(
                layout.decoration,
                Some(peel::TextDecoration::Background { .. })
            ));
            layout
        };
        let received = style("Inspect the orchard");
        let sent = style("Arrive at noon 🍐");
        assert!(received.end_inset > received.inset);
        assert!(sent.inset > sent.end_inset);
        let first = original.get_or_insert_with(|| text.clone());
        assert_eq!(shown, first.text());
        assert!(text.same_document(first));
    }
}

#[test]
fn local_inbox_reader_exposes_important_and_snoozed_state_after_menu_actions() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-important");
    assert!(
        ui.node("local-message-state").is_some(),
        "The reader omitted its saved triage state"
    );
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-snooze");
    let state = ui.node("local-message-state").unwrap().control.name();
    assert!(state.contains("Important") && state.contains("Snoozed"));
    assert!(ui.node("local-empty").is_some());
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-snooze");
    assert_eq!(
        ui.node("local-message-state").unwrap().control.name(),
        "Important"
    );
}

#[test]
fn local_inbox_blur_saves_a_draft_without_stealing_search_focus_or_replacing_later_typing() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    ui.take_focus();
    assert!(ui.input(REPLY, Input::Edit("First 🍐".into())));
    assert!(
        ui.input(REPLY, Input::Blur),
        "Leaving the editor did not request a local draft save"
    );
    ui.set_focus(Some(QUERY));
    assert!(ui.input(QUERY, Input::Edit("orchard".into())));
    assert!(ui.input(REPLY, Input::Edit("Second".into())));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), None);
    assert_eq!(local(&ui).query, "orchard");
    assert_eq!(local(&ui).reply, "Second");
    let disk = read(&path);
    let saved = &disk["inbox_conversations"][0]["messages"][1];
    assert_eq!(saved["body"], "First 🍐");
    assert_eq!(saved["send_state"], "draft");
    assert!(ui.input(REPLY, Input::Blur));
    assert!(ui.input(REPLY, Input::Edit("Third".into())));
    assert!(ui.input(REPLY, Input::Blur));
    assert!(ui.input(REPLY, Input::Edit("Fourth".into())));
    settle(&mut ui);
    assert_eq!(local(&ui).reply, "Fourth");
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "Third"
    );
    assert!(ui.input(REPLY, Input::Blur));
    drop(ui);
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "Fourth"
    );
}

#[test]
fn local_inbox_blur_preserves_an_immediate_thread_switch_and_logs_only_after_explicit_action() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one"),row("two")]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("One".into())));
    assert!(
        ui.input(REPLY, Input::Blur),
        "Reply focus loss was ignored before a switch"
    );
    let key = local(&ui).rows.items()[1].id;
    assert!(ui.input("local-neighbours", Input::Open(key)));
    settle(&mut ui);
    assert_eq!(local(&ui).selected.as_deref(), Some("two"));
    assert_eq!(local(&ui).reply, "");
    assert!(ui.input(REPLY, Input::Edit("Two".into())));
    assert!(ui.input(REPLY, Input::Blur));
    activate(&mut ui, "local-log");
    let data = read(&path);
    let first = &data["inbox_conversations"][0]["messages"][1];
    assert_eq!(first["send_state"], "draft");
    assert_eq!(first["body"], "One");
    let messages = data["inbox_conversations"][1]["messages"]
        .as_array()
        .unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["send_state"], "sent");
    assert_eq!(messages[1]["body"], "Two");
    assert!(messages[1]["external_id"].is_null());
}

#[test]
fn local_inbox_blur_rejects_a_replaced_record_and_never_replays_a_queued_log() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut first = row("one");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[first]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Keep these edits".into())));
    assert!(
        ui.input(REPLY, Input::Blur),
        "Dirty drafts lacked a guarded save on blur"
    );
    first.upsert_draft("Other window", 20);
    let changed = json!({"threads":[],"inbox_conversations":[first]}).to_string();
    fs::write(&path, &changed).unwrap();
    activate(&mut ui, "local-log");
    assert!(ui.node("local-error").is_some());
    assert_eq!(local(&ui).reply, "Keep these edits");
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    activate(&mut ui, "local-discard");
    assert_eq!(local(&ui).reply, "Other window");
    assert!(ui.input(REPLY, Input::Blur));
    settle(&mut ui);
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
}

#[test]
fn local_inbox_reopened_blur_waits_for_previous_delivery_without_reusing_its_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Old".into())));
    assert!(ui.input(REPLY, Input::Blur));
    let stale = ui.take_requests();
    assert!(ui.input(REPLY, Input::Edit("Last edit".into())));
    activate(&mut ui, "local-chat");
    launch(&mut ui);
    select(&mut ui, 0);
    assert_eq!(local(&ui).reply, "Last edit");
    assert!(ui.input(REPLY, Input::Edit("Reopened".into())));
    assert!(ui.input(REPLY, Input::Blur));
    for request in stale {
        if let Some(result) = request.run() {
            ui.complete(result);
        }
    }
    settle(&mut ui);
    assert_eq!(local(&ui).reply, "Reopened");
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "Reopened"
    );
    assert!(local(&ui).error.is_none());
}

#[test]
fn local_inbox_repeated_blur_refuses_a_changed_destination() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut workspace = json!({"threads":[],"inbox_conversations":[row("one"),row("two")]});
    fs::write(&path, workspace.to_string()).unwrap();
    let mut ui = open(&path, true);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Old".into())));
    assert!(ui.input(REPLY, Input::Blur));
    assert!(ui.input(REPLY, Input::Edit("More recent".into())));
    assert!(ui.input(REPLY, Input::Blur));
    let key = local(&ui).rows.items()[1].id;
    assert!(ui.input("local-neighbours", Input::Open(key)));
    let mut other = row("two");
    other.upsert_draft("Other user's changes", 12);
    workspace["inbox_conversations"][1] = json!(other);
    fs::write(&path, workspace.to_string()).unwrap();
    settle(&mut ui);
    assert_eq!(local(&ui).selected.as_deref(), Some("one"));
    assert_eq!(local(&ui).reply, "More recent");
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"][1]["body"],
        "More recent"
    );
    assert!(ui.node("local-error").is_some());
    assert_eq!(
        read(&path)["inbox_conversations"][1]["messages"][1]["body"],
        "Other user's changes"
    );
}

#[test]
fn local_inbox_reply_reserves_its_actions_before_and_after_reparenting() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = Session::with_scroll_areas(sidebar(&path, true), 1280., 900.);
    ui.take_requests();
    launch(&mut ui);
    select(&mut ui, 0);
    assert!(ui.input(REPLY, Input::Edit("Thursday at noon".into())));
    for (width, height) in [(1280., 900.), (760., 380.), (1160., 360.), (760., 760.)] {
        ui.resize(width, height);
        let reply = ui.node(REPLY).unwrap();
        let Control::Editor { style, value, .. } = &reply.control else {
            panic!("Missing reply editor");
        };
        assert_eq!(value, "Thursday at noon");
        let below = f64::from(style.as_ref().unwrap().editor_reveal_below);
        let log = ui.node("local-log").unwrap();
        assert_eq!(log.scroll, reply.scroll);
        let required = log.bounds.y + log.bounds.height - reply.bounds.y - reply.bounds.height;
        assert!(required > 0.);
        assert!(
            below >= required,
            "The reply lost its action row reveal before moving to a scroll area"
        );
    }
    assert_eq!(
        read(&path)["inbox_conversations"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[cfg(target_os = "macos")]
fn triage_fixture(path: &Path) -> Session<Sidebar> {
    let before = json!({"threads":[],"inbox_conversations":[row("one"),row("two")]});
    fs::write(path, before.to_string()).unwrap();
    let mut ui = open(path, true);
    select(&mut ui, 0);
    ui
}

#[cfg(target_os = "macos")]
#[test]
fn local_triage_arrow_keys_and_delete_confirmation_stay_in_the_conversation_menu() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = triage_fixture(&path);
    ui.resize(760., 380.);
    activate(&mut ui, "local-more");
    assert_eq!(ui.take_focus(), Some("local-read"));
    assert!(
        ui.input("local-read", Input::Down),
        "More actions ignores the Down arrow"
    );
    assert_eq!(ui.take_focus(), Some("local-snooze"));
    let short = ui.dialog_bounds().unwrap();
    assert!(short.y < 72., "The short reader lost its fixed actions");
    ui.resize(1280., 900.);
    let wide = ui.dialog_bounds().unwrap();
    assert!(wide.x > short.x + 200.);
    ui.resize(760., 380.);
    assert_eq!(ui.dialog_bounds(), Some(short));
    assert!(ui.input("local-snooze", Input::End));
    assert_eq!(ui.take_focus(), Some("local-delete"));
    assert!(ui.input("local-delete", Input::Home));
    assert_eq!(ui.take_focus(), Some("local-read"));
    activate(&mut ui, "local-delete");
    assert!(ui.dialog_bounds().is_some());
    let detail = ui.node("local-delete-text").unwrap().bounds;
    assert!(detail.height >= 40., "Deletion warning lost its last line");
    let cancel = ui.node("local-keep").unwrap().bounds;
    assert!(detail.y + detail.height <= cancel.y);
    assert_eq!(ui.take_focus(), Some("local-keep"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("local-more"));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(
        read(&path)["inbox_conversations"].as_array().unwrap().len(),
        2
    );
}

#[cfg(target_os = "macos")]
#[test]
fn local_triage_completed_commands_return_to_their_triggers_with_saved_draft() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = triage_fixture(&path);
    assert!(ui.input(REPLY, Input::Edit("Keep this reply 🍊".into())));
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-important");
    assert_eq!(
        ui.take_focus(),
        Some("local-more"),
        "Importance sent keyboard focus away from More"
    );
    assert_eq!(
        local(&ui).current().unwrap().draft_body(),
        "Keep this reply 🍊"
    );
    assert!(local(&ui)
        .current()
        .unwrap()
        .labels
        .iter()
        .any(|label| label == "important"));
    activate(&mut ui, "local-archive");
    assert_eq!(ui.take_focus(), Some("local-archive"));
    assert!(local(&ui).current().unwrap().archived);
    assert_eq!(local(&ui).reply, "Keep this reply 🍊");
    activate(&mut ui, "local-person");
    activate(&mut ui, "local-person-close");
    assert_eq!(ui.take_focus(), Some("local-person"));
}

#[cfg(target_os = "macos")]
#[test]
fn local_triage_a_stale_delete_confirmation_cannot_remove_a_different_conversation() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = triage_fixture(&path);
    let before = fs::read(&path).unwrap();
    let first = local(&ui).selected.clone();
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    let Control::Button { action, .. } = &ui.node("local-confirm").unwrap().control else {
        panic!("missing delete confirmation")
    };
    let stale = action.clone();
    activate(&mut ui, "local-keep");
    activate(&mut ui, BACK);
    select(&mut ui, 1);
    assert_ne!(local(&ui).selected, first);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    ui.dispatch(stale);
    settle(&mut ui);
    assert!(
        fs::read(&path).unwrap() == before,
        "An old delete confirmation removed a different Inbox conversation"
    );
    assert!(ui.node("local-confirm").is_some());
    let Control::Button { action, .. } = &ui.node("local-confirm").unwrap().control else {
        panic!("missing second confirmation")
    };
    let replaced = action.clone();
    activate(&mut ui, "local-keep");
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    ui.dispatch(replaced);
    settle(&mut ui);
    assert_eq!(fs::read(&path).unwrap(), before);
    activate(&mut ui, "local-confirm");
    let saved = read(&path);
    assert_eq!(saved["inbox_conversations"].as_array().unwrap().len(), 1);
    assert_eq!(saved["inbox_conversations"][0]["id"], first.unwrap());
    select(&mut ui, 0);
    activate(&mut ui, "local-more");
    activate(&mut ui, "local-delete");
    let mut changed = saved;
    changed["inbox_conversations"][0]["subject"] = json!("Concurrent update");
    fs::write(&path, changed.to_string()).unwrap();
    activate(&mut ui, "local-confirm");
    assert!(ui.node("local-error").is_some());
    assert_eq!(read(&path), changed);
}

#[cfg(target_os = "macos")]
#[test]
fn local_inbox_compact_reader_keeps_folders_and_account_navigation_beside_the_reply() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let mut ui = triage_fixture(&path);
    let id = local(&ui).selected.clone();
    assert!(ui.input(REPLY, Input::Edit("Keep this draft 🍎".into())));
    for (width, height) in [(760., 380.), (1280., 900.), (760., 740.)] {
        ui.resize(width, height);
        let folder = ui
            .node("local-archived")
            .expect("The compact Inbox reader lost its folders");
        assert!(folder.bounds.height >= 24.);
        assert!(ui.node("local-accounts").unwrap().bounds.height >= 28.);
        activate(&mut ui, "local-archived");
        assert_eq!(local(&ui).filter, InboxFilter::Archived);
        assert_eq!(local(&ui).selected, id);
        assert_eq!(local(&ui).reply, "Keep this draft 🍎");
        assert!(ui.node(REPLY).is_some());
        activate(&mut ui, "local-inbox");
        assert_eq!(local(&ui).filter, InboxFilter::Inbox);
    }
    activate(&mut ui, BACK);
    assert_eq!(local(&ui).filter, InboxFilter::Inbox);
    assert!(ui.node(LIST).is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn inbox_folders_scroll_separately_from_a_short_conversation() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[row("one")]}).to_string(),
    )
    .unwrap();
    let mut ui = Session::with_scroll_areas(sidebar(&path, true), 760., 330.);
    ui.take_requests();
    launch(&mut ui);
    select(&mut ui, 0);
    let folders = ui.node("local-accounts").unwrap().scroll.unwrap();
    assert_eq!(ui.node("local-inbox").unwrap().scroll, Some(folders));
    assert_ne!(ui.node(REPLY).unwrap().scroll, Some(folders));
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == folders)
        .unwrap();
    assert!(area.content_height > area.viewport.height);
    assert_eq!(area.label, "Inbox folders");
}

#[cfg(target_os = "macos")]
#[test]
fn local_inbox_compact_exchange_shows_where_to_reply_before_scrolling() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut item = row("one");
    item.upsert_draft("Yes, we should arrive by noon.", 3);
    assert!(item.send_draft(4));
    fs::write(
        &path,
        json!({"threads":[],"inbox_conversations":[item]}).to_string(),
    )
    .unwrap();
    let mut ui = Session::with_scroll_areas(sidebar(&path, true), 760., 380.);
    ui.take_requests();
    launch(&mut ui);
    select(&mut ui, 0);
    let reply = ui.node(REPLY).unwrap();
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| Some(area.key) == reply.scroll)
        .unwrap();
    assert!(
        area.viewport.height - reply.bounds.y >= 40.,
        "The compact conversation hides the reply field before scrolling. Viewport {:?}, reply {:?}, document {:?}",
        area.viewport, reply.bounds, ui.node("local-transcript").unwrap().bounds
    );
    let messages = ui.node("local-transcript").unwrap();
    assert!(messages.bounds.height >= 148.);
    let participants = ui.node("local-participants").unwrap();
    let link = ui.node("local-person").unwrap();
    assert!(participants.bounds.y < link.bounds.y + link.bounds.height);
    assert!(participants.bounds.y + participants.bounds.height > link.bounds.y);
    assert!(participants.bounds.x + participants.bounds.width <= link.bounds.x);
    let Control::Editor { name, .. } = &reply.control else {
        panic!("Missing draft")
    };
    assert_eq!(name, "Write a reply…");
}
