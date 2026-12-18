//! CPU reference rendering for deterministic control checks. A frame uses the
//! committed session layout and never dispatches input or consumes focus.
//! The optional `fontations` host supplies outlines for embedded faces.
//! It accepts single lines of printable ASCII with per-glyph advances. Runs
//! requiring shaping or fallback fonts need native text services. Unstyled
//! buttons also need a native bezel. The renderer rejects the entire frame
//! when any control needs native support. It does not install a window host.
use crate::{App, Control, ControlStyle, Key, Node, Rect, Rgb, Role, Scene, Session, Theme};
#[cfg(all(target_os = "macos", feature = "reference-accessibility"))]
mod accessibility;
#[cfg(all(target_os = "macos", feature = "reference-accessibility"))]
pub use accessibility::ButtonGroup;
#[cfg(feature = "fontations")]
mod font;
mod pixels;
mod png;
use pixels::BoxPx;
pub use pixels::Frame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidSize,
    MissingTheme,
    /// The native host must draw this control, including any unshaped text.
    Native {
        key: Key,
        role: Role,
    },
    /// A modal session contains only the dialog subtree.
    Modal,
    /// The scroll offset belongs to the native host.
    Scroll(Key),
}

#[derive(Default)]
pub struct Renderer {
    frame: Frame,
    #[cfg(feature = "fontations")]
    fonts: font::Cache,
}

impl Renderer {
    /// Paint the current tree at physical pixels per logical point. Pass the
    /// keyboard focus visible to the user. On error discard the partial frame.
    pub fn render<M: App>(
        &mut self,
        ui: &Session<M>,
        scale: f64,
        focus: Option<Key>,
    ) -> Result<&Frame, Error> {
        if ui.dialog_bounds().is_some() {
            return Err(Error::Modal);
        }
        if let Some(area) = ui.scroll_areas().first() {
            return Err(Error::Scroll(area.key));
        }
        let theme = ui.model().theme().ok_or(Error::MissingTheme)?;
        self.frame.reset(ui.bounds(), scale, theme.window)?;
        for bg in ui.backgrounds().iter().flat_map(crate::Background::layers) {
            self.frame.fill(
                BoxPx::from_rect(bg.bounds, scale),
                scale * f64::from(bg.radius),
                bg.color,
            );
        }
        for node in ui.nodes() {
            if !self.paint(node, scale, &theme, focus == Some(node.key)) {
                return Err(Error::Native {
                    key: node.key,
                    role: node.control.role(),
                });
            }
        }
        Ok(&self.frame)
    }

    fn paint<A>(&mut self, node: &Node<A>, scale: f64, theme: &Theme, focused: bool) -> bool {
        let bounds = BoxPx::from_rect(node.bounds, scale);
        let (title, style, button, enabled, base) = match &node.control {
            Control::Canvas {
                scene,
                drawing: None,
                ..
            } => {
                self.frame.scene(node.bounds, scale, scene);
                return true;
            }
            Control::Button {
                title,
                style: Some(style),
                icon: None,
                enabled,
                ..
            } => (title, Some(style.as_ref()), true, *enabled, theme.body),
            Control::Label {
                text,
                style,
                heading,
                rich: None,
            } => (
                text,
                style.as_deref(),
                false,
                true,
                if *heading { theme.heading } else { theme.body },
            ),
            _ => return false,
        };
        let default = ControlStyle {
            text: base,
            ..Default::default()
        };
        let style = style.unwrap_or(&default);
        if style.svg.is_some()
            || style.image.is_some()
            || style.accessory.is_some()
            || style.leading_caption.is_some()
            || style.wrap_label
            || style.icon_only
            || style.text.underline
            || style.text.strikethrough
            || style.text.background.is_some()
        {
            return false;
        }
        let radius = scale * f64::from(style.radius);
        if let Some(color) = style.fill {
            self.frame.fill(bounds, radius, color);
        }
        if let Some(color) = style.border {
            self.frame.outline(bounds, radius, scale, color);
        }
        if button && enabled && focused {
            let color = theme.checks.map_or(theme.selection, |c| c.selected);
            self.frame
                .outline(bounds, radius.max(scale * 3.), scale * 2., color);
        }
        if title.as_str().is_empty() {
            return true;
        }
        #[cfg(feature = "fontations")]
        {
            self.fonts.paint(
                &mut self.frame,
                font::Line {
                    text: title,
                    style,
                    button,
                    bounds,
                    scale,
                    ink: style
                        .text
                        .foreground
                        .or(base.foreground)
                        .unwrap_or(if theme.dark {
                            Rgb(255, 255, 255)
                        } else {
                            Rgb(0, 0, 0)
                        }),
                    enabled,
                },
            )
        }
        #[cfg(not(feature = "fontations"))]
        false
    }
}

#[cfg(test)]
mod tests;
