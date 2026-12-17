use super::color::Rgb;
use std::collections::BTreeMap;

fn step(base: Rgb, amount: f64) -> Rgb {
    base.mix(base.readable_ink(), amount).rounded()
}

pub(super) fn generate(
    canvas: Rgb,
    accent: Rgb,
    source: impl Fn(&str, Rgb) -> Option<Rgb>,
) -> BTreeMap<&'static str, Rgb> {
    let mut colors = BTreeMap::from([("canvas", canvas), ("accent", accent)]);
    let focus = source("focus", canvas)
        .unwrap_or(accent)
        .contrasting(canvas, 3.);
    colors.insert("focus", focus);
    let mut paint = |role, parent, fallback: Rgb| {
        let value = source(role, parent).unwrap_or(fallback).rounded();
        colors.insert(role, value);
        value
    };

    let panel = step(canvas, 0.04);
    let raised = step(canvas, 0.09);
    let control = step(canvas, 0.14);
    paint("chrome", canvas, canvas);
    let toolbar = paint("toolbar", canvas, canvas);
    let button = paint("toolbarControl", toolbar, control);
    paint("toolbarControlHover", button, step(button, 0.09));
    let border = paint("border", canvas, step(canvas, 0.26));
    paint("toolbarBorder", toolbar, border);
    paint("surface", canvas, panel);
    paint("surfaceRaised", canvas, raised);
    paint("surfaceOverlay", canvas, control);
    let input = paint("input", canvas, raised);
    let secondary = paint("secondary", canvas, control);
    let muted = paint("muted", canvas, panel);
    let code = paint("codeBackground", canvas, raised);

    let sidebar = paint("sidebar", canvas, panel);
    paint("sidebarBorder", sidebar, border);
    paint("sidebarControlSurface", sidebar, step(sidebar, 0.09));
    paint("sidebarRowHover", sidebar, step(sidebar, 0.07));
    paint("sidebarRowActive", sidebar, sidebar.mix(focus, 0.17));
    paint("sidebarRowSelected", sidebar, sidebar.mix(focus, 0.30));

    let terminal = paint("terminalBackground", canvas, canvas);
    paint("terminalCursor", terminal, accent.contrasting(terminal, 3.));
    paint("terminalSelection", terminal, terminal.mix(focus, 0.37));
    paint("terminalScrollbar", terminal, step(terminal, 0.38));
    paint("terminalScrollbarHover", terminal, step(terminal, 0.6));

    let highlight = paint("accentSurface", canvas, canvas.mix(focus, 0.27));
    let message = paint("messageSurface", canvas, panel.mix(focus, 0.11));
    let action = paint("messageAction", canvas, accent.contrasting(canvas, 3.));
    let found = paint("searchMatchBackground", canvas, canvas.mix(focus, 0.36));
    let current = paint("searchMatchActiveBackground", canvas, focus);

    let mut label = |role, background, fallback: Rgb| {
        let value = source(role, background)
            .unwrap_or(fallback)
            .contrasting(background, 4.5);
        colors.insert(role, value);
        value
    };
    let text = label("text", canvas, step(canvas, 0.93));
    let quiet = label("textMuted", canvas, step(canvas, 0.58));
    label("secondaryLabel", canvas, quiet);
    label("iconMuted", canvas, quiet);
    label("mutedForeground", muted, quiet);
    label("placeholder", input, quiet);
    label("toolbarForeground", toolbar, text);
    label("toolbarControlForeground", button, text);
    label("secondaryForeground", secondary, text);
    label("codeForeground", code, text);
    let sidebar_text = label("sidebarForeground", sidebar, text);
    label(
        "sidebarMutedForeground",
        sidebar,
        sidebar.mix(sidebar_text, 0.65),
    );
    label("terminalForeground", terminal, text);
    label("accentForeground", accent, accent.readable_ink());
    label("accentSurfaceForeground", highlight, text);
    label("messageForeground", message, text);
    label("searchMatchForeground", found, text);
    label("searchMatchActiveForeground", current, text);
    let action_text = label("messageActionForeground", action, action.readable_ink());
    let hover = source("messageActionHover", action)
        .filter(|fill| fill.contrast(action_text) >= 4.5)
        .unwrap_or_else(|| action.mix(action_text.readable_ink(), 0.18).rounded());
    colors.insert("messageActionHover", hover);

    let (error, warning) = if canvas.dark() {
        (0xf06b65, 0xe9aa1e)
    } else {
        (0xa03138, 0x7f5707)
    };
    for (role, surface, foreground, default) in [
        ("error", "errorSurface", "errorForeground", Rgb::hex(error)),
        (
            "warning",
            "warningSurface",
            "warningForeground",
            Rgb::hex(warning),
        ),
        ("update", "updateSurface", "updateForeground", accent),
    ] {
        let signal = source(role, canvas)
            .unwrap_or(default)
            .contrasting(canvas, 4.5);
        let background = canvas.mix(signal, 0.13).rounded();
        colors.insert(role, signal);
        colors.insert(surface, background);
        colors.insert(foreground, signal.contrasting(background, 4.5));
    }
    colors
}
