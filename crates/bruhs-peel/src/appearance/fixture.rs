use super::*;
use bruhs_ui::controls::ButtonStyle;
use peel::{column, heading, label, row, App, Context, ControlStyle, Key, View};

/// Shared model for the CPU reference and native control probe.
pub fn reference_controls(light: bool) -> impl App<Action = Key> {
    Fixture {
        palette: Desktop {
            mode: if light {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            family: ThemeFamily::Bruhs,
        },
        active: "day",
        saved: false,
        cancelled: false,
    }
}

struct Fixture {
    palette: Desktop,
    active: Key,
    saved: bool,
    cancelled: bool,
}

impl App for Fixture {
    type Action = Key;

    fn theme(&self) -> Option<Theme> {
        let _appearance = self.palette.enter();
        Some(theme())
    }

    fn view(&self) -> View<Key> {
        let _appearance = self.palette.enter();
        let c = controls();
        let surface = c.theme.window;
        let btn = |key, title, kind| c.button(key, title, key, kind, surface);
        column([
            heading("heading", "Calendar").height(28),
            label("caption", "View")
                .control_style(ControlStyle {
                    text: c.small,
                    ..Default::default()
                })
                .height(18),
            c.segmented(
                "modes",
                surface,
                [("day", "Day"), ("week", "Week"), ("month", "Month")]
                    .map(|(key, title)| (key, title, key, self.active == key)),
            ),
            row([
                btn("reset", "Reset", ButtonStyle::Ghost),
                btn(
                    "cancel",
                    if self.active == "month" {
                        "キャンセル"
                    } else {
                        "Cancel"
                    },
                    ButtonStyle::Outline,
                ),
                if self.cancelled {
                    peel::spacer()
                } else {
                    btn(
                        "save",
                        if self.saved { "Saved" } else { "Save" },
                        ButtonStyle::Soft,
                    )
                    .enabled(!self.saved)
                },
            ])
            .height(32)
            .gap(10),
        ])
        .padding(20)
        .gap(10)
    }

    fn update(&mut self, key: Key, cx: &mut Context<Key>) {
        self.cancelled = key == "cancel";
        match key {
            "reset" | "cancel" => {
                self.active = "day";
                self.saved = false;
            }
            "save" => {
                self.saved = true;
                cx.focus("reset");
            }
            choice => {
                self.active = choice;
                self.saved = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{
        reference::{Error, Renderer},
        Control, Input, Role, Session,
    };

    #[test]
    fn reference_controls_follow_the_committed_selection_without_consuming_focus() {
        let mut renderer = Renderer::default();
        for light in [false, true] {
            let mut ui = Session::new(reference_controls(light), 384., 180.);
            let start = renderer.render(&ui, 2., None).unwrap().rgba().to_vec();
            let next = renderer.render(&ui, 2., Some("day")).unwrap();
            assert_ne!(start, next.rgba());
            assert!(ui.input("day", Input::Right));
            let frame = renderer.render(&ui, 2., None).unwrap();
            assert_eq!(ui.take_focus(), Some("week"));
            assert_eq!(frame.size(), (768, 360));
            assert_ne!(frame.rgba(), start);
            assert!(matches!(
                &ui.node("week").unwrap().control,
                Control::Button {
                    radio: Some(("modes", true)),
                    ..
                }
            ));
            assert!(ui.input("save", Input::Activate));
            assert!(!ui.input("save", Input::Activate));
            assert_eq!(ui.take_focus(), Some("reset"));
            assert_ne!(renderer.render(&ui, 2., None).unwrap().rgba(), start);
            assert!(ui.input("reset", Input::Activate));
            ui.resize(321., 198.);
            assert_eq!(renderer.render(&ui, 1.25, None).unwrap().size(), (401, 248));
            ui.resize(384., 180.);
            assert_eq!(renderer.render(&ui, 2., None).unwrap().rgba(), start);
        }
    }

    #[test]
    fn reference_controls_snap_both_tile_edges_before_rasterization() {
        let mut renderer = Renderer::default();
        let mut ui = Session::new(reference_controls(false), 384., 180.);
        let palette = ui.model().theme().unwrap();
        for width in [384., 385., 467.] {
            ui.resize(width, 180.);
            for scale in [1., 1.25, 2., 3.] {
                for key in ["day", "week", "month"] {
                    let node = ui.node(key).unwrap();
                    let b = node.bounds;
                    let tile = renderer.button(node, &palette, scale, false).unwrap();
                    let left = (b.x * scale).round();
                    let right = ((b.x + b.width) * scale).round();
                    assert_eq!(
                        f64::from(tile.width),
                        right - left,
                        "tile would resample the glyphs for {key}"
                    );
                    let (pixels, []) = tile.pixels.as_chunks::<4>() else {
                        panic!("invalid tile");
                    };
                    assert!(pixels.contains(&[0; 4]));
                    assert!(pixels.iter().any(|p| p[3] > 0 && p[3] < 255));
                    assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
                }
            }
        }
    }

    #[test]
    fn reference_controls_keep_label_ink_at_the_top_when_the_row_grows() {
        struct Sample(u16, &'static str);
        impl App for Sample {
            type Action = ();
            fn view(&self) -> View<()> {
                column([heading("text", self.1).height(self.0), peel::spacer()]).padding(8)
            }
            fn theme(&self) -> Option<Theme> {
                Some(super::theme())
            }
            fn update(&mut self, (): (), _: &mut Context<()>) {}
        }
        let mut renderer = Renderer::default();
        let mut render = |height, text| {
            let ui = Session::new(Sample(height, text), 260., 72.);
            renderer.render(&ui, 2., None).unwrap().rgba().to_vec()
        };
        let short = render(24, "Calendar");
        let (pixels, []) = short.as_chunks::<4>() else {
            panic!("incomplete RGBA pixel");
        };
        let ink = pixels.iter().filter(|p| **p != pixels[0]).count();
        assert!(ink > 100, "missing heading ink");
        assert!(pixels.iter().all(|p| p[3] == 255));
        assert_eq!(short, render(44, "Calendar"));
        assert_ne!(short, render(24, "Schedule"));
    }

    #[test]
    fn reference_controls_keep_complex_runs_on_the_native_text_path() {
        struct Sample;
        impl App for Sample {
            type Action = ();
            fn view(&self) -> View<()> {
                label("text", "CJK 中文 and 🍊")
            }
            fn theme(&self) -> Option<Theme> {
                Some(super::theme())
            }
            fn update(&mut self, (): (), _: &mut Context<()>) {}
        }
        let ui = Session::new(Sample, 320., 28.);
        assert_eq!(
            Renderer::default().render(&ui, 2., None).err(),
            Some(Error::Native {
                key: "text",
                role: Role::Label
            })
        );
    }
}
