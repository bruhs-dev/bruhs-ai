use super::{overlay, Controls};
use peel::{button, ControlStyle, Key, Rgb, View};

/// Width of a Bruhs settings switch, including the focus target.
pub const SWITCH_WIDTH: u16 = 36;
const SWITCH_HEIGHT: u16 = 20;
const SWITCH_THUMB: u16 = 16;

impl Controls {
    /// A switch with the accessible name of its accompanying row label.
    pub fn switch<A>(
        &self,
        key: Key,
        name: &str,
        (on, enabled): (bool, bool),
        action: A,
        surface: Rgb,
        field: Rgb,
    ) -> View<A> {
        let palette = self.prose.palette;
        let (track, ring, thumb) = if on {
            let accent = Rgb::from_hex(palette.accent[4]);
            (accent, accent, Rgb::from_hex(palette.surface[0]))
        } else {
            (
                field,
                overlay(
                    surface,
                    if self.theme.dark {
                        Rgb(255, 255, 255)
                    } else {
                        Rgb(0, 0, 0)
                    },
                    24,
                ),
                Rgb::from_hex(palette.text[4]),
            )
        };
        let (track, ring, thumb) = if enabled {
            (track, ring, thumb)
        } else {
            let dim = |color| overlay(surface, color, 60);
            (dim(track), dim(ring), dim(thumb))
        };
        let state = if on { "on" } else { "off" };
        button(key, name, action)
            .control_style(ControlStyle {
                svg: Some(switch_art(on, track, ring, thumb)),
                preserve_svg_color: true,
                svg_size: Some(SWITCH_WIDTH),
                icon_only: true,
                accessibility_label: Some(format!("{name}, {state}")),
                ..Default::default()
            })
            .width(SWITCH_WIDTH)
            .checked(on)
            .enabled(enabled)
    }
}

fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn switch_art(on: bool, track: Rgb, ring: Rgb, thumb: Rgb) -> &'static [u8] {
    use std::cell::RefCell;
    type Art = ((bool, Rgb, Rgb, Rgb), &'static [u8]);
    thread_local! {
        static ART: RefCell<Vec<Art>> = const { RefCell::new(Vec::new()) };
    }
    let key = (on, track, ring, thumb);
    ART.with_borrow_mut(|cache| {
        if let Some(&(_, bytes)) = cache.iter().find(|(k, _)| *k == key) {
            return bytes;
        }
        let side = SWITCH_WIDTH;
        let top = (side - SWITCH_HEIGHT) / 2;
        let radius = SWITCH_THUMB / 2;
        let inset = (SWITCH_HEIGHT - SWITCH_THUMB) / 2;
        let cx = if on {
            SWITCH_WIDTH - inset - radius
        } else {
            inset + radius
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\" viewBox=\"0 0 {side} {side}\"><rect x=\"0.5\" y=\"{y}.5\" width=\"{w}\" height=\"{h}\" rx=\"{r}.5\" fill=\"{fill}\" stroke=\"{stroke}\"/><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{radius}\" fill=\"{knob}\"/></svg>",
            y = top,
            w = SWITCH_WIDTH - 1,
            h = SWITCH_HEIGHT - 1,
            r = SWITCH_HEIGHT / 2 - 1,
            fill = hex(track),
            stroke = hex(ring),
            cy = side / 2,
            knob = hex(thumb),
        );
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((key, bytes));
        bytes
    })
}
