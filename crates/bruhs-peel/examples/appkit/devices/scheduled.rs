use super::*;
use objc2_app_kit::{NSButton, NSTextField, NSWindow};

pub(super) fn check(window: &NSWindow, state: &str) {
    let label = |key| {
        control(window, key)
            .downcast::<NSTextField>()
            .expect("conversation label")
            .stringValue()
            .to_string()
    };
    assert_eq!(label("linked-title"), "Build report");
    assert_eq!(label("linked-host"), "Orchard Lab");
    assert_eq!(label("linked-permission"), "Replies enabled");
    for key in ["linked-host", "linked-address", "linked-permission"] {
        let field = control(window, key)
            .downcast::<NSTextField>()
            .expect("shared host details");
        let required = field.cell().expect("label cell").cellSize().width;
        let visible = field
            .bounds()
            .size
            .width
            .min(field.visibleRect().size.width);
        println!("Scheduled metadata {state} {key} visible={visible} required={required}");
        assert!(visible >= required, "{key} clipped at {state}");
    }
    let send = control(window, "linked-send")
        .downcast::<NSButton>()
        .expect("send button");
    assert_eq!(send.title().to_string(), "Send reply");
    let linked = state != "scheduled-reply";
    let back = control(window, "linked-back")
        .downcast::<NSButton>()
        .expect("back button");
    assert_eq!(
        back.title().to_string(),
        if linked {
            "Back to conversations"
        } else {
            "Back to Scheduled tasks"
        }
    );
    if linked {
        assert!(find_control(window, "settings-appearance").is_some());
    }
    let frame = |key| {
        let viewport = control(window, key)
            .downcast::<NSTextView>()
            .expect("text")
            .enclosingScrollView()
            .expect("viewport");
        viewport.convertRect_toView(viewport.bounds(), None)
    };
    let history = frame("linked-history");
    let reply = frame("linked-reply");
    let submit = send.convertRect_toView(send.bounds(), None);
    println!(
        "Scheduled workspace checked {state} history={history:?} editor={reply:?} send={submit:?}"
    );
    assert!(history.origin.y >= reply.origin.y + reply.size.height);
    assert!(reply.origin.y >= submit.origin.y + submit.size.height && submit.origin.y >= 0.);
    assert!(reply.size.height >= 66. && (history.size.width - reply.size.width).abs() < 5.);
    assert!(
        reply.size.width
            > if state == "linked-compact" {
                520.
            } else {
                920.
            }
    );
}
