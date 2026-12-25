use super::*;
pub(super) mod custom;
#[cfg(all(test, target_os = "macos"))]
mod tests;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::{
    controls::overlay,
    tokens::{Palette, ThemeFamily, ThemeMode},
};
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
const HALF_GAP: u16 = 4;
const HALF_FRAME: u16 = 54;
const HALF_CHAR_HUNDREDTHS: u16 = 744;
const MARK: u16 = 16;
const CHECK: u16 = 12;
const CARD_GAP: u16 = 8;
const LIBRARY_PADDING: u16 = 12;
const PREVIEW_LINE: f64 = 19.5;
const ANSWER_LINE: u16 = 21;
const PREVIEW_PADDING: u16 = 16;
const BUBBLE_WIDTH: f64 = 250.;
const ADVANCE: f64 = 0.62;
const CARD_RADIUS: u16 = 6;
pub(super) const FRAME_RADIUS: u16 = 8;
const SCHEME_WIDTHS: [u16; 3] = [93, 85, 77];
const SCHEME_WIDTH: u16 = 271;

pub(super) fn height(compact: bool) -> u16 {
    if compact {
        116
    } else {
        84
    }
}

pub(super) fn ring() -> Rgb {
    Rgb::from_hex(appearance::prose().palette.surface[2])
}

fn ringed(view: View<Action>) -> View<Action> {
    parts::framed(view, ring(), CARD_RADIUS)
}

fn heading(view: View<Action>, tools: Vec<View<Action>>) -> View<Action> {
    row(std::iter::once(view).chain(tools))
        .gap(4)
        .center_items()
        .height(30)
}

fn heading_style(label: String) -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            size: 14,
            ..parts::bright()
        },
        leading: true,
        accessibility_label: Some(label),
        ..Default::default()
    }
}

fn half_min(label: &str) -> u16 {
    HALF_FRAME + (HALF_CHAR_HUNDREDTHS * u16::try_from(label.len()).unwrap_or(0)).div_ceil(100)
}

fn half_widths(card: u16, labels: [&str; 2]) -> [u16; 2] {
    let total = card.saturating_sub(2 + 2 * CARD_PADDING + HALF_GAP);
    let [first, second] = labels.map(half_min);
    let first = (total / 2).max(first.min(total.saturating_sub(second)));
    [first, total - first]
}

fn shared(widths: [u16; 2]) -> bool {
    widths[0] == (widths[0] + widths[1]) / 2
}

