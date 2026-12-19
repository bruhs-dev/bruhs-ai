use super::*;
use std::io::Read;
#[tokio::test]
async fn explicit_export_uses_latest_snapshot_without_waiting_for_a_state_put() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = RichStore::at(dir.path());
    let key = widget_state_key("reply/0", "<button>Counter</button>\n");
    let old = WidgetState {
        custom: serde_json::json!({"counter":1}),
        ..Default::default()
    };
    store.save_state(&key, &old).unwrap();
    let latest = WidgetState {
        custom: serde_json::json!({"counter":42}),
        ..Default::default()
    };
    let unrelated = WidgetState {
        custom: serde_json::json!({"private":"do not export another widget"}),
        ..Default::default()
    };
    let request = ExportRequest {
        markdown: "```bruhs-html\n<button>Counter</button>\n```".into(),
        scope: "reply".into(),
        state_keys: vec![key.clone()],
        include_state: true,
        widget_states: BTreeMap::from([
            (key, latest),
            (widget_state_key("other", "source"), unrelated),
        ]),
        ..Default::default()
    };
    let bundle = build(store, request).await.unwrap();
    let mut zip = zip::ZipArchive::new(bundle.reopen().unwrap()).unwrap();
    let mut html = String::new();
    zip.by_name("widgets/0.html")
        .unwrap()
        .read_to_string(&mut html)
        .unwrap();
    assert!(html.contains("\"counter\":42"));
    assert!(!html.contains("do not export another widget"));
}
#[tokio::test]
async fn exports_never_embed_saved_values_without_explicit_opt_in() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let key = widget_state_key("reply/0", "source");
    let state = WidgetState {
        custom: serde_json::json!({"private":"not opted in"}),
        ..Default::default()
    };
    let request = ExportRequest {
        markdown: "```bruhs-html\n<button>Widget</button>\n```".into(),
        state_keys: vec![key.clone()],
        widget_states: BTreeMap::from([(key, state)]),
        ..Default::default()
    };
    let bundle = build(RichStore::at(dir.path()), request).await.unwrap();
    let mut zip = zip::ZipArchive::new(bundle.reopen().unwrap()).unwrap();
    let mut html = String::new();
    zip.by_name("widgets/0.html")
        .unwrap()
        .read_to_string(&mut html)
        .unwrap();
    assert!(!html.contains("not opted in"));
}
