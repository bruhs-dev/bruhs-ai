use super::*;
use peel::{spacer, Rgb, RowButton, RowCommand, Theme};
use std::{cell::RefCell, collections::HashMap};

pub(super) type Accents = Arc<HashMap<String, u32>>;

const RAIL_ROW: u16 = 38;
const FIRST_RAIL_ROW: u16 = 42;
const MODEL_ROW: u16 = 34;
const MENU_WIDTH: u16 = 82;

#[derive(Clone, Copy)]
pub(super) struct Mark {
    bytes: &'static [u8],
    size: u16,
}

impl Mark {
    pub(super) fn bytes(self) -> &'static [u8] {
        self.bytes
    }
}

pub(super) struct Look {
    pub(super) mark: Mark,
    pub(super) effort: Option<&'static str>,
    pub(super) current: bool,
    pub(super) favorite: bool,
    pub(super) number: usize,
}

pub(super) fn acp_instance(id: &str) -> Option<&str> {
    let rest = id.strip_prefix("acp/")?;
    Some(rest.split_once('/').map_or(rest, |(instance, _)| instance))
}

fn ink(index: usize) -> Rgb {
    Rgb::from_hex(appearance::prose().palette.text[index])
}

fn persimmon() -> Rgb {
    Rgb::from_hex(appearance::prose().palette.accent[3])
}

fn chosen() -> Rgb {
    let palette = appearance::prose().palette;
    appearance::overlay(
        Rgb::from_hex(palette.surface[1]),
        Rgb::from_hex(palette.accent[4]),
        48,
    )
}

fn leak(svg: String) -> &'static [u8] {
    Box::leak(svg.into_bytes().into_boxed_slice())
}

fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn accent_dot(color: u32) -> &'static [u8] {
    thread_local! {
        static DOTS: RefCell<Vec<(u32, Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    let ring = ink(3);
    DOTS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache.iter().find(|(c, r, _)| *c == color && *r == ring) {
            return bytes;
        }
        let fill = hex(Rgb::from_hex(color));
        let bytes = leak(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" viewBox=\"0 0 12 12\"><circle cx=\"6\" cy=\"6\" r=\"5.5\" fill=\"{fill}\" stroke=\"{}\" stroke-opacity=\"0.65\"/></svg>",
            hex(ring)
        ));
        cache.push((color, ring, bytes));
        bytes
    })
}

pub(super) fn tint(svg: &[u8], ink: Rgb) -> String {
    let color = hex(ink);
    let source = String::from_utf8_lossy(svg).replace("currentColor", &color);
    let mut out = String::with_capacity(source.len());
    let mut rest = source.as_str();
    while let Some(at) = rest.find("fill=\"") {
        let (head, tail) = rest.split_at(at + 6);
        out.push_str(head);
        let end = tail.find('"').unwrap_or(tail.len());
        let value = &tail[..end];
        out.push_str(if value == "none" { value } else { &color });
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn tinted(provider: AgentProvider, ink: Rgb) -> &'static [u8] {
    thread_local! {
        static MARKS: RefCell<Vec<(AgentProvider, Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    MARKS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache.iter().find(|(p, c, _)| *p == provider && *c == ink) {
            return bytes;
        }
        let bytes = leak(tint(provider_mark(provider).bytes, ink));
        cache.push((provider, ink, bytes));
        bytes
    })
}

pub(super) fn provider(provider: AgentProvider, accent: Option<u32>, size: u16) -> Mark {
    static ANTIGRAVITY: &[u8] =
        include_bytes!("../../../bruhs-desktop/assets/logos/antigravity-color.svg");
    if let Some(color) = accent {
        return Mark {
            bytes: accent_dot(color),
            size: 12,
        };
    }
    let bytes = match provider {
        AgentProvider::Antigravity => ANTIGRAVITY,
        AgentProvider::Claude => appearance::claude_mark_in_link_color(),
        other => tinted(other, ink(2)),
    };
    Mark { bytes, size }
}

fn favorites(selected: bool) -> Mark {
    let bytes = if selected {
        appearance::tinted_icon(
            bruhs_ui::icons::STAR_FILLED,
            appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707),
        )
    } else {
        appearance::tinted_icon(bruhs_ui::icons::STAR, ink(3))
    };
    Mark { bytes, size: 20 }
}

