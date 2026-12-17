use crate::Rect;
use std::sync::Arc;

/// An immutable display list in local logical points with a top-left origin.
/// Color channels are unpremultiplied sRGB followed by alpha.
#[derive(Clone, Debug)]
pub struct Drawing {
    pub background: [u8; 4],
    pub items: Arc<[DrawItem]>,
}

impl Drawing {
    /// True if both drawings share a display list and background.
    pub fn same_snapshot(&self, other: &Self) -> bool {
        self.background == other.background && Arc::ptr_eq(&self.items, &other.items)
    }
    #[cfg(all(
        feature = "native",
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn image_keys(&self) -> std::collections::HashSet<*const u8> {
        self.items
            .iter()
            .filter_map(|i| match i {
                DrawItem::Image { bytes, .. } => Some(bytes.as_ptr()),
                _ => None,
            })
            .collect()
    }
}

/// A painter-ordered element. Rotation is clockwise in radians about the bounds center.
#[derive(Clone, Debug)]
pub enum DrawItem {
    Path {
        points: Vec<(f64, f64)>,
        closed: bool,
        fill: Option<[u8; 4]>,
        stroke: Option<([u8; 4], f64)>,
    },
    Text {
        bounds: Rect,
        rotation: f64,
        text: String,
        centered: bool,
        color: [u8; 4],
        size: f64,
    },
    Image {
        bounds: Rect,
        rotation: f64,
        bytes: Arc<[u8]>,
    },
}

/// Pointer coordinates and scroll deltas are local logical points. The primary
/// modifier is Command on macOS and Control on other desktops.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawEvent {
    Press {
        x: f64,
        y: f64,
        shift: bool,
        pan: bool,
        clicks: u32,
    },
    Drag {
        x: f64,
        y: f64,
    },
    Release {
        x: f64,
        y: f64,
    },
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
        zoom: bool,
    },
    Key {
        key: String,
        primary: bool,
        shift: bool,
    },
    Cancel,
}
