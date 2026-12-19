use super::*;
use crate::EpochMs;
use proptest::prelude::*;
use serde_json::{json, Value};

const FIXTURE: &str =
    include_str!("../../../../bruhs-desktop/tests/fixtures/workspace-state-2026-10-03.json");

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn thread_span(doc: &str, id: &str) -> (usize, usize) {
    let record = threads(doc)
        .unwrap()
        .into_iter()
        .find(|record| record.id == id)
        .unwrap();
    let start = record.thread.get().as_ptr().addr() - doc.as_ptr().addr();
    (start, start + record.thread.get().len())
}

fn thread_text<'a>(doc: &'a str, id: &str) -> &'a str {
    let (start, end) = thread_span(doc, id);
    &doc[start..end]
}

fn upsert_one(doc: &str, id: &str, edit: ObjectEdit, insert: Insert) -> Result<String, StoreError> {
    upsert_threads(
        doc,
        &[ThreadUpsert {
            id: id.into(),
            edit,
            insert,
        }],
    )
}

fn assert_outside_unchanged(before: &str, after: &str, (start, end): (usize, usize)) {
    assert_eq!(before[..start], after[..start]);
    let tail = before.len() - end;
    assert_eq!(before[end..], after[after.len() - tail..]);
}

#[test]
fn editing_one_thread_keeps_every_other_byte_of_the_fixture() {
    let span = thread_span(FIXTURE, "thread-a");
    let other = thread_text(FIXTURE, "thread-b").to_owned();
    let mut edit = ObjectEdit::new();
    edit.set_value("title", &"Renamed").unwrap();
    edit.set_value("pinned", &true).unwrap();
    edit.merge(keys::PEEL)
        .set_value(keys::thread::DRAFT, &"half a thought")
        .unwrap();
    let after = upsert_one(FIXTURE, "thread-a", edit, Insert::Never).unwrap();
    assert_outside_unchanged(FIXTURE, &after, span);
    assert_eq!(thread_text(&after, "thread-b"), other);
    let mut expected = value(FIXTURE);
    let thread = &mut expected["threads"][0];
    thread["title"] = json!("Renamed");
    thread["pinned"] = json!(true);
    thread["peel"] = json!({ "draft": "half a thought" });
    assert_eq!(value(&after), expected);
    assert_eq!(after.matches("\"sidebar_tab\"").count(), 1);
}

#[test]
fn merging_a_message_keeps_its_unknown_keys_and_the_other_messages() {
    let before = value(FIXTURE);
    let messages = before["threads"][0]["messages"].as_array().unwrap();
    let mut list = ListEdit::new(messages.len());
    list.item(1)
        .set_value("content", &"Edited reply")
        .unwrap()
        .merge(keys::PEEL)
        .set_value(keys::message::LOCAL_ONLY, &true)
        .unwrap();
    let mut edit = ObjectEdit::new();
    edit.list(keys::MESSAGES, list);
    let first = serde_json::to_string(&messages[0]).unwrap();
    let after = upsert_one(FIXTURE, "thread-a", edit, Insert::Never).unwrap();
    let mut expected = before.clone();
    let reply = &mut expected["threads"][0]["messages"][1];
    reply["content"] = json!("Edited reply");
    reply["peel"] = json!({ "local_only": true });
    assert_eq!(value(&after), expected);
    let saved = &value(&after)["threads"][0]["messages"];
    assert_eq!(serde_json::to_string(&saved[0]).unwrap(), first);
    assert!(saved[1]["usage"].is_object());
    assert_eq!(
        saved[1]["usage"],
        before["threads"][0]["messages"][1]["usage"]
    );
}

