use bruhs_models::logic::rich_response::{
    interactive_host_script, WidgetEvent, WidgetMessage, WidgetState, MAX_WIDGET_HEIGHT,
    MAX_WIDGET_STATE_BYTES, MIN_WIDGET_HEIGHT, WIDGET_PROTOCOL,
};

fn valid_nonce(nonce: &str) -> bool {
    !nonce.is_empty() && nonce.encode_utf16().count() <= 64
}

pub(super) fn theme() -> std::collections::BTreeMap<String, String> {
    let palette = crate::appearance::prose().palette;
    let scheme = if crate::appearance::theme().dark {
        "dark"
    } else {
        "light"
    };
    [
        ("color-scheme".into(), scheme.into()),
        (
            "--bruhs-background".into(),
            format!("#{:06x}", palette.surface[0]),
        ),
        ("--bruhs-text".into(), format!("#{:06x}", palette.text[2])),
        (
            "--bruhs-accent".into(),
            format!("#{:06x}", palette.accent[3]),
        ),
        ("--bruhs-font".into(), "ui-monospace,monospace".into()),
    ]
    .into()
}

pub(super) fn document(html: &str, state: &WidgetState, nonce: &str) -> Result<String, String> {
    if !valid_nonce(nonce) {
        return Err("Invalid widget nonce.".into());
    }
    if html.trim().is_empty() {
        return Err("The interactive response is empty.".into());
    }
    state.validate()?;
    let init = serde_json::json!({
        "bruhs": WIDGET_PROTOCOL,
        "type": "init",
        "state": state,
        "theme": theme(),
    })
    .to_string()
    .replace('<', "\\u003c");
    let host = interactive_host_script(html, nonce);
    Ok(format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; media-src data: blob:; font-src data:; frame-src about:; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; navigate-to 'none'">
<meta name="referrer" content="no-referrer">
<style>html,body{{margin:0;height:100%;overflow:hidden}}iframe{{display:block}}</style>
</head><body>
<script type="application/json" id="widget-init">{init}</script>
<script>
window.ipc = {{postMessage(packet) {{
    if (typeof packet === 'string') window.webkit.messageHandlers.peel.postMessage(packet);
}}}};
{host}
window.addEventListener('peel-request-state', () => window.bruhsHostFlush());
window.bruhsHostInit(JSON.parse(document.getElementById('widget-init').textContent));
</script></body></html>"#
    ))
}

pub(super) fn event(packet: &str, nonce: &str) -> Option<WidgetEvent> {
    if packet.len() > MAX_WIDGET_STATE_BYTES.saturating_mul(2) || !valid_nonce(nonce) {
        return None;
    }
    let packet: WidgetMessage = serde_json::from_str(packet).ok()?;
    if packet.bruhs != WIDGET_PROTOCOL || packet.nonce != nonce {
        return None;
    }
    let valid = match &packet.event {
        WidgetEvent::Ready => true,
        WidgetEvent::Resize { height } => {
            return height.is_finite().then(|| WidgetEvent::Resize {
                height: height.clamp(MIN_WIDGET_HEIGHT, MAX_WIDGET_HEIGHT),
            });
        }
        WidgetEvent::State { state } => state.validate().is_ok(),
        WidgetEvent::Error { message } => message.len() <= MAX_WIDGET_STATE_BYTES,
        WidgetEvent::Action { action } => {
            !action.message.trim().is_empty()
                && action.message.len() <= MAX_WIDGET_STATE_BYTES
                && action.label.len() <= MAX_WIDGET_STATE_BYTES
        }
    };
    valid.then_some(packet.event)
}

#[cfg(test)]
mod tests;