fn half_style(label: &str, selected: bool, width: u16, name: String) -> (Rgb, ControlStyle) {
    let theme = appearance::theme();
    let palette = appearance::prose().palette;
    let fill = if selected {
        overlay(theme.selection, Rgb::from_hex(palette.accent[4]), 24)
    } else {
        theme.window
    };
    let ink = Rgb::from_hex(palette.text[0]);
    let content = half_min(label) - 2 * CARD_PADDING - 2;
    let style = ControlStyle {
        text: TextStyle {
            size: 12,
            ..parts::bright()
        },
        preserve_svg_color: true,
        svg_size: Some(MARK),
        svg_spacing: 2,
        leading: true,
        text_padding: Some((width.saturating_sub(content).div_ceil(2), 0)),
        accessory: selected.then(|| (parts::tinted(icons::CHECK, ink), CHECK)),
        border: Some(overlay(fill, Rgb::from_hex(palette.text[5]), 50)),
        radius: 6,
        accessibility_label: Some(name),
        ..Default::default()
    };
    (fill, style)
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
    fn view(
        self,
        index: usize,
        (light, dark): (bool, bool),
        width: u16,
        compact: bool,
    ) -> View<Action> {
        let theme = appearance::theme();
        let name = self.family.label();
        let pair = light && dark;
        let fill = if pair { theme.selection } else { theme.window };
        let choose = |mode| act(Change::Preset(self.family, mode));
        let state = |yes| if yes { ", selected" } else { "" };
        let title = button(self.pair, name, choose(None))
            .height(28)
            .background(fill)
            .corner_radius(6)
            .control_style(heading_style(format!(
                "Use {name} for light and dark modes{}",
                state(pair)
            )));
        let copy = button(
            self.duplicate,
            format!("Duplicate {name}"),
            act(Change::Palette(palette::Event::CopyPreset(
                self.family,
                self.duplicate,
            ))),
        )
        .width(30)
        .height(30)
        .background(fill)
        .corner_radius(6)
        .control_style(ControlStyle {
            icon_only: true,
            text: TextStyle {
                foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
                ..theme.secondary
            },
            svg: Some(appearance::icon(icons::PENCIL, "").bytes),
            svg_size: Some(16),
            ..Default::default()
        });
        let heading = heading(title, vec![copy]);
        let widths = if compact {
            [width.saturating_sub(2 + 2 * CARD_PADDING); 2]
        } else {
            half_widths(width, ["Light", "Dark"])
        };
        let half = |mode, label: &str, selected, width| {
            let name = format!("Use {name} for {label} mode{}", state(selected));
            let (fill, style) = half_style(label, selected, width, name);
            let half = button(self.key(Some(mode)), label, choose(Some(mode)));
            let half = if shared(widths) {
                half
            } else {
                half.width(width)
            };
            half.height(HALF)
                .background(fill)
                .corner_radius(6)
                .control_style(ControlStyle {
                    svg: Some(swatch(index, mode)),
                    ..style
                })
        };
        let halves = [
            half(ThemeMode::Light, "Light", light, widths[0]),
            half(ThemeMode::Dark, "Dark", dark, widths[1]),
        ];
        let options = if compact {
            column(halves).gap(HALF_GAP).height(2 * HALF + HALF_GAP)
        } else {
            row(halves).gap(HALF_GAP).height(HALF)
        };
        let view = column([heading, options]).gap(8).padding(CARD_PADDING);
        ringed(view.height(height(compact) - 2).background(fill))
    }
}

fn text_lines(value: &str, size: f64, room: f64) -> u16 {
    let letters = (room - 4.) / (size * ADVANCE);
    voice::wrapped(value, letters.to_u16_saturating())
}

