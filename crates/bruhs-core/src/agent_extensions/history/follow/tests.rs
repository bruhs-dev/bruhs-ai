use super::*;
use serde_json::json;

#[test]
fn reviewed_follow_resumes_counters_under_restart_and_ignores_partial_frames() {
    let temp = bruhs_os::temp::tempdir().unwrap();
    let home = std::fs::canonicalize(temp.path()).unwrap();
    let store = home.join("workbench");
    let logs = home.join("cli/sessions");
    std::fs::create_dir_all(&logs).unwrap();
    let path = logs.join("rollout-fixture.jsonl");
    let count = |input, cached, output| {
        json!({
            "timestamp": "2026-11-30T00:00:00Z",
            "type": "event_msg",
            "payload": { "type": "token_count", "info": { "total_token_usage": {
                "input_tokens": input, "cached_input_tokens": cached, "output_tokens": output
            }}}
        })
    };
    let meta = json!({"type":"session_meta","payload":{"id":"session","cwd":"/fixture"}});
    let model = json!({"type":"turn_context","payload":{"model":"gpt-test"}});
    let prompt = json!({"type":"response_item","payload":{"content":"TRANSCRIPT_FIXTURE"}});
    std::fs::write(
        &path,
        format!("{meta}\n{model}\n{prompt}\n{}\n", count(100, 40, 10)),
    )
    .unwrap();
    let source = UsageHistorySource::Codex;
    assert!(set_at(&store, source, Some(("missing", &home))).is_err());
    let preview = preview_at(
        &store,
        UsageHistoryRequest {
            source,
            root: Some(home.join("cli").to_string_lossy().into_owned()),
            max_files: 50,
            max_bytes: SCAN_BYTES,
            offset: 0,
            inventory: None,
        },
    )
    .unwrap();
    let sources = set_at(&store, source, Some((&preview.id, &home))).unwrap();
    assert_eq!(commit_at(&store, &preview.id).unwrap().records, 1);
    assert!(!sync(&store, &sources, None).unwrap());

    let next = format!("{}\n", count(150, 50, 25));
    let (prefix, suffix) = next.split_at(next.len() / 2);
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(prefix.as_bytes())
        .unwrap();
    let change = BTreeSet::from([path.clone()]);
    assert!(!sync(&store, &sources, Some(&change)).unwrap());
    assert_eq!(read_ledger(&store).unwrap().records.len(), 1);

    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(suffix.as_bytes())
        .unwrap();
    let restored = sources_at(&store).unwrap();
    for _ in 0..2 {
        assert!(!sync(&store, &restored, Some(&change)).unwrap());
    }
    let totals = snapshot_at(&store, &ExtensionConfig::default()).unwrap();
    assert_eq!(totals.records, 2);
    let gpt = &totals.by_model["gpt-test"];
    assert_eq!((gpt.input, gpt.cache_read, gpt.output), (100, 50, 25));
    for file in [LEDGER, CHECKPOINTS] {
        assert!(!std::fs::read_to_string(store.join(file))
            .unwrap()
            .contains("TRANSCRIPT_FIXTURE"));
    }

    assert!(set_at(&store, source, None).unwrap().is_empty());
    writeln!(
        OpenOptions::new().append(true).open(&path).unwrap(),
        "{}",
        count(200, 50, 25)
    )
    .unwrap();
    assert!(!sync(&store, &restored, Some(&change)).unwrap());
    assert_eq!(read_ledger(&store).unwrap().records.len(), 2);
}
