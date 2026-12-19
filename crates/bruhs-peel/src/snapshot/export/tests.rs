use super::super::decode;
use crate::chat::{ExportWidget, WidgetSource};
use crate::EpochMs;
use serde_json::json;

const ID: &str = "00000000-0000-4000-8000-000000000000";

fn artifact() -> String {
    format!("```bruhs-artifact\n{{\"id\":\"{ID}\",\"title\":\"Counter\"}}\n```")
}

fn thread(messages: serde_json::Value) -> crate::Sidebar {
    let bytes = serde_json::to_vec(&json!({
        "threads":[{"id":"t1","title":"One","project_name":"Project","project_path":"/root",
            "messages":messages}]
    }))
    .unwrap();
    decode(&bytes, EpochMs::now()).unwrap()
}

#[test]
fn a_published_artifact_is_exported_once_after_the_text() {
    let wrapped = json!({"content":[{"type":"text","text":artifact()}]}).to_string();
    let publish =
        json!({"tool":"mcp__bruhs_artifacts__publish_artifact","id":"p","output":wrapped});
    let model = thread(json!([
        {"role":"user","content":"Make it"},
        {"role":"assistant","content":"","started_at_ms":7,"tool_calls":[publish]},
        {"role":"user","content":"Again"},
        {"role":"assistant","content":artifact(),"started_at_ms":9,"tool_calls":[publish]},
    ]));
    let reply = &model.threads["t1"].reply;
    assert!(
        reply.exportable(1),
        "a published artifact alone is exportable"
    );
    assert!(!reply.exportable(0), "a prompt has no export");
    let (markdown, widgets) = reply.export(1, "t1").unwrap();
    assert_eq!(markdown, format!("\n\n{}", artifact()));
    assert_eq!(
        widgets,
        [ExportWidget {
            scope: format!("t1/7/1/0/artifact/{ID}"),
            source: WidgetSource::Artifact(ID.into()),
        }]
    );
    let (markdown, _) = reply.export(3, "t1").unwrap();
    assert_eq!(markdown, artifact(), "the text already shows it");
}

#[test]
fn widget_scopes_count_the_reply_blocks_like_gpui() {
    let content = "Intro\n\n```bruhs-html Chart\n<p>one</p>\n```\n\nBetween\n\n```bruhs-html\n<p>two</p>\n```";
    let model = thread(json!([
        {"role":"user","content":"Chart"},
        {"role":"assistant","content":content,"started_at_ms":42},
        {"role":"assistant","content":"   "},
    ]));
    let reply = &model.threads["t1"].reply;
    let (markdown, widgets) = reply.export(1, "t1").unwrap();
    assert_eq!(markdown, content);
    assert_eq!(
        widgets,
        [
            ExportWidget {
                scope: "t1/42/1/1".into(),
                source: WidgetSource::Html("<p>one</p>\n".into()),
            },
            ExportWidget {
                scope: "t1/42/1/3".into(),
                source: WidgetSource::Html("<p>two</p>\n".into()),
            },
        ]
    );
    assert!(!reply.exportable(2), "a blank reply has nothing to export");
    assert!(reply.export(2, "t1").is_none());
}
