//! Shared Bruhs controls for Peel. The caller owns actions and selection.

mod field;
mod switch;
pub use field::{composer_growth, EffortIndicator, FieldColors};
pub use switch::SWITCH_WIDTH;
mod language_picker;
pub use language_picker::LanguagePicker;

use crate::{text::Prose, tokens};
use peel::{button, column, label, row, spacer, ControlStyle, Key, Rgb, TextStyle, View};

const KEYCAP_TEXT_TOP_INSET: u16 = 2;
const KEYCAP_LINE_HEIGHT: u16 = 18;
const KEYCAP_MODIFIER_TEXT: u16 = 10;
const KBD_HEIGHT: u16 = 18;
const KBD_TEXT_SIZE: u16 = 11;
const KBD_TEXT_TOP_INSET: u16 = 1;
const KBD_CHAR_WIDTH: u16 = 7;
const KBD_PADDING: u16 = 7;
const SMALL_HEIGHT: u16 = 28;
const SMALL_TEXT: u16 = 12;
const SMALL_ICON: u16 = 12;
const SMALL_ICON_GAP: u16 = 6;
/// Extra space needed for a six-point gap after AppKit's built-in title inset.
pub const SMALL_SVG_SPACING: u16 = SMALL_ICON_GAP - 2;
const SMALL_ICON_ONLY: u16 = 15;
const SMALL_PADDING: u16 = 9;
const SEGMENT_LINE: f64 = 20.;

#[derive(Clone, Copy)]
pub struct Controls {
    pub prose: Prose,
    pub theme: peel::Theme,
    pub small: TextStyle,
}

#[derive(Clone, Copy)]
pub enum ButtonStyle {
    Ghost,
    Outline,
    Soft,
    /// The page's call to action: persimmon fill under the darkest tone.
    Primary,
}

fn framed_panel<A>(content: View<A>, fill: Rgb, border: Rgb, radius: u16) -> View<A> {
    column([content
        .background(fill)
        .corner_radius(radius.saturating_sub(1))])
    .padding(1)
    .background(border)
    .corner_radius(radius)
}

impl Controls {
    pub fn modal_backdrop(&self) -> (Rgb, u8) {
        let alpha = (255 * u16::from(tokens::DIALOG_OVERLAY_PERCENT) + 50) / 100;
        (
            self.theme.window,
            u8::try_from(alpha).expect("opacity must be a percentage"),
        )
    }

    pub fn modal_surface(&self) -> Rgb {
        Rgb::from_hex(self.prose.palette.surface[2])
    }

    /// Wrap modal content in the themed card and its one-point border.
    pub fn modal_panel<A>(&self, content: View<A>, ring: Option<Rgb>) -> View<A> {
        let fill = self.modal_surface();
        framed_panel(
            content,
            fill,
            self.modal_ring(fill, ring),
            tokens::DIALOG_RADIUS,
        )
    }

