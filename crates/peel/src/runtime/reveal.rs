use super::{App, Control, Key, Node, Session};
use crate::Rect;

impl<M: App> Session<M> {
    /// Track the pointer in window points, or None once it leaves the
    /// window. Returns true when the host needs to refresh revealed
    /// controls or backgrounds. Moving within a button does not repaint it.
    pub fn hover_at(&mut self, point: Option<(f64, f64)>) -> bool {
        let over: Vec<Key> = point.map_or_else(Vec::new, |(x, y)| {
            self.nodes
                .iter()
                .filter(|node| {
                    self.reveal_area(node)
                        .is_some_and(|area| area.contains(x, y))
                })
                .map(|node| node.key)
                .collect()
        });
        let revealed = over != self.revealing;
        self.revealing = over;
        self.pointer = point;
        let changed = self.update_hover_fill() && self.paint_fills();
        revealed || changed
    }

    pub(super) fn update_hover_fill(&mut self) -> bool {
        let next = self.pointer.and_then(|(x, y)| {
            let node = self
                .nodes
                .iter()
                .rev()
                .find(|node| node.scroll.is_none() && node.bounds.contains(x, y))?;
            if !node.control.is_enabled() || !self.revealed(node.key) {
                return None;
            }
            let index = usize::try_from(node.focus_group?).ok()?;
            self.backgrounds.get(index)?.state?.hovered.map(|_| index)
        });
        let changed = self.hover_fill != next;
        self.hover_fill = next;
        changed
    }

    /// Whether a control is drawn. A button styled with
    /// [`crate::ControlStyle::reveal_with`] shows only while the pointer is
    /// over its area or it holds keyboard focus. It stays in the Tab order
    /// and the accessibility tree either way.
    pub fn revealed(&self, key: Key) -> bool {
        self.node(key)
            .and_then(|node| reveal_keys(&node.control))
            .is_none()
            || self.focused() == Some(key)
            || self.revealing.contains(&key)
    }

    /// Controls that show only on hover or focus, with whether each is
    /// drawn now.
    pub fn reveals(&self) -> impl Iterator<Item = (Key, bool)> + '_ {
        self.nodes
            .iter()
            .filter(|node| reveal_keys(&node.control).is_some())
            .map(|node| (node.key, self.revealed(node.key)))
    }

    /// Ask the app about a double click on the label under this window
    /// point, outside scroll areas. Returns true when the app acted.
    pub fn double_click_at(&mut self, x: f64, y: f64) -> bool {
        let Some(key) = self
            .nodes
            .iter()
            .rev()
            .find(|node| {
                node.scroll.is_none()
                    && matches!(node.control, Control::Label { .. })
                    && node.bounds.contains(x, y)
            })
            .map(|node| node.key)
        else {
            return false;
        };
        let Some(action) = self.model.label_double_clicked(key) else {
            return false;
        };
        self.dispatch(action);
        true
    }

    fn reveal_area(&self, node: &Node<M::Action>) -> Option<Rect> {
        let keys = reveal_keys(&node.control)?;
        if node.scroll.is_some() {
            return None;
        }
        let area = keys
            .iter()
            .filter_map(|key| self.node(key))
            .filter(|other| other.scroll.is_none())
            .fold(node.bounds, |area, other| union(area, other.bounds));
        Some(area)
    }
}

fn reveal_keys<A>(control: &Control<A>) -> Option<&'static [Key]> {
    match control {
        Control::Button { style, .. } => style.as_deref()?.reveal_with,
        _ => None,
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}
