use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{Dialog, Rect};

fn step(key: Key, text: &str, active: bool) -> View<Action> {
    let palette = appearance::prose().palette;
    let surface = appearance::theme().window;
    let ink = Rgb::from_hex(palette.text[if active { 0 } else { 1 }]);
    let fill = if active {
        bruhs_ui::controls::overlay(surface, Rgb::from_hex(palette.accent[4]), 18)
    } else {
        surface
    };
    row([label(key, text)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..appearance::theme().body
            },
            ..Default::default()
        })
        .height(20)])
    .center_items()
    .padding_xy(9, 0)
    .background(fill)
    .corner_radius(6)
    .height(30)
}

impl Editor {
    pub(in crate::dock::settings) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let width = (bounds.width - 32.).clamp(0., 768.);
        let maximum = (bounds.height - 40.).max(0.);
        let surface = appearance::floating();
        let border = appearance::modal_ring(surface);
        let title = match self.step {
            Step::Remove => "Remove provider",
            _ if self.original.is_some() => "Edit provider",
            _ => "Add provider",
        };
        let heading = label("acp-title", title)
            .height(24)
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::prose().strong,
                    size: 16,
                    ..appearance::theme().body
                },
                ..Default::default()
            });
        let close = appearance::controls()
            .small_icon(
                "acp-editor-close",
                "Close provider dialog",
                appearance::icon(icons::CLOSE, "").bytes,
                action(Event::Cancel),
                ButtonStyle::Ghost,
                surface,
            )
            .enabled(!self.busy)
            .width(30);
        let mut header = vec![row([heading, close]).center_items().gap(6).height(30)];
        if self.original.is_none() {
            header.push(
                hint(
                    "acp-introduction",
                    "Add an account or configure a provider on this computer.",
                )
                .height(if width >= 520. { 22 } else { 40 }),
            );
            header.push(
                row([
                    step("acp-progress", "1   Provider", self.step == Step::Command),
                    step(
                        "acp-progress-identity",
                        "2   Identity",
                        self.step == Step::Details,
                    ),
                ])
                .gap(4)
                .height(38)
                .padding(4)
                .background(appearance::theme().window)
                .corner_radius(7),
            );
        }
        let header = column(header).gap(7).padding_xy(20, 14);
        let (mut fields, buttons) = self.parts(width);
        let mut controls = vec![spacer()];
        controls.extend(buttons);
        if let Some(error) = &self.error {
            fields.push(hint(ERROR, error));
        }
        let footer = row(controls)
            .gap(8)
            .center_items()
            .padding_xy(16, 12)
            .height(56);
        let body = column(fields)
            .gap(if self.show_modes && self.step == Step::Details {
                7
            } else {
                12
            })
            .padding_xy(16, 14);
        let height = (header.natural_height() + body.natural_height() + 60.)
            .ceil()
            .min(maximum);
        let header_height = header.natural_height().ceil().to_u16_saturating();
        let content = column([
            header.height(header_height),
            spacer().height(1).background(border),
            body.scroll_y_fit("custom-provider-scroll")
                .scroll_label(title),
            spacer().height(1).background(border),
            footer,
        ])
        .gap(0)
        .corner_radius(11)
        .background(surface);
        Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column([content])
                .gap(0)
                .padding(1)
                .corner_radius(12)
                .background(border),
            dismiss: self.back(),
        }
    }
}
