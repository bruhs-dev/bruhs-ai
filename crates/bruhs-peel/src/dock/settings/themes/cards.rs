use super::*;
pub(super) mod custom;
#[cfg(all(test, target_os = "macos"))]
mod tests;
use bruhs_ui::tokens::{Palette, ThemeFamily, ThemeMode};
use std::sync::OnceLock;

#[derive(Clone, Copy)]
struct Card {
    family: ThemeFamily,
    pair: Key,
    duplicate: Key,
    light: Key,
    dark: Key,
}

macro_rules! card {
    ($family:ident) => {
        Card {
            family: ThemeFamily::$family,
            duplicate: concat!("settings-theme-copy-", stringify!($family)),
            pair: concat!("settings-theme-", stringify!($family)),
            light: concat!("settings-theme-", stringify!($family), "-Light"),
            dark: concat!("settings-theme-", stringify!($family), "-Dark"),
        }
    };
}

const CARDS: [Card; 5] = [
    card!(Bruhs),
    card!(Grove),
    card!(Ocean),
    card!(Ember),
    card!(Iris),
];

const CARD_PADDING: u16 = 8;
const HALF: u16 = 28;
const SCHEME_WIDTHS: [u16; 3] = [93, 85, 78];

pub(super) fn height(compact: bool) -> u16 {
    if compact {
        116
    } else {
        84
    }
}

pub(super) fn ringed(view: View<Action>, fill: Rgb) -> View<Action> {
    parts::framed(view, appearance::card_ring(fill), 8)
}

fn disc(palette: &Palette) -> Vec<u8> {
    let edge = palette.surface[4];
    let start = palette.surface[0];
    let end = palette.accent[4];
    format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><defs><linearGradient id="g" x1="0" y1="1" x2="0.72" y2="0"><stop offset="10%" stop-color="#{start:06x}"/><stop offset="94%" stop-color="#{end:06x}"/></linearGradient></defs><circle cx="8" cy="8" r="7.5" fill="url(#g)" stroke="#{edge:06x}"/></svg>"##).into_bytes()
}

fn swatch(index: usize, mode: ThemeMode) -> &'static [u8] {
    static DISCS: OnceLock<[[Vec<u8>; 2]; 5]> = OnceLock::new();
    let discs = DISCS.get_or_init(|| {
        CARDS.map(|card| {
            [ThemeMode::Light, ThemeMode::Dark].map(|mode| disc(card.family.palette(mode)))
        })
    });
    &discs[index][usize::from(mode == ThemeMode::Dark)]
}

