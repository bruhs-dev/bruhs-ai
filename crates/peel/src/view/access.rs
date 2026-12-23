use super::{Control, ControlStyle, Key, Kind, View};

/// A container's meaning for assistive technology. It draws nothing and
/// never takes input or focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessGroup {
    /// What assistive technology announces on entering the group.
    pub name: String,
    /// An important message whose contents are read when it appears,
    /// like ARIA `role="alert"`, instead of a plain named group.
    pub alert: bool,
}

/// Carry the name of a style being replaced into one without its own.
pub(super) fn keep_name(replaced: &Option<Box<ControlStyle>>, value: &mut ControlStyle) {
    if value.accessibility_label.is_none() {
        value.accessibility_label = replaced
            .as_ref()
            .and_then(|style| style.accessibility_label.clone());
    }
}

impl<A> Control<A> {
    /// Whether this control permits user interaction.
    pub fn is_enabled(&self) -> bool {
        match self {
            Self::Button { enabled, .. } | Self::Field { enabled, .. } => *enabled,
            _ => true,
        }
    }

    /// A titleless button over a painted surface still needs a name
    /// for assistive technology and keyboard navigation.
    pub fn hit_label(&self) -> Option<&str> {
        match self {
            Self::Button {
                title,
                style: Some(style),
                ..
            } if title.is_empty() => style
                .accessibility_label
                .as_deref()
                .filter(|s| !s.is_empty()),
            _ => None,
        }
    }

    /// Explicit label for assistive technology, independent of the displayed text or placeholder.
    pub fn accessibility_label(&self) -> Option<&str> {
        let style = match self {
            Self::Button { style, .. } | Self::Label { style, .. } => style.as_deref(),
            Self::Field { style, .. } | Self::Editor { style, .. } => style.as_deref(),
            _ => None,
        }?;
        style
            .accessibility_label
            .as_deref()
            .filter(|label| !label.is_empty())
    }

    /// Whether the content controlled by this button is open. Ordinary buttons return `None`.
    pub fn expanded(&self) -> Option<bool> {
        match self {
            Self::Button { expanded, .. } => *expanded,
            _ => None,
        }
    }

    /// A toggle button's pressed state, like ARIA `aria-pressed`. `None`
    /// for an ordinary button.
    pub fn toggled(&self) -> Option<bool> {
        match self {
            Self::Button { toggled, .. } => *toggled,
            _ => None,
        }
    }

    /// Whether a toggle is a checkbox, like ARIA `role="checkbox"`, rather
    /// than a pressed button.
    pub fn is_checkbox(&self) -> bool {
        matches!(
            self,
            Self::Button {
                toggled: Some(_),
                checkbox: true,
                ..
            }
        )
    }

    /// The semantics of a group node placed for a container.
    pub fn group(&self) -> Option<&AccessGroup> {
        match self {
            Self::Group(group) => Some(group),
            _ => None,
        }
    }
}

impl<A> View<A> {
    /// Supply the current spoken value of an adjustable drawing. UIKit maps
    /// accessibility decrement and increment to left and right key events.
    /// The drawing's handler must respond to both and update the value.
    pub fn adjustable_drawing(mut self, value: impl Into<String>) -> Self {
        let Some(Control::Canvas {
            drawing: Some(layer),
            ..
        }) = self.control_mut()
        else {
            panic!("adjustable_drawing requires an interactive drawing")
        };
        layer.adjustable_value = Some(value.into());
        self
    }

    /// Report the visibility of a menu or region controlled by this button.
    /// AppKit and supported UIKit versions expose the state to assistive technology.
    pub fn expanded(mut self, open: bool) -> Self {
        let Some(Control::Button { expanded, .. }) = self.control_mut() else {
            panic!("expanded requires a button")
        };
        *expanded = Some(open);
        self
    }

    /// Make a button a toggle that reports whether it is pressed, like
    /// ARIA `aria-pressed`. Its title and action stay the same; the app
    /// flips the state when the action arrives. On Windows a titleless
    /// button drawn over a painted surface (see [`Control::hit_label`])
    /// stays an owner-drawn push button and reports no pressed state.
    pub fn toggled(self, pressed: bool) -> Self {
        self.toggle(pressed, false)
    }

    /// Make a button a checkbox that reports whether it is checked, like
    /// ARIA `role="checkbox"` with `aria-checked`. Its title and action
    /// stay the same; the app flips the state when the action arrives.
    /// The same Windows exception as [`View::toggled`] applies.
    pub fn checked(self, checked: bool) -> Self {
        self.toggle(checked, true)
    }

    fn toggle(mut self, on: bool, as_checkbox: bool) -> Self {
        let Kind::Leaf(
            _,
            Control::Button {
                toggled, checkbox, ..
            },
        ) = &mut self.kind
        else {
            panic!("toggled and checked require a button")
        };
        *toggled = Some(on);
        *checkbox = as_checkbox;
        self
    }

    /// Present this container and everything inside it to assistive
    /// technology as one group named `name`, like ARIA `role="group"` with
    /// `aria-label`. `key` names the group's own node, which sits behind
    /// the container's controls; its nodes report it as their group.
    pub fn accessibility_group(self, key: Key, name: impl Into<String>) -> Self {
        self.grouped(key, name.into(), false)
    }

    /// Present this container as an alert, like ARIA `role="alert"`: its
    /// contents are an important message that assistive technology reads
    /// as one. Hosts do not speak it on their own: announce it with
    /// `Context::announce` when it first appears.
    pub fn alert(self, key: Key, name: impl Into<String>) -> Self {
        self.grouped(key, name.into(), true)
    }

    fn grouped(mut self, key: Key, name: String, alert: bool) -> Self {
        self.group = Some(Box::new((key, AccessGroup { name, alert })));
        self
    }

    pub(crate) fn control_mut(&mut self) -> Option<&mut Control<A>> {
        match &mut self.kind {
            Kind::Leaf(_, control) => Some(control),
            _ => None,
        }
    }

    pub(super) fn take_group(&mut self) -> Option<(Key, Control<A>)> {
        self.group
            .take()
            .map(|group| (group.0, Control::Group(Box::new(group.1))))
    }
}

#[cfg(test)]
mod tests;
