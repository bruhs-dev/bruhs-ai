use super::*;

#[test]
fn banner_summary_deduplicates_risk_labels_in_order() {
    let status = WorkspaceTrustStatus {
        path: "/tmp/repo".into(),
        trusted: false,
        risks: vec![
            WorkspaceRiskItem {
                kind: WorkspaceRiskKind::GitConfig,
                label: "Git config".into(),
                detail: "core.fsmonitor".into(),
            },
            WorkspaceRiskItem {
                kind: WorkspaceRiskKind::GitConfig,
                label: "Git config".into(),
                detail: "core.hooksPath".into(),
            },
            WorkspaceRiskItem {
                kind: WorkspaceRiskKind::McpConfig,
                label: "MCP servers".into(),
                detail: ".mcp.json".into(),
            },
        ],
    };
    assert!(status.should_warn());
    let summary = banner_summary(&status.risks);
    assert!(summary.contains("(Git config, MCP servers)"), "{summary}");
}

#[test]
fn trusted_or_risk_free_status_does_not_warn() {
    let clean = WorkspaceTrustStatus {
        path: "/tmp/repo".into(),
        trusted: false,
        risks: Vec::new(),
    };
    assert!(!clean.should_warn());
    let trusted = WorkspaceTrustStatus {
        path: "/tmp/repo".into(),
        trusted: true,
        risks: vec![WorkspaceRiskItem {
            kind: WorkspaceRiskKind::McpConfig,
            label: "MCP servers".into(),
            detail: ".mcp.json".into(),
        }],
    };
    assert!(!trusted.should_warn());
}
