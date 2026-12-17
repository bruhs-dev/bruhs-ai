use super::{appearance, button, change, column, row, Action, Change, ControlStyle, Key, View};
use peel::{WebAppearance, WebOptions, WebSession};

#[derive(Clone, Copy)]
pub(crate) enum Adjust {
    Smaller,
    Larger,
    Reset,
    Appearance,
    Viewport,
}

const MIN: u16 = 50;
const MAX: u16 = 200;

impl Adjust {
    pub(super) fn apply(self, page: &mut WebSession, saved: Option<(u16, u16)>) {
        let WebOptions {
            mut appearance,
            mut zoom_percent,
            mut viewport,
            ..
        } = *page.options();
        match self {
            Self::Smaller => zoom_percent = zoom_percent.saturating_sub(10).max(MIN),
            Self::Larger => zoom_percent = zoom_percent.saturating_add(10).min(MAX),
            Self::Reset => zoom_percent = 100,
            Self::Appearance => {
                appearance = match appearance {
                    WebAppearance::System => WebAppearance::Light,
                    WebAppearance::Light => WebAppearance::Dark,
                    WebAppearance::Dark => WebAppearance::System,
                }
            }
            Self::Viewport => viewport = viewport.is_none().then_some(saved.unwrap_or((390, 844))),
        }
        page.set_display(appearance, zoom_percent, viewport)
            .expect("positive preview dimensions");
    }
}

fn control(key: Key, title: &str, label: &str, adjust: Adjust) -> View<Action> {
    let theme = appearance::theme();
    button(key, title.to_owned(), change(Change::Display(adjust)))
        .height(28)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            accessibility_label: Some(label.into()),
            radius: 4,
            ..appearance::outline(&theme, theme.surface)
        })
}

pub(super) fn toolbar(options: &WebOptions, width: u16) -> View<Action> {
    let percent = options.zoom_percent;
    let zoom = row([
        control("preview-zoom-out", "−", "Zoom out", Adjust::Smaller)
            .enabled(percent > MIN)
            .width(30),
        control(
            "preview-zoom-reset",
            &format!("{percent}%"),
            &format!("Zoom {percent}%, reset to 100%"),
            Adjust::Reset,
        ),
        control("preview-zoom-in", "+", "Zoom in", Adjust::Larger)
            .enabled(percent < MAX)
            .width(30),
    ])
    .gap(4)
    .height(28);
    let (scheme, next) = match options.appearance {
        WebAppearance::System => ("System", "light"),
        WebAppearance::Light => ("Light", "dark"),
        WebAppearance::Dark => ("Dark", "system"),
    };
    let (size, hint) = match options.viewport {
        Some((w, h)) => (format!("{w}×{h}"), "Fill preview"),
        None => ("Fill".to_owned(), "Fit fixed viewport"),
    };
    let modes = row([
        control(
            "preview-appearance",
            scheme,
            &format!("{scheme} appearance, switch to {next}"),
            Adjust::Appearance,
        )
        .width(76),
        control(
            "preview-viewport",
            &size,
            &format!("Viewport {size}, {hint}"),
            Adjust::Viewport,
        ),
    ])
    .gap(4)
    .height(28);
    let bar = if width < 356 {
        column([zoom, modes]).gap(4).height(68)
    } else {
        row([zoom.width(132), modes]).gap(8).height(36)
    };
    bar.padding_xy(8, 4).background(appearance::theme().surface)
}