impl Card {
    fn key(self, mode: Option<ThemeMode>) -> Key {
        match mode {
            Some(ThemeMode::Light) => self.light,
            Some(ThemeMode::Dark) => self.dark,
            None => self.pair,
        }
    }
    fn view(self, index: usize, light: bool, dark: bool, compact: bool) -> View<Action> {
        let theme = appearance::theme();
        let name = self.family.label();
        let pair = light && dark;
        let fill = if pair { theme.selection } else { theme.window };
        let choose = |mode| act(Change::Preset(self.family, mode));
        let state = |yes| if yes { ", selected" } else { "" };
        let heading = button(
            self.pair,
            if pair {
                format!("{name}  ✓")
            } else {
                name.to_owned()
            },
            choose(None),
        )
        .height(28)
        .background(fill)
        .corner_radius(6)
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::medium(),
                size: 13,
                ..theme.body
            },
            leading: true,
            text_padding: Some((6, 0)),
            accessibility_label: Some(format!(
                "Use {name} for light and dark modes{}",
                state(pair)
            )),
            ..Default::default()
        });
        let copy = button(
            self.duplicate,
            format!("Duplicate {name}"),
            act(Change::Palette(palette::Event::CopyPreset(
                self.family,
                self.duplicate,
            ))),
        )
        .width(26)
        .height(26)
        .background(fill)
        .corner_radius(6)
        .control_style(ControlStyle {
            icon_only: true,
            text: theme.secondary,
            svg: Some(appearance::icon(icons::PENCIL, "").bytes),
            svg_size: Some(16),
            ..Default::default()
        });
        let heading = row([heading, copy]).gap(4).center_items().height(28);
        let half = |mode, label: &str, selected| {
            let fill = if selected {
                theme.selection
            } else {
                theme.window
            };
            button(
                self.key(Some(mode)),
                if selected {
                    format!("{label} ✓")
                } else {
                    label.to_owned()
                },
                choose(Some(mode)),
            )
            .height(HALF)
            .background(fill)
            .corner_radius(6)
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 12,
                    ..theme.body
                },
                svg: Some(swatch(index, mode)),
                svg_size: Some(16),
                preserve_svg_color: true,
                svg_spacing: 4,
                leading: true,
                text_padding: Some((12, 0)),
                border: Some(appearance::card_ring(fill)),
                radius: 6,
                accessibility_label: Some(format!(
                    "Use {name} for {label} mode{}",
                    state(selected)
                )),
                ..Default::default()
            })
        };
        let halves = [
            half(ThemeMode::Light, "Light", light),
            half(ThemeMode::Dark, "Dark", dark),
        ];
        let options = if compact {
            column(halves).gap(4).height(2 * HALF + 4)
        } else {
            row(halves).gap(4).height(HALF)
        };
        let view = column([heading, options]).gap(10).padding(CARD_PADDING);
        ringed(view.height(height(compact) - 2).background(fill), fill)
    }
}

pub(super) fn preview(width: f64) -> View<Action> {
    let theme = appearance::theme();
    let small = width < 356.;
    let bubble = label("theme-preview-question", "What changed in this branch?")
        .height(if small { 42 } else { 22 })
        .control_style(ControlStyle {
            text: theme.body,
            wrap_label: small,
            line_height: Some(if small { 21. } else { 22. }),
            ..Default::default()
        });
    let bubble = column([bubble])
        .padding_xy(12, 7)
        .height(if small { 56 } else { 36 })
        .background(appearance::bubble(Rgb::from_hex(
            appearance::prose().palette.surface[2],
        )))
        .corner_radius(12);
    let question = if small {
        bubble
    } else {
        row([spacer(), bubble.width(254)]).gap(0).height(36)
    };
    let logo = label("theme-preview-mark", "")
        .width(28)
        .height(28)
        .control_style(ControlStyle {
            svg: Some(include_bytes!(
                "../../../../../bruhs-desktop/assets/bruhs.svg"
            )),
            ..Default::default()
        });
    let response = column([
        label("theme-preview-speaker", "Bruhs")
            .height(20)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    ..theme.body
                },
                ..Default::default()
            }),
        label(
            "theme-preview-answer",
            "Search now remembers recent queries.",
        )
        .height(if small { 56 } else { 24 })
        .control_style(ControlStyle {
            text: theme.body,
            wrap_label: true,
            ..Default::default()
        }),
    ])
    .gap(2);
    column([
        question,
        row([logo, response])
            .gap(8)
            .height(if small { 78 } else { 46 }),
    ])
    .gap(12)
    .padding(16)
    .height(if small { 178 } else { 126 })
    .background(theme.window)
}

impl Sidebar {
    pub(super) fn cards(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let choices = &self.layout.themes;
        let active = |field| ThemeFamily::ALL.get(choices.options(field).1).copied();
        let light = active(Field::Light);
        let dark = active(Field::Dark);
        let installed = !choices.installed().is_empty();
        let columns = if width >= if installed { 805. } else { 628. } {
            3
        } else if width >= if installed { 542. } else { 424. } {
            2
        } else {
            1
        };
        let compact = width < if installed { 279. } else { 212. };
        let mut cards: Vec<_> = CARDS
            .into_iter()
            .enumerate()
            .map(|(i, card)| {
                card.view(
                    i,
                    Some(card.family) == light,
                    Some(card.family) == dark,
                    compact,
                )
            })
            .collect();
        let pages = custom::append(self, &mut cards, compact);
        cards.push(palette::actions());
        while !cards.len().is_multiple_of(columns) {
            cards.push(spacer());
        }
        let mut rows = Vec::new();
        while !cards.is_empty() {
            rows.push(row(cards.drain(..columns)).gap(8).height(height(compact)));
        }
        rows.extend(pages);
        column(rows)
            .gap(8)
            .padding(12)
            .background(theme.surface)
            .corner_radius(9)
    }