pub(super) fn tab(tab: &str, selected: bool, accents: &HashMap<String, u32>) -> Mark {
    if tab == browse::FAVORITES {
        return favorites(selected);
    }
    if let Some(instance) = acp_instance(tab) {
        return provider(AgentProvider::Acp, accents.get(instance).copied(), 20);
    }
    let runtime = AgentProvider::ALL
        .into_iter()
        .find(|p| p.as_str() == tab)
        .unwrap_or(AgentProvider::Acp);
    provider(runtime, None, 20)
}

pub(super) fn model(id: &str, accents: &HashMap<String, u32>) -> Mark {
    let accent = acp_instance(id).and_then(|instance| accents.get(instance).copied());
    provider(AgentProvider::for_model(id), accent, 16)
}

fn image(key: peel::Key, mark: Mark, side: u16) -> View<()> {
    label(key, "")
        .control_style(ControlStyle {
            svg: Some(mark.bytes),
            svg_size: Some(mark.size),
            preserve_svg_color: true,
            ..Default::default()
        })
        .width(side)
        .height(side)
}

fn first_rail_row(item: &Item) -> u16 {
    if &*item.label == browse::FAVORITES_LABEL {
        FIRST_RAIL_ROW
    } else {
        RAIL_ROW
    }
}

pub(super) fn rail(rows: Rows, marks: HashMap<u64, Mark>) -> Rows {
    let first = rows.items().first().map(|item| item.id);
    let divided = rows.items().len() > 1;
    let layout = move |item: &Item, _| {
        let opens = divided && Some(item.id) == first;
        let height = if opens { FIRST_RAIL_ROW } else { RAIL_ROW } - 1;
        let bar = spacer().width(3).height(20);
        let bar = if item.emphasized {
            bar.background(persimmon()).corner_radius(2)
        } else {
            bar
        };
        let mut lines = vec![row([
            spacer(),
            marks
                .get(&item.id)
                .map_or_else(|| spacer().width(20), |&mark| image("rail-mark", mark, 20)),
            spacer(),
            bar,
        ])
        .center_items()
        .gap(0)
        .height(height)];
        if opens {
            lines.push(
                row([
                    spacer(),
                    spacer()
                        .width(28)
                        .height(1)
                        .background(appearance::card_ring(
                            appearance::controls().modal_surface(),
                        )),
                    spacer(),
                ])
                .gap(0)
                .height(1),
            );
        }
        column(lines).gap(0)
    };
    let rows = if divided {
        rows.with_variable_cells(RAIL_ROW, first_rail_row, layout)
    } else {
        rows.with_cells(RAIL_ROW, layout)
    };
    rows.with_full_width_cells().with_tooltips()
}

pub(super) fn effort_menu(item: Item, variants: &[(peel::Key, String)], current: &str) -> Item {
    let mut name = format!("{}, effort", item.label);
    let commands = variants
        .iter()
        .map(|&(effort, ref model)| {
            name.push_str(", ");
            name.push_str(effort);
            let label = if model == current {
                name.push_str(" selected");
                format!("✓ {effort}").into()
            } else {
                effort.into()
            };
            RowCommand { key: effort, label }
        })
        .collect::<Vec<_>>();
    item.check_label(name).context_menu(commands)
}

pub(super) struct Inline {
    pub(super) rows: Rows,
    pub(super) min_width: f64,
}