#[test]
fn replacing_or_appending_messages_starts_them_fresh() {
    let doc = r#"{"threads":[{"id":"t","title":"","project_name":"","model_id":"m","messages":[
        {"role":"user","content":"a","files":[{"name":"x","path":"/x"}]},
        {"role":"assistant","content":"b","usage":{"input_tokens":3},"checkpoint":"tree"}
    ]}]}"#;
    let mut list = ListEdit::new(3);
    list.replace(1)
        .set_value("role", &"user")
        .unwrap()
        .set_value("content", &"c")
        .unwrap();
    list.item(2)
        .set_value("role", &"assistant")
        .unwrap()
        .set_value("content", &"d")
        .unwrap();
    let mut edit = ObjectEdit::new();
    edit.list(keys::MESSAGES, list);
    let after = upsert_one(doc, "t", edit, Insert::Never).unwrap();
    assert_eq!(
        value(&after)["threads"][0]["messages"],
        json!([
            {"role":"user","content":"a","files":[{"name":"x","path":"/x"}]},
            {"role":"user","content":"c"},
            {"role":"assistant","content":"d"},
        ])
    );
    let mut truncate = ObjectEdit::new();
    truncate.list(keys::MESSAGES, ListEdit::new(1));
    let after = upsert_one(&after, "t", truncate, Insert::Never).unwrap();
    assert!(after.contains(r#"{"role":"user","content":"a","files":[{"name":"x","path":"/x"}]}"#));
    assert_eq!(
        value(&after)["threads"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let mut empty = ObjectEdit::new();
    empty.list(keys::MESSAGES, ListEdit::new(0));
    let after = upsert_one(&after, "t", empty, Insert::Never).unwrap();
    assert_eq!(value(&after)["threads"][0]["messages"], json!([]));
}

#[test]
fn new_messages_and_threads_need_the_keys_gpui_requires() {
    let mut list = ListEdit::new(4);
    list.item(3).set_value("content", &"no role").unwrap();
    let mut edit = ObjectEdit::new();
    edit.list(keys::MESSAGES, list);
    assert_eq!(
        upsert_one(FIXTURE, "thread-a", edit, Insert::Never),
        Err(StoreError::MissingField("message", "role"))
    );
    let mut partial = ObjectEdit::new();
    partial.set_value("title", &"New").unwrap();
    assert_eq!(
        upsert_one(FIXTURE, "fresh", partial.clone(), Insert::Back),
        Err(StoreError::MissingField("thread", "project_name"))
    );
    assert_eq!(
        upsert_one(FIXTURE, "fresh", partial, Insert::Never),
        Err(StoreError::MissingThread("fresh".into()))
    );
}

fn new_thread_edit(title: &str) -> ObjectEdit {
    let mut edit = ObjectEdit::new();
    edit.set_value("title", &title)
        .unwrap()
        .set_value("project_name", &"")
        .unwrap()
        .set_value("project_path", &Option::<String>::None)
        .unwrap()
        .set_value("model_id", &"claude-opus")
        .unwrap()
        .set_value("session_provider", &"claude")
        .unwrap();
    let mut list = ListEdit::new(1);
    list.item(0)
        .set_value("role", &"user")
        .unwrap()
        .set_value("content", &"hi")
        .unwrap();
    edit.list(keys::MESSAGES, list);
    edit
}

#[test]
fn new_threads_go_where_asked_with_the_id_first() {
    let after = upsert_threads(
        FIXTURE,
        &[
            ThreadUpsert {
                id: "c".into(),
                edit: new_thread_edit("Back"),
                insert: Insert::Back,
            },
            ThreadUpsert {
                id: "d".into(),
                edit: new_thread_edit("Front"),
                insert: Insert::Front,
            },
        ],
    )
    .unwrap();
    let ids: Vec<_> = threads(&after).unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(ids, ["d", "thread-a", "thread-b", "c"]);
    assert!(thread_text(&after, "c").starts_with(r#"{"id":"c","title":"Back""#));
    let old = value(FIXTURE);
    let new = value(&after);
    assert_eq!(new["threads"][1], old["threads"][0]);
    assert_eq!(new["threads"][3]["messages"][0]["content"], "hi");
    let created = upsert_one("{}", "e", new_thread_edit("Only"), Insert::Back).unwrap();
    assert_eq!(value(&created)["threads"][0]["id"], "e");
    let empty = upsert_one(
        std::str::from_utf8(EMPTY_STORE).unwrap(),
        "e",
        new_thread_edit("Only"),
        Insert::Front,
    )
    .unwrap();
    assert_eq!(value(&empty)["threads"][0]["title"], "Only");
}

#[test]
fn ids_cannot_change_or_repeat() {
    let mut rename = ObjectEdit::new();
    rename.set_value(keys::ID, &"other").unwrap();
    assert_eq!(
        upsert_one(FIXTURE, "thread-a", rename, Insert::Never),
        Err(StoreError::Shape("id".into()))
    );
    let mut same = ObjectEdit::new();
    same.set_value(keys::ID, &"thread-a").unwrap();
    assert_eq!(
        upsert_one(FIXTURE, "thread-a", same, Insert::Never).unwrap(),
        FIXTURE
    );
    let twice = r#"{"threads":[{"id":"a"}],"archived_threads":[{"thread":{"id":"a"}}]}"#;
    assert_eq!(
        upsert_one(twice, "a", ObjectEdit::new(), Insert::Never),
        Err(StoreError::DuplicateThread("a".into()))
    );
    let edit = ThreadUpsert {
        id: "thread-a".into(),
        edit: ObjectEdit::new(),
        insert: Insert::Never,
    };
    assert_eq!(
        upsert_threads(FIXTURE, &[edit.clone(), edit]),
        Err(StoreError::DuplicateThread("thread-a".into()))
    );
}

#[test]
fn duplicate_keys_are_refused() {
    for doc in [
        r#"{"threads":[],"threads":[]}"#,
        r#"{"threads":[{"id":"a","title":"x","title":"y"}]}"#,
    ] {
        let mut edit = ObjectEdit::new();
        edit.set_value("title", &"z").unwrap();
        let result = upsert_one(doc, "a", edit, Insert::Never);
        assert!(
            matches!(&result, Err(StoreError::Invalid(message)) if message.contains("duplicate key")),
            "{result:?}"
        );
    }
    assert!(matches!(
        Object::parse(r#"{"a":1,"a":2}"#),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
fn insertion_into_empty_objects_is_valid_json() {
    for doc in [
        "{}",
        "{ }",
        "\n{\n}\n",
        r#"{"peel":{}}"#,
        r#"{"peel":null}"#,
    ] {
        let mut edit = ObjectEdit::new();
        edit.set_value(keys::root::STORE_VERSION, &STORE_VERSION)
            .unwrap();
        let after = edit_peel(doc, &edit).unwrap();
        assert_eq!(
            value(&after)["peel"],
            json!({ "store_version": 1 }),
            "{doc}"
        );
        assert_eq!(store_version(&after), Ok(Some(STORE_VERSION)));
    }
    assert_eq!(store_version("{}"), Ok(None));
    let mut nothing = ObjectEdit::new();
    nothing.merge(keys::PEEL).remove("gone");
    assert_eq!(edit_root("{}", &nothing).unwrap(), "{}");
}

#[test]
fn removing_a_thread_prunes_every_map_keyed_by_it() {
    let doc = json!({
        "active_thread_id": "gone",
        "threads": [{"id": "keep"}, {"id": "gone"}],
        "archived_threads": [{"thread": {"id": "old"}}],
        "thread_origins": {
            "gone": {"side_chat": "keep"},
            "child": {"side_chat": "gone"},
            "handed": {"handoff": "gone"},
            "other": {"handoff": "keep"}
        },
        "hidden_inline_thread_details": ["keep", "gone"],
        "desktop_task_links": {"gone": {"t": "x"}, "keep": {}},
        "desktop_task_cursors": {"task/gone": 1, "task/keep": 2, "gone": 3},
        "title_requests": {"gone": {}, "keep": {}},
        "known_thread_pulls": {"gone": {}},
        "interrupted_runs": {"gone": {}},
        "quota_recoveries": {"gone": {}},
        "task_thread_view": {"task_id": "t", "agent_id": "a", "thread_id": "gone", "title": ""},
        "unknown": {"gone": true}
    })
    .to_string();
    let after = value(&remove_thread(&doc, "gone").unwrap());
    assert_eq!(
        after,
        json!({
            "active_thread_id": null,
            "threads": [{"id": "keep"}],
            "archived_threads": [{"thread": {"id": "old"}}],
            "thread_origins": {"other": {"handoff": "keep"}},
            "hidden_inline_thread_details": ["keep"],
            "desktop_task_links": {"keep": {}},
            "desktop_task_cursors": {"task/keep": 2, "gone": 3},
            "title_requests": {"keep": {}},
            "known_thread_pulls": {},
            "interrupted_runs": {},
            "quota_recoveries": {},
            "unknown": {"gone": true}
        })
    );
    let archived = value(&remove_thread(&doc, "old").unwrap());
    assert_eq!(archived["archived_threads"], json!([]));
    assert_eq!(remove_thread(FIXTURE, "missing").unwrap(), FIXTURE);
    let first = value(&remove_thread(FIXTURE, "thread-a").unwrap());
    let ids: Vec<_> = first["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    assert_eq!(ids, [json!("thread-b")]);
}

#[test]
fn archive_and_restore_move_the_thread_bytes() {
    let original = thread_text(FIXTURE, "thread-b").to_owned();
    let at = EpochMs::saturating_from_i64(1_700_000_000_000);
    let archived = archive_thread(
        FIXTURE,
        "thread-b",
        Some(at),
        "draft text",
        &ObjectEdit::new(),
    )
    .unwrap();
    let saved = value(&archived);
    assert_eq!(saved["threads"].as_array().unwrap().len(), 1);
    let record = &saved["archived_threads"][0];
    assert_eq!(record["archived_at"], json!(1_700_000_000_000_i64));
    assert_eq!(record["draft"], "draft text");
    assert_eq!(thread_text(&archived, "thread-b"), original);
    assert_eq!(
        archive_thread(&archived, "thread-b", None, "", &ObjectEdit::new()),
        Err(StoreError::MissingThread("thread-b".into()))
    );
    let mut edit = ObjectEdit::new();
    edit.merge(keys::PEEL)
        .set_value(keys::thread::DRAFT, &"draft text")
        .unwrap();
    let (restored, draft) = restore_thread(&archived, "thread-b", &edit).unwrap();
    assert_eq!(draft, "draft text");
    let saved = value(&restored);
    assert_eq!(saved["archived_threads"], json!([]));
    assert_eq!(saved["threads"][0]["id"], "thread-b");
    assert_eq!(saved["threads"][0]["peel"]["draft"], "draft text");
    let (plain, kept) = restore_thread(&archived, "thread-b", &ObjectEdit::new()).unwrap();
    assert_eq!(kept, "draft text");
    assert_eq!(thread_text(&plain, "thread-b"), original);
    let bare = archive_thread(FIXTURE, "thread-b", None, "", &ObjectEdit::new()).unwrap();
    assert_eq!(
        value(&bare)["archived_threads"][0],
        json!({ "thread": value(&original) })
    );
    let (_, none) = restore_thread(&bare, "thread-b", &ObjectEdit::new()).unwrap();
    assert_eq!(none, "");
    assert_eq!(
        restore_thread(FIXTURE, "thread-a", &ObjectEdit::new()),
        Err(StoreError::MissingThread("thread-a".into()))
    );
}

#[test]
fn archiving_prunes_like_gpui_and_applies_the_thread_edit_first() {
    let doc = json!({
        "active_thread_id": "a",
        "threads": [{"id": "a", "peel": {"draft": "x", "chips": []}}],
        "title_requests": {"a": {}},
        "quota_recoveries": {"a": {}},
        "interrupted_runs": {"a": {}},
        "thread_origins": {"a": {"side_chat": "p"}}
    })
    .to_string();
    let mut edit = ObjectEdit::new();
    edit.merge(keys::PEEL).remove(keys::thread::DRAFT);
    let after = value(&archive_thread(&doc, "a", None, "", &edit).unwrap());
    assert_eq!(
        after,
        json!({
            "active_thread_id": null,
            "threads": [],
            "title_requests": {},
            "quota_recoveries": {},
            "interrupted_runs": {},
            "thread_origins": {"a": {"side_chat": "p"}},
            "archived_threads": [{"thread": {"id": "a", "peel": {"chips": []}}}]
        })
    );
}

#[test]
fn migrated_checkpoints_are_recorded_once() {
    let entry = MigratedCheckpoint {
        file: "claude-abc.json".into(),
        sha256: "00ff".into(),
    };
    let once = mark_migrated(FIXTURE, &entry).unwrap();
    assert_eq!(migrated(&once).unwrap(), std::slice::from_ref(&entry));
    assert_eq!(mark_migrated(&once, &entry).unwrap(), once);
    let other = MigratedCheckpoint {
        file: "codex-def.json".into(),
        sha256: "11".into(),
    };
    let twice = mark_migrated(&once, &other).unwrap();
    assert_eq!(migrated(&twice).unwrap(), [entry, other]);
    assert!(twice.starts_with(&FIXTURE[..FIXTURE.rfind('}').unwrap()]));
}

#[test]
fn patches_refuse_foreign_values_and_overlapping_edits() {
    let copy = FIXTURE.to_owned();
    let foreign = Object::parse(&copy).unwrap();
    let mut patch = Patch::new(FIXTURE);
    assert_eq!(
        patch.object(&foreign, &ObjectEdit::new()),
        Err(StoreError::Foreign)
    );
    let doc = r#"{"items":[{"a":1},{"a":2}]}"#;
    let root = Object::parse(doc).unwrap();
    let items = root.get("items").unwrap();
    let mut patch = Patch::new(doc);
    patch.splice(items, &[1], &[], &[]).unwrap();
    let mut list = ListEdit::new(2);
    list.item(1).set_value("a", &3).unwrap();
    patch.list(items, &list).unwrap();
    assert_eq!(patch.finish(), Err(StoreError::Overlap));
    let mut patch = Patch::new(doc);
    patch
        .splice(items, &[0], &[r#"{"z":0}"#], &[r#"{"y":9}"#])
        .unwrap();
    assert_eq!(
        patch.finish().unwrap(),
        r#"{"items":[{"z":0},{"a":2},{"y":9}]}"#
    );
    let mut patch = Patch::new(doc);
    patch.splice(items, &[0, 1], &[r#"{"z":0}"#], &[]).unwrap();
    assert_eq!(patch.finish().unwrap(), r#"{"items":[{"z":0}]}"#);
}

fn apply(model: &mut serde_json::Map<String, Value>, edits: &[(u8, Option<i64>)]) -> ObjectEdit {
    let mut edit = ObjectEdit::new();
    for &(key, change) in edits {
        let name = format!("k{key}");
        match change {
            Some(number) => {
                edit.set_value(&name, &number).unwrap();
                model.insert(name, json!(number));
            }
            None => {
                edit.remove(&name);
                model.remove(&name);
            }
        }
    }
    edit
}

fn layout(fields: &[(u8, i64)], pretty: bool) -> String {
    let mut seen = std::collections::BTreeSet::new();
    let parts: Vec<String> = fields
        .iter()
        .filter(|(key, _)| seen.insert(*key))
        .map(|(key, number)| format!("\"k{key}\" : {number}"))
        .collect();
    if pretty {
        format!("{{\n  {}\n}}", parts.join(",\n  "))
    } else {
        format!("{{{}}}", parts.join(","))
    }
}

proptest! {
    #[test]
    fn object_edits_match_a_map_model(
        fields in proptest::collection::vec((0u8..6, -50i64..50), 0..6),
        edits in proptest::collection::vec((0u8..8, proptest::option::of(-50i64..50)), 0..8),
        pretty in any::<bool>(),
    ) {
        let doc = format!("{{\"inner\":{},\"tail\":true}}", layout(&fields, pretty));
        let mut model = value(&doc)["inner"].as_object().unwrap().clone();
        let mut deduped = Vec::new();
        for &(key, change) in edits.iter().rev() {
            if !deduped.iter().any(|(seen, _)| *seen == key) {
                deduped.push((key, change));
            }
        }
        deduped.reverse();
        let mut root = ObjectEdit::new();
        *root.merge("inner") = apply(&mut model, &deduped);
        let after = edit_root(&doc, &root).unwrap();
        let saved = value(&after);
        prop_assert_eq!(saved["inner"].as_object().unwrap(), &model);
        prop_assert_eq!(&saved["tail"], &json!(true));
        let ending = ",\"tail\":true}";
        prop_assert!(after.ends_with(ending));
    }

    #[test]
    fn list_edits_match_a_vector_model(
        old in proptest::collection::vec(-50i64..50, 0..6),
        len in 0usize..8,
        touched in proptest::collection::btree_map(0usize..8, -50i64..50, 0..8),
        pretty in any::<bool>(),
    ) {
        let items: Vec<String> = old.iter().map(|n| format!("{{\"n\":{n},\"keep\":\"x\"}}")).collect();
        let separator = if pretty { ",\n    " } else { "," };
        let doc = format!("{{\"list\":[{}]}}", items.join(separator));
        let mut list = ListEdit::new(len);
        let mut model: Vec<Value> = Vec::new();
        for index in 0..len {
            let mut item = old.get(index).map(|n| json!({"n": n, "keep": "x"}));
            if let Some(&n) = touched.get(&index) {
                list.item(index).set_value("n", &n).unwrap();
                match &mut item {
                    Some(item) => item["n"] = json!(n),
                    None => item = Some(json!({"n": n})),
                }
            } else if index >= old.len() {
                list.item(index).set_value("n", &0).unwrap();
                item = Some(json!({"n": 0}));
            }
            model.push(item.unwrap());
        }
        let mut root = ObjectEdit::new();
        root.list("list", list);
        let after = edit_root(&doc, &root).unwrap();
        prop_assert_eq!(&value(&after)["list"], &Value::Array(model));
    }
}

#[test]
fn an_object_takes_one_edit_per_patch() {
    let doc = r#"{"a":1}"#;
    let root = Object::parse(doc).unwrap();
    let mut patch = Patch::new(doc);
    let mut edit = ObjectEdit::new();
    edit.set_value("b", &2).unwrap();
    patch.object(&root, &edit).unwrap();
    assert_eq!(patch.object(&root, &edit), Err(StoreError::Overlap));
    assert_eq!(patch.finish().unwrap(), r#"{"a":1,"b":2}"#);
}
