use super::*;
use bruhs_models::logic::rich_response::{interactive_document, WidgetAction};
use serde_json::{json, Value};

fn initialization(doc: &str) -> Value {
    let (_, data) = doc
        .split_once(r#"<script type="application/json" id="widget-init">"#)
        .expect("init data");
    serde_json::from_str(data.split_once("</script>").expect("init closing tag").0)
        .expect("valid init JSON")
}

#[test]
fn source_nonce_and_saved_data_cannot_close_parent_scripts() {
    let html = "</sCrIpT ><script>parent.document.body.remove()</script>\u{2028}\u{2029}";
    let nonce = "</SCRIPT><script>bad()</script>";
    let state = WidgetState {
        custom: json!({"__proto__": "</ScRiPt\t><img src=x onerror='bad()'>", "quote": "\"\\\n"}),
        scroll_y: 30.0,
        ..Default::default()
    };
    let doc = document(html, &state, nonce).expect("trusted shell");
    let lower = doc.to_ascii_lowercase();
    assert_eq!(lower.matches("<script").count(), 2);
    assert_eq!(lower.matches("</script").count(), 2);
    assert!(!lower.contains("<img"));
    let (_, payload) = doc
        .split_once("window.bruhsCreateWidget(")
        .expect("widget payload");
    let payload: Value = serde_json::from_str(payload.split_once(");\n").expect("payload end").0)
        .expect("payload JSON");
    assert_eq!(payload["html"], interactive_document(html));
    assert_eq!(payload["nonce"], nonce);
    let init = initialization(&doc);
    assert_eq!(init["state"], json!(state));
    assert_eq!(init["bruhs"], WIDGET_PROTOCOL);
    assert_eq!(init["type"], "init");
    assert!(doc.contains("window.bruhsHostInit(JSON.parse("));
}

#[test]
fn initialization_uses_the_active_desktop_palette() {
    use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
    let _appearance = crate::appearance::Desktop::from_saved(&json!({
        "scheme": "light", "light_theme": "grove"
    }))
    .enter();
    let palette = ThemeFamily::Grove.palette(ThemeMode::Light);
    let doc = document("<input>", &WidgetState::default(), "instance").expect("light theme shell");
    assert_eq!(
        initialization(&doc)["theme"],
        json!({
            "color-scheme": "light",
            "--bruhs-background": format!("#{:06x}", palette.surface[0]),
            "--bruhs-text": format!("#{:06x}", palette.text[2]),
            "--bruhs-accent": format!("#{:06x}", palette.accent[3]),
            "--bruhs-font": "ui-monospace,monospace",
        })
    );
}

#[test]
fn parent_installs_policy_and_string_bridge_before_creating_the_opaque_frame() {
    let doc = document("<button>Test</button>", &WidgetState::default(), "instance")
        .expect("widget shell");
    let (head, body) = doc.split_once("</head>").expect("head");
    assert!(head.contains("Content-Security-Policy"));
    for directive in [
        "default-src 'none'",
        "connect-src 'none'",
        "img-src data: blob:;",
        "media-src data: blob:;",
        "font-src data:;",
        "frame-src about:",
        "form-action 'none'",
        "object-src 'none'",
        "base-uri 'none'",
    ] {
        assert!(head.contains(directive), "{directive}");
    }
    let (bridge, host) = body
        .split_once("window.ipc.postMessage(JSON.stringify(packet))")
        .expect("IPC bridge");
    assert!(bridge.contains("typeof packet === 'string'"));
    assert!(bridge.contains("window.webkit.messageHandlers.peel.postMessage(packet)"));
    assert!(host.contains("event.source !== frame.contentWindow"));
    assert!(host.contains("frame.setAttribute('sandbox', 'allow-scripts')"));
    assert!(host.contains("frame.srcdoc = payload.html"));
    assert!(!host.contains("allow-same-origin"));
}

fn packet(event: WidgetEvent) -> String {
    serde_json::to_string(&WidgetMessage {
        bruhs: WIDGET_PROTOCOL,
        nonce: "instance".into(),
        event,
    })
    .expect("serialize event")
}

#[test]
fn rejects_missing_or_mismatched_identity_and_unknown_commands() {
    let state = WidgetState::default();
    for nonce in ["", &"x".repeat(65), &"🍊".repeat(33)] {
        assert!(document("<p>test</p>", &state, nonce).is_err());
        let body = json!({"bruhs": WIDGET_PROTOCOL, "nonce": nonce, "type": "ready"});
        assert_eq!(event(&body.to_string(), nonce), None);
    }
    assert_eq!(event(&packet(WidgetEvent::Ready), "other"), None);
    for body in [
        "{",
        r#"{"bruhs":1,"type":"ready"}"#,
        r#"{"bruhs":2,"nonce":"instance","type":"ready"}"#,
        r#"{"bruhs":1,"nonce":"instance","type":"execute","command":"send"}"#,
        r#"{"bruhs":1,"nonce":"instance","type":"state","state":{"unknown":true}}"#,
        r#"{"bruhs":1,"nonce":"instance","type":"resize","height":1e999}"#,
    ] {
        assert_eq!(event(body, "instance"), None, "{body}");
    }
}

#[test]
fn rejects_oversized_packets_even_when_the_event_is_small() {
    let mut body = packet(WidgetEvent::Ready);
    body.push_str(&" ".repeat(MAX_WIDGET_STATE_BYTES * 2 - body.len()));
    assert_eq!(event(&body, "instance"), Some(WidgetEvent::Ready));
    body.push(' ');
    assert_eq!(event(&body, "instance"), None);
}

#[test]
fn validates_saved_and_incoming_state_independently_of_packet_size() {
    let mut state = WidgetState {
        scroll_x: f64::NAN,
        ..Default::default()
    };
    assert!(document("<input>", &state, "instance").is_err());
    state.scroll_x = 0.0;
    state.custom = json!("x".repeat(MAX_WIDGET_STATE_BYTES));
    assert!(document("<input>", &state, "instance").is_err());
    let body = packet(WidgetEvent::State { state });
    assert!(body.len() < MAX_WIDGET_STATE_BYTES * 2);
    assert_eq!(event(&body, "instance"), None);
}

#[test]
fn accepts_valid_state_and_proposed_text_and_bounds_height() {
    for value in [
        WidgetEvent::State {
            state: WidgetState {
                custom: json!({"selected": 2}),
                ..Default::default()
            },
        },
        WidgetEvent::Action {
            action: WidgetAction {
                label: "Use selection".into(),
                message: "Second option".into(),
            },
        },
        WidgetEvent::Error {
            message: "Failed to load".into(),
        },
    ] {
        assert_eq!(event(&packet(value.clone()), "instance"), Some(value));
    }
    for (height, expected) in [
        (-1.0, MIN_WIDGET_HEIGHT),
        (240.0, 240.0),
        (1e9, MAX_WIDGET_HEIGHT),
    ] {
        assert_eq!(
            event(&packet(WidgetEvent::Resize { height }), "instance"),
            Some(WidgetEvent::Resize { height: expected })
        );
    }
}

#[test]
fn rejects_blank_drafts_and_oversized_text() {
    for message in [" \n".to_owned(), "é".repeat(MAX_WIDGET_STATE_BYTES / 2 + 1)] {
        let body = packet(WidgetEvent::Action {
            action: WidgetAction {
                label: "Use".into(),
                message,
            },
        });
        assert_eq!(event(&body, "instance"), None);
    }
    let body = packet(WidgetEvent::Error {
        message: "x".repeat(MAX_WIDGET_STATE_BYTES + 1),
    });
    assert_eq!(event(&body, "instance"), None);
}