pub(super) fn preview(width: f64) -> View<Action> {
    let theme = appearance::theme();
    const QUESTION: &str = "What changed in this branch?";
    const ANSWER: &str = "Search now remembers recent queries.";
    let room = width - f64::from(2 * PREVIEW_PADDING);
    let bubble_width = room.min(BUBBLE_WIDTH);
    let lines = text_lines(QUESTION, 13., bubble_width - 20.);
    let answer_lines = text_lines(ANSWER, 14., room - 34.);
    let bubble = label("theme-preview-question", QUESTION)
        .exact_height(PREVIEW_LINE * f64::from(lines))
        .control_style(ControlStyle {
            text: parts::bright(),
            wrap_label: lines > 1,
            line_height: Some(PREVIEW_LINE),
            ..Default::default()
        });
    let tall = PREVIEW_LINE * f64::from(lines) + 16.;
    let bubble = column([bubble])
        .padding_xy(10, 8)
        .exact_height(tall)
        .background(appearance::bubble(Rgb::from_hex(
            appearance::prose().palette.surface[2],
        )))
        .corner_radius(12);
    let question = row([spacer(), bubble.width(bubble_width.to_u16_saturating())])
        .gap(0)
        .exact_height(tall);
    let logo = label("theme-preview-mark", "")
        .width(28)
        .height(28)
        .control_style(ControlStyle {
            svg: Some(include_bytes!(
                "../../../../../bruhs-desktop/assets/bruhs.svg"
            )),
            ..Default::default()
        });
    let answer = answer_lines * ANSWER_LINE;
    let response = column([
        label("theme-preview-speaker", "Bruhs")
            .height(ANSWER_LINE)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    size: 14,
                    ..parts::bright()
                },
                line_height: Some(ANSWER_LINE.into()),
                ..Default::default()
            }),
        label("theme-preview-answer", ANSWER)
            .height(answer)
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 14,
                    ..theme.body
                },
                wrap_label: answer_lines > 1,
                line_height: Some(ANSWER_LINE.into()),
                ..Default::default()
            }),
    ])
    .gap(4);
    column([
        question,
        row([logo, response])
            .gap(6)
            .height(ANSWER_LINE + 4 + answer),
    ])
    .gap(12)
    .padding(PREVIEW_PADDING)
    .exact_height(tall + f64::from(12 + ANSWER_LINE + 4 + answer + 32))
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
        let card_width = {
            use bruhs_models::num::{ToFloatLossy, ToIntSaturating};
            let gaps = (columns - 1).to_f64_lossy() * f64::from(CARD_GAP);
            let inner = width - 2. - 2. * f64::from(LIBRARY_PADDING) - gaps;
            (inner / columns.to_f64_lossy()).to_u16_saturating()
        };
        let mut cards: Vec<_> = CARDS
            .into_iter()
            .enumerate()
            .map(|(i, card)| {
                card.view(
                    i,
                    (Some(card.family) == light, Some(card.family) == dark),
                    card_width,
                    compact,
                )
            })
            .collect();
        let pages = custom::append(self, &mut cards, card_width, compact);
        cards.push(palette::add(card_width, height(compact)));
        while !cards.len().is_multiple_of(columns) {
            cards.push(spacer());
        }
        let mut rows = Vec::new();
        while !cards.is_empty() {
            rows.push(
                row(cards.drain(..columns))
                    .gap(CARD_GAP)
                    .height(height(compact)),
            );
        }
        rows.extend(pages);
        column(rows)
            .gap(CARD_GAP)
            .padding(LIBRARY_PADDING)
            .background(theme.surface)
            .corner_radius(FRAME_RADIUS - 1)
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
    pub(super) fn scheme_selector(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let s = parts::style();
        let current = self.layout.themes.options(Field::Scheme).1;
        let raised = Rgb::from_hex(appearance::prose().palette.surface[3]);
        let buttons = SCHEMES
            .into_iter()
            .enumerate()
            .map(|(index, (key, name, icon))| {
                let active = index == current;
                let state = if active { ", selected" } else { "" };
                let ink = if active { s.text } else { s.muted };
                button(key, name, act(Change::Scheme(index)))
                    .height(24)
                    .background(if active { raised } else { s.field })
                    .corner_radius(4)
                    .control_style(ControlStyle {
                        text: TextStyle { size: 13, ..ink },
                        svg: Some(appearance::icon(icon, "").bytes),
                        svg_size: Some(16),
                        svg_spacing: 5,
                        leading: true,
                        text_padding: Some((11, 0)),
                        line_height: Some(20.),
                        border: active.then(|| appearance::surface_ring(raised, 10)),
                        radius: 4,
                        accessibility_label: Some(format!("Use {name} appearance{state}")),
                        ..Default::default()
                    })
            });
        let title = parts::title("theme-scheme-label", "Theme");
        if width < 300. {
            return column([title, column(buttons).gap(4).height(80)])
                .padding(12)
                .height(132)
                .gap(8)
                .background(theme.surface);
        }
        let choices = buttons
            .zip(SCHEME_WIDTHS)
            .map(|(button, width)| button.width(width));
        let choices = row(choices)
            .gap(4)
            .padding(3)
            .height(30)
            .background(s.field);
        let controls = parts::framed(choices, s.field_ring, 8)
            .width(SCHEME_WIDTH)
            .height(32);
        if voice::stacked_width(width).is_some() {
            let inset = |space, view| row([spacer().width(space), view, spacer()]).gap(0);
            column([inset(13, title).height(20), inset(15, controls).height(32)])
                .padding_xy(0, 12)
                .gap(12)
                .height(88)
        } else {
            row([
                spacer().width(13),
                title.width(80),
                spacer(),
                controls,
                spacer().width(15),
            ])
            .gap(0)
            .center_items()
            .padding_xy(0, 12)
            .height(56)
        }
    }
}