    /// The one-point modal border over `fill`: the theme's ring ink, or
    /// white in dark and black in light themes, at 20%.
    pub fn modal_ring(&self, fill: Rgb, ring: Option<Rgb>) -> Rgb {
        let ink = ring.unwrap_or(if self.theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        });
        overlay(fill, ink, 20)
    }

    /// Width of [`Self::keycap`] for `text`: a 24-point square for one
    /// character, wider for named keys at 8.5 points a character.
    pub fn keycap_width(text: &str) -> u16 {
        let chars = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
        (chars.saturating_mul(17).saturating_add(31) / 2).max(24)
    }

    /// One key of a shortcut, as Settings → Keybindings draws it: the card
    /// tone with the card ring, medium text, 24 points tall. Modifier
    /// symbols take a smaller size so they match the letters beside them.
    pub fn keycap<A>(&self, key: Key, text: &str) -> View<A> {
        let p = self.prose.palette;
        let fill = Rgb::from_hex(p.surface[2]);
        let ink = if self.theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let modifier = matches!(text, "⌘" | "⇧" | "⌥" | "⌃");
        let cap = label(key, text).control_style(ControlStyle {
            text: TextStyle {
                size: if modifier { KEYCAP_MODIFIER_TEXT } else { 14 },
                foreground: Some(Rgb::from_hex(p.text[1])),
                ..self.small
            },
            centered: true,
            ..Default::default()
        });
        let cap = column([
            spacer().height(KEYCAP_TEXT_TOP_INSET + u16::from(!modifier)),
            cap.height(KEYCAP_LINE_HEIGHT),
        ])
        .gap(0);
        framed_panel(cap, fill, overlay(fill, ink, 10), 4)
            .width(Self::keycap_width(text))
            .height(24)
    }

    /// Width of [`Self::kbd`] for `text`.
    pub fn kbd_width(text: &str) -> u16 {
        let chars = u16::try_from(text.chars().count()).unwrap_or(u16::MAX / KBD_CHAR_WIDTH);
        (chars * KBD_CHAR_WIDTH + 2 * KBD_PADDING).max(KBD_HEIGHT)
    }

    /// An inline shortcut hint, smaller than [`Self::keycap`]: the card
    /// tone, the card ring and 11-point text.
    pub fn kbd<A>(&self, key: Key, text: &str) -> View<A> {
        let p = self.prose.palette;
        let fill = Rgb::from_hex(p.surface[2]);
        let ink = if self.theme.dark {
            Rgb(255, 255, 255)
        } else {
            Rgb(0, 0, 0)
        };
        let hint = label(key, text).control_style(ControlStyle {
            text: TextStyle {
                size: KBD_TEXT_SIZE,
                foreground: Some(Rgb::from_hex(p.text[0])),
                ..self.small
            },
            centered: true,
            ..Default::default()
        });
        let hint = column([
            spacer().height(KBD_TEXT_TOP_INSET),
            hint.height(KBD_HEIGHT - 2 - KBD_TEXT_TOP_INSET),
        ])
        .gap(0);
        framed_panel(hint, fill, overlay(fill, ink, 10), 4)
            .width(Self::kbd_width(text))
            .height(KBD_HEIGHT)
    }

    pub fn date_picker_panel<A>(&self, content: View<A>) -> View<A> {
        framed_panel(
            content,
            self.theme.surface,
            Rgb::from_hex(self.prose.palette.surface[3]),
            8,
        )
    }

    pub fn button<A>(
        &self,
        key: Key,
        title: &str,
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        self.icon_button(key, title, None, action, variant, surface)
    }

    /// A [`Self::button`] with a 14-point icon before its title.
    pub fn icon_button<A>(
        &self,
        key: Key,
        title: &str,
        icon: Option<&'static [u8]>,
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        let (foreground, fill, border) = self.variant(variant, surface);
        let control = button(key, title, action).control_style(ControlStyle {
            text: TextStyle {
                font: self.prose.strong,
                foreground: Some(foreground),
                ..self.prose.body
            },
            radius: 8,
            border,
            svg: icon,
            svg_size: icon.map(|_| 14),
            svg_spacing: 6,
            ..Default::default()
        });
        match fill {
            Some(color) => control.background(color).corner_radius(8),
            None => control,
        }
    }

    /// Width of [`Self::small_button`] for `title`: its 12-point mono
    /// characters, an optional 12-point icon and its 6-point gap, and the
    /// 8-point padding inside a one-point ring on each side.
    pub fn small_width(title: &str, icon: bool) -> u16 {
        Self::small_width_with_icon(title, if icon { SMALL_ICON } else { 0 })
    }

    /// Width of [`Self::small_button_with_icon`] for `title` and an icon of
    /// `size` points. Zero leaves out the icon and its gap.
    pub fn small_width_with_icon(title: &str, size: u16) -> u16 {
        let chars = u16::try_from(title.chars().count()).unwrap_or(u16::MAX / 8);
        let ink = chars.saturating_mul(31) / 4;
        ink.saturating_add(18)
            .saturating_add(if size > 0 { size + SMALL_ICON_GAP } else { 0 })
    }

    /// The desktop's small button: 28 points tall, 12-point medium text and
    /// an optional 12-point icon before the title.
    pub fn small_button<A>(
        &self,
        key: Key,
        title: &str,
        icon: Option<&'static [u8]>,
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        let icon = icon.map(|icon| (icon, SMALL_ICON));
        self.small_live(key, title, icon, action, variant, surface)
    }

    /// A [`Self::small_button`] whose icon is `size` points, for desktop
    /// buttons that draw one larger than 12 points.
    pub fn small_button_with_icon<A>(
        &self,
        key: Key,
        title: &str,
        (icon, size): (&'static [u8], u16),
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        self.small_live(key, title, Some((icon, size)), action, variant, surface)
    }

    fn small_live<A>(
        &self,
        key: Key,
        title: &str,
        icon: Option<(&'static [u8], u16)>,
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        let control = self.small(key, title, icon, action, self.variant(variant, surface));
        let palette = self.prose.palette;
        match variant {
            ButtonStyle::Primary => control.hover_background(Rgb::from_hex(palette.accent[3])),
            ButtonStyle::Ghost => control
                .background(surface)
                .corner_radius(8)
                .hover_background(overlay(surface, Rgb::from_hex(palette.text[0]), 10)),
            _ => control,
        }
    }

    /// A disabled [`Self::small_button`] without an icon, which takes no
    /// input. Its fill fades 40% toward `surface`; its ink fades 10% and its
    /// ring 40% toward what they sit on, the fill or else `surface`.
    pub fn small_button_disabled<A>(
        &self,
        key: Key,
        title: &str,
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        let (foreground, fill, border) = self.variant(variant, surface);
        let fill = fill.map(|color| overlay(surface, color, 60));
        let under = fill.unwrap_or(surface);
        self.small(
            key,
            title,
            None,
            action,
            (
                overlay(under, foreground, 90),
                fill,
                border.map(|color| overlay(under, color, 60)),
            ),
        )
        .enabled(false)
    }

    fn small<A>(
        &self,
        key: Key,
        title: &str,
        icon: Option<(&'static [u8], u16)>,
        action: A,
        (foreground, fill, border): (Rgb, Option<Rgb>, Option<Rgb>),
    ) -> View<A> {
        let control = button(key, title, action)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(foreground),
                    size: SMALL_TEXT,
                    ..self.small
                },
                radius: 8,
                border,
                svg: icon.map(|(bytes, _)| bytes),
                svg_size: icon.map(|(_, size)| size),
                svg_spacing: SMALL_SVG_SPACING,
                leading: icon.is_some(),
                text_padding: icon.map(|_| (SMALL_PADDING, 0)),
                ..Default::default()
            })
            .width(Self::small_width_with_icon(
                title,
                icon.map_or(0, |(_, size)| size),
            ))
            .height(SMALL_HEIGHT);
        match fill {
            Some(color) => control.background(color).corner_radius(8),
            None => control,
        }
    }

    /// A square small button showing only `icon`, in the muted third text
    /// tone, where the host draws icons; elsewhere `title` names it in a
    /// text-sized button.
    pub fn small_icon<A>(
        &self,
        key: Key,
        title: &str,
        icon: &'static [u8],
        action: A,
        variant: ButtonStyle,
        surface: Rgb,
    ) -> View<A> {
        let (_, fill, border) = self.variant(variant, surface);
        let ink = Rgb::from_hex(self.prose.palette.text[2]);
        let control = button(key, title, action)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(ink),
                    size: SMALL_TEXT,
                    ..self.small
                },
                radius: 8,
                border,
                svg_size: Some(SMALL_ICON_ONLY),
                accessibility_label: Some(title.to_owned()),
                ..Default::default()
            })
            .height(SMALL_HEIGHT)
            .width(Self::small_width(title, false))
            .icon(icon);
        match fill {
            Some(color) => control.background(color).corner_radius(8),
            None => control,
        }
    }

    fn variant(&self, variant: ButtonStyle, surface: Rgb) -> (Rgb, Option<Rgb>, Option<Rgb>) {
        let p = self.prose.palette;
        let ink = Rgb::from_hex(p.text[0]);
        match variant {
            ButtonStyle::Ghost => (ink, None, None),
            ButtonStyle::Outline => {
                let ink = field::readable(ink, surface, 4.5);
                (ink, None, Some(overlay(surface, ink, 15)))
            }
            ButtonStyle::Soft => {
                let tint = overlay(
                    surface,
                    Rgb::from_hex(p.accent[4]),
                    if self.theme.dark { 16 } else { 14 },
                );
                (
                    Rgb::from_hex(p.accent[1]),
                    Some(tint),
                    Some(overlay(tint, Rgb::from_hex(p.accent[3]), 20)),
                )
            }
            ButtonStyle::Primary => {
                let fill = Rgb::from_hex(p.accent[4]);
                (Rgb::from_hex(p.surface[0]), Some(fill), Some(fill))
            }
        }
    }

    /// Style an icon toggle in the window header. Keep the full hit target
    /// while spacing the visible highlights four points apart.
    pub fn header_toggle<A>(&self, button: View<A>, active: bool) -> View<A> {
        let surface = self.theme.window;
        let palette = self.prose.palette;
        let ink = Rgb::from_hex(palette.text[0]);
        let button = button
            .background_inset(2)
            .corner_radius(tokens::SEGMENT_RADIUS)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(if active {
                        ink
                    } else {
                        Rgb::from_hex(palette.text[3])
                    }),
                    ..self.theme.body
                },
                ..Default::default()
            });
        if active {
            button.background(overlay(
                surface,
                Rgb::from_hex(palette.accent[4]),
                if self.theme.dark { 24 } else { 18 },
            ))
        } else {
            button
                .background(surface)
                .hover_background(overlay(surface, ink, 10))
        }
    }

    /// A sidebar action with a leading Bruhs icon and optional selection fill.
    pub fn sidebar_action<A>(
        &self,
        key: Key,
        title: impl Into<peel::Caption>,
        icon: &str,
        action: A,
        selected: bool,
    ) -> View<A> {
        let item = button(key, title, action)
            .height(tokens::CONTROL_HEIGHT)
            .control_style(ControlStyle {
                text: self.theme.body,
                leading: true,
                svg: Some(crate::icons::load(icon).expect("embedded Bruhs icon")),
                svg_spacing: 8,
                text_padding: Some((8, 0)),
                ..Default::default()
            });
        if selected {
            item.background(self.theme.selection).corner_radius(7)
        } else {
            item
        }
    }

    /// A compact choice in a group which may wrap onto more than one row.
    pub fn choice<A>(
        &self,
        (group, purpose): (Key, &str),
        key: Key,
        title: &str,
        action: A,
        selected: bool,
    ) -> View<A> {
        let choice = button(key, title, action)
            .radio_group(group, selected)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: if selected {
                        self.theme.heading.foreground
                    } else {
                        self.theme.body.foreground
                    },
                    ..self.small
                },
                accessibility_label: Some(if selected {
                    format!("{purpose}, {title}, selected")
                } else {
                    format!("{purpose}, {title}")
                }),
                ..Default::default()
            });
        if selected {
            choice.background(self.theme.selection).corner_radius(6)
        } else {
            choice
        }
    }

    /// One persistent group key and one stable key per mutually exclusive choice.
    pub fn segmented<A, const N: usize>(
        &self,
        group: Key,
        surface: Rgb,
        choices: [(Key, &str, A, bool); N],
    ) -> View<A> {
        self.segmented_items(group, surface, choices, false)
    }

    /// Width of [`Self::segmented_fit`] for `titles`.
    pub fn segmented_fit_width(titles: &[&str]) -> u16 {
        let items: u16 = titles.iter().map(|title| Self::segment_width(title)).sum();
        let gaps = u16::try_from(titles.len().saturating_sub(1)).unwrap_or(0) * 4;
        items + gaps + 2 * tokens::SEGMENT_INSET + 2
    }

    fn segment_width(title: &str) -> u16 {
        u16::try_from(title.chars().count()).unwrap_or(u16::MAX / 8) * 8 + 23
    }

    /// A [`Self::segmented`] whose choices take their titles' width.
    pub fn segmented_fit<A, const N: usize>(
        &self,
        group: Key,
        surface: Rgb,
        choices: [(Key, &str, A, bool); N],
    ) -> View<A> {
        let titles = choices.each_ref().map(|choice| choice.1);
        self.segmented_items(group, surface, choices, true)
            .width(Self::segmented_fit_width(&titles))
    }

    fn segmented_items<A, const N: usize>(
        &self,
        group: Key,
        surface: Rgb,
        choices: [(Key, &str, A, bool); N],
        fit: bool,
    ) -> View<A> {
        let p = self.prose.palette;
        let ink = Rgb::from_hex(p.text[0]);
        let track = overlay(surface, ink, if self.theme.dark { 5 } else { 4 });
        let items = choices.map(|(key, title, action, selected)| {
            let width = Self::segment_width(title);
            let raised = Rgb::from_hex(p.surface[3]);
            let choice = button(key, title, action)
                .radio_group(group, selected)
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: self.prose.strong,
                        foreground: Some(if selected {
                            ink
                        } else {
                            Rgb::from_hex(p.text[3])
                        }),
                        ..self.prose.body
                    },
                    border: selected.then(|| overlay(raised, ink, 10)),
                    radius: tokens::TAB_RADIUS,
                    line_height: Some(SEGMENT_LINE),
                    ..Default::default()
                })
                .fill_height();
            let choice = if fit { choice.width(width) } else { choice };
            if selected {
                choice.background(raised).corner_radius(tokens::TAB_RADIUS)
            } else {
                choice
            }
        });
        column([row(items)
            .padding(tokens::SEGMENT_INSET)
            .gap(4)
            .background(track)
            .corner_radius(tokens::SEGMENT_RADIUS - 1)])
        .height(tokens::CONTROL_HEIGHT)
        .padding(1)
        .background(overlay(track, ink, 10))
        .corner_radius(tokens::SEGMENT_RADIUS)
    }

    /// A centered heading with optional supporting text and an action of its own width.
    pub fn empty_state<A>(
        &self,
        heading: (Key, &str),
        description: Option<(Key, &str)>,
        action: Option<View<A>>,
    ) -> View<A> {
        let line = |(key, title): (Key, &str), primary| {
            label(key, title).height(20).control_style(ControlStyle {
                centered: true,
                text: TextStyle {
                    font: if primary {
                        self.prose.strong
                    } else {
                        self.prose.code
                    },
                    foreground: Some(Rgb::from_hex(
                        self.prose.palette.text[if primary { 0 } else { 3 }],
                    )),
                    ..self.prose.body
                },
                ..Default::default()
            })
        };
        let title = line(heading, true);
        let description = description
            .filter(|(_, text)| !text.is_empty())
            .map(|text| line(text, false));
        column(std::iter::once(title).chain(description).chain(action))
            .gap(tokens::EMPTY_STATE_GAP)
            .center_items()
    }
}

/// Composite a translucent theme color over an opaque native surface.
pub fn overlay(Rgb(r, g, b): Rgb, Rgb(x, y, z): Rgb, percent: u8) -> Rgb {
    let alpha = u16::from(percent.min(100));
    let blend = |a, b| {
        u8::try_from((u16::from(a) * (100 - alpha) + u16::from(b) * alpha + 50) / 100)
            .expect("a weighted average of two channels fits u8")
    };
    Rgb(blend(r, x), blend(g, y), blend(b, z))
}