impl Inline {
    pub(super) fn new(items: &[Item], looks: &Arc<HashMap<u64, Look>>) -> Option<Self> {
        const TITLE_AND_INSETS: f64 = 176.;
        const BUTTON_GAP: u16 = 6;
        const CHECK_AND_PADDING: u16 = 26;
        let mut buttons = Vec::<RowButton>::new();
        let mut widest = 0;
        for commands in items.iter().filter_map(|item| item.commands.as_deref()) {
            let mut total = 0;
            for command in commands {
                let key = command.key;
                let width = chip_width(key) + CHECK_AND_PADDING;
                if !buttons.iter().any(|button| button.key == key) {
                    buttons.push(RowButton {
                        key,
                        width,
                        icon: None,
                    });
                }
                total += width + BUTTON_GAP;
            }
            widest = widest.max(total);
        }
        if buttons.is_empty() {
            return None;
        }
        let rows = Rows::with_buttons(items.iter().cloned(), buttons).expect("unique model rows");
        let rows = if cfg!(target_os = "macos") {
            models(rows, Arc::clone(looks))
        } else {
            rows
        };
        Some(Self {
            rows,
            min_width: f64::from(widest) + TITLE_AND_INSETS,
        })
    }
}

fn chip_width(text: &str) -> u16 {
    let chars = u16::try_from(text.chars().count()).unwrap_or(u16::MAX);
    chars.saturating_mul(8).saturating_add(10)
}

fn chip(key: peel::Key, text: &str, fill: Rgb, ink: Rgb, theme: Theme) -> View<()> {
    let mut style = theme.secondary;
    style.foreground = Some(ink);
    label(key, text.to_owned())
        .control_style(ControlStyle {
            text: style,
            centered: true,
            ..Default::default()
        })
        .width(chip_width(text))
        .height(20)
        .background(fill)
        .corner_radius(3)
}

fn model_cell(look: Option<&Look>, item: &Item, theme: Theme, inline: bool) -> View<()> {
    let mut title = theme.body;
    title.foreground = Some(ink(0));
    let mut parts = Vec::new();
    if let Some(look) = look {
        parts.push(image("model-mark", look.mark, 16));
    }
    parts.push(
        label("model-name", item.label.as_ref())
            .flex_basis(if item.commands.is_some() { 56 } else { 0 })
            .control_style(ControlStyle {
                text: title,
                ..Default::default()
            }),
    );
    if let Some(look) = look {
        if let Some(effort) = look.effort.filter(|_| item.commands.is_none()) {
            parts.push(chip(
                "model-effort",
                effort,
                Rgb::from_hex(appearance::prose().palette.surface[2]),
                ink(2),
                theme,
            ));
        }
        if look.current {
            parts.push(image(
                "model-current",
                Mark {
                    bytes: appearance::tinted_icon(bruhs_ui::icons::CHECK, persimmon()),
                    size: 14,
                },
                14,
            ));
        }
        if look.favorite {
            parts.push(image(
                "model-favorite",
                Mark {
                    size: 14,
                    ..favorites(true)
                },
                14,
            ));
        }
        if cfg!(target_os = "macos") && look.number <= 9 && (inline || item.commands.is_none()) {
            parts.push(
                chip(
                    "model-shortcut",
                    &format!("⌘{}", look.number),
                    Rgb::from_hex(appearance::prose().palette.surface[2]),
                    ink(2),
                    theme,
                )
                .width(38)
                .no_shrink(),
            );
        }
        if !inline && item.commands.is_some() {
            let text = match look.effort {
                Some("Extra high") => "XHigh",
                Some(effort) => effort,
                None => "Effort",
            };
            let fill = if look.current {
                chosen()
            } else {
                Rgb::from_hex(appearance::prose().palette.surface[2])
            };
            parts.push(
                chip(
                    "model-effort-menu",
                    &format!("{text} ▾"),
                    fill,
                    ink(0),
                    theme,
                )
                .width(MENU_WIDTH)
                .no_shrink(),
            );
        }
    }
    row(parts).center_items().gap(6).padding_xy(4, 0)
}

pub(super) fn models(rows: Rows, looks: Arc<HashMap<u64, Look>>) -> Rows {
    let inline = !rows.buttons().is_empty();
    let rows = rows.with_cells(MODEL_ROW, move |item, theme| {
        model_cell(looks.get(&item.id), item, theme, inline)
    });
    if inline {
        rows
    } else {
        rows.with_menu_mark(4, MENU_WIDTH)
    }
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