    pub(super) fn select_preset(
        &mut self,
        family: ThemeFamily,
        mode: Option<ThemeMode>,
        cx: &mut Context<Action>,
    ) {
        let Some(index) = ThemeFamily::ALL.iter().position(|f| *f == family) else {
            return;
        };
        let Some(card) = CARDS.into_iter().find(|c| c.family == family) else {
            return;
        };
        for (target, field) in [
            (ThemeMode::Light, Field::Light),
            (ThemeMode::Dark, Field::Dark),
        ] {
            if mode.is_none_or(|m| m == target) {
                let _ = self.layout.themes.select(field, index);
            }
        }
        self.dock.settings.choosing_theme = None;
        self.apply_theme(cx);
        cx.focus(card.key(mode));
    }
}

pub(super) const SCHEMES: [(Key, &str, &str); 3] = [
    ("settings-scheme-system", "System", icons::MONITOR),
    ("settings-scheme-light", "Light", icons::SUN),
    ("settings-scheme-dark", "Dark", icons::MOON),
];

impl Sidebar {
    pub(super) fn scheme_selector(
        &self,
        width: f64,
        families: Option<View<Action>>,
    ) -> View<Action> {
        let theme = appearance::theme();
        let current = self.layout.themes.options(Field::Scheme).1;
        let choice = SCHEMES[current].1;
        let color = Rgb::from_hex(appearance::prose().palette.surface[2]);
        let buttons = SCHEMES
            .into_iter()
            .enumerate()
            .map(|(index, (key, name, icon))| {
                let active = index == current;
                let state = if active { ", selected" } else { "" };
                button(key, name, act(Change::Scheme(index)))
                    .height(28)
                    .background(if active {
                        Rgb::from_hex(appearance::prose().palette.surface[3])
                    } else {
                        color
                    })
                    .corner_radius(5)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: 13,
                            ..if active { theme.body } else { theme.secondary }
                        },
                        svg: Some(appearance::icon(icon, "").bytes),
                        svg_size: Some(16),
                        svg_spacing: 5,
                        leading: true,
                        text_padding: Some((11, 0)),
                        accessibility_label: Some(format!("Use {name} appearance{state}")),
                        ..Default::default()
                    })
            });
        let title = row([
            parts::title("theme-scheme-label", "Theme"),
            button("theme-scheme", choice, act(Change::Open(Field::Scheme)))
                .height(24)
                .width(26)
                .background(theme.surface)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    icon_only: true,
                    svg: Some(appearance::icon(icons::CHEVRON_DOWN, "").bytes),
                    svg_size: Some(12),
                    accessibility_label: Some(format!("Color scheme, {choice}")),
                    ..Default::default()
                }),
        ])
        .gap(0)
        .center_items()
        .height(26)
        .width(82);
        if width < 300. {
            return column([title, column(buttons).gap(4).height(92)])
                .padding(12)
                .height(150)
                .gap(8);
        }
        let controls = row(buttons
            .zip(SCHEME_WIDTHS)
            .map(|(button, width)| button.width(width)))
        .gap(4)
        .padding(3)
        .height(34)
        .background(color)
        .corner_radius(8);
        if width < 610. {
            column([title, controls.width(270)])
                .padding_xy(14, 10)
                .gap(8)
                .height(88)
        } else {
            row([title, families.unwrap_or_else(spacer), controls.width(270)])
                .gap(8)
                .center_items()
                .padding_xy(14, 11)
                .height(56)
        }
    }
}
