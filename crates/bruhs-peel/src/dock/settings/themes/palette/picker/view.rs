use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{DrawItem, Drawing};

fn send_change(change: Change) -> Action {
    send(Event::Picker(change))
}

fn slider(axis: Axis, event: DrawEvent) -> Option<Action> {
    match &event {
        DrawEvent::Key {
            primary: false,
            key,
            ..
        } if matches!(
            key.as_str(),
            "left" | "right" | "up" | "down" | "home" | "end"
        ) => {}
        DrawEvent::Press { pan: false, .. }
        | DrawEvent::Drag { .. }
        | DrawEvent::Release { .. }
        | DrawEvent::Cancel => {}
        _ => return None,
    }
    Some(send_change(Change::Draw(axis, event)))
}

fn stripe(x: f64, y: f64, w: f64, h: f64, fill: [u8; 4]) -> DrawItem {
    DrawItem::Path {
        points: vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
        closed: true,
        fill: Some(fill),
        stroke: None,
    }
}

fn marker(x: f64, y: f64, radius: f64, stroke: [u8; 4]) -> DrawItem {
    DrawItem::Path {
        points: (0..24)
            .map(|step| {
                let angle = f64::from(step) * std::f64::consts::TAU / 24.;
                (x + radius * angle.cos(), y + radius * angle.sin())
            })
            .collect(),
        closed: true,
        fill: None,
        stroke: Some((stroke, 2.)),
    }
}

impl Axis {
    fn view(self, hsv: Hsv, width: f64) -> View<Action> {
        type Handler = fn(DrawEvent) -> Option<Action>;
        let (key, title, value, change): (Key, &str, String, Handler) = match self {
            Self::Saturation => (
                SATURATION,
                "Color saturation",
                format!("{:.0}%", hsv.saturation * 100.),
                |e| slider(Self::Saturation, e),
            ),
            Self::Brightness => (
                BRIGHTNESS,
                "Color brightness",
                format!("{:.0}%", hsv.brightness * 100.),
                |e| slider(Self::Brightness, e),
            ),
            Self::Hue => (HUE, "Color hue", format!("{:.0}°", hsv.hue * 360.), |e| {
                slider(Self::Hue, e)
            }),
        };
        let height = if self == Self::Saturation {
            AREA_HEIGHT
        } else {
            22
        };
        let h = f64::from(height);
        let mut items = Vec::new();
        for x in 0..width.to_u16_saturating() {
            let x = f64::from(x);
            let ratio = x / (width - 1.).max(1.);
            let [r, g, b] = match self {
                Self::Saturation => Hsv {
                    saturation: ratio,
                    brightness: 1.,
                    ..hsv
                },
                Self::Brightness => Hsv {
                    brightness: ratio,
                    ..hsv
                },
                Self::Hue => Hsv {
                    hue: ratio,
                    saturation: 1.,
                    brightness: 1.,
                },
            }
            .rgb();
            items.push(stripe(x, 0., 1., h, [r, g, b, 255]));
        }
        let (x, y) = match self {
            Self::Saturation => {
                for y in 0..height {
                    let y = f64::from(y);
                    items.push(stripe(
                        0.,
                        y,
                        width,
                        1.,
                        [0, 0, 0, (255. * y / (h - 1.)).round().to_u8_saturating()],
                    ));
                }
                (hsv.saturation * width, (1. - hsv.brightness) * h)
            }
            Self::Brightness => (hsv.brightness * width, h / 2.),
            Self::Hue => (hsv.hue * width, h / 2.),
        };
        items.push(marker(x, y, 6., [0, 0, 0, 168]));
        items.push(marker(x, y, 5., [255; 4]));
        peel::drawing(
            key,
            title,
            Drawing {
                background: [0, 0, 0, 255],
                items: items.into(),
            },
            change,
        )
        .adjustable_drawing(value)
        .height(height)
    }
}

impl Picker {
    pub(in crate::dock::settings::themes::palette) fn dialog(
        &self,
        bounds: Rect,
    ) -> Dialog<Action> {
        let content = width(bounds.width);
        let width = content + 32.;
        let compact = content < 332.;
        let height = (bounds.height - 32.).clamp(0., if compact { 686. } else { 572. });
        let title = match self.role {
            Role::Canvas => "Background",
            Role::AccentFill => "Accent",
            _ => self.role.label(),
        };
        let [r, g, b] = self.hsv.rgb();
        let header = row([
            heading("theme-picker-title", title.to_owned()).height(28),
            spacer()
                .background(Rgb(r, g, b))
                .corner_radius(14)
                .width(28)
                .height(28),
        ])
        .padding_xy(12, 0)
        .height(28);
        let done = send_change(Change::Done(self.nonce));
        let field = |caption, key, title, text: &str, edit| {
            column([
                label(caption, title).height(18),
                input(key, title, text, edit)
                    .on_submit(done.clone())
                    .select_on_focus()
                    .height(32),
            ])
            .gap(4)
            .height(54)
        };
        let fields = [
            field("theme-picker-hex-label", HEX, "HEX", &self.hex, |s| {
                send_change(Change::Hex(s))
            }),
            field("theme-picker-rgb-label", RGB, "RGB", &self.rgb, |s| {
                send_change(Change::Rgb(s))
            }),
        ];
        let fields = if compact {
            column(fields).gap(8).height(116)
        } else {
            row(fields).gap(8).height(54)
        };
        let hint = match self.error {
            Some(HEX) => "Use six hex digits after #.",
            Some(RGB) => "Enter three values from 0 to 255.",
            _ => "Use arrows to adjust. Hold Shift for larger steps.",
        };
        let controls = column([
            cards::preview(content),
            Axis::Saturation.view(self.hsv, content),
            Axis::Brightness.view(self.hsv, content),
            Axis::Hue.view(self.hsv, content),
            fields,
            super::super::view::note("theme-picker-hint", hint),
        ])
        .gap(8)
        .padding_xy(12, 0)
        .scroll_y_fit("theme-picker-scroll")
        .scroll_label(title);
        let cancel = send(Event::Back);
        let footer = row([
            button("theme-picker-cancel", "Cancel", cancel.clone()),
            if self.error.is_none() {
                appearance::controls().button(
                    "theme-picker-done",
                    "Done",
                    done,
                    bruhs_ui::controls::ButtonStyle::Primary,
                    appearance::floating(),
                )
            } else {
                button("theme-picker-done", "Done", done).enabled(false)
            },
        ])
        .gap(8)
        .padding_xy(12, 0)
        .height(34);
        let body = column([header, controls, footer])
            .gap(10)
            .padding_xy(4, 16)
            .background(appearance::floating())
            .corner_radius(14);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body,
            dismiss: cancel,
        }
    }
}
