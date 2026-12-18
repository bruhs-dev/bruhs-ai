use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    fn components(self) -> [f32; 4] {
        [
            f32::from(self.0) / 255.,
            f32::from(self.1) / 255.,
            f32::from(self.2) / 255.,
            1.,
        ]
    }
}

/// Cheaply cloned display list. Keep this in the model to reuse its storage
/// and avoid submitting an unchanged canvas when another control updates.
#[derive(Clone, Debug)]
pub struct Scene {
    pub background: Rgb,
    quads: Arc<Vec<[f32; 8]>>,
}

impl Scene {
    pub fn new(background: Rgb) -> Self {
        Self {
            background,
            quads: Arc::default(),
        }
    }

    /// The full canvas is (0,0,1,1). Later rectangles paint over earlier ones.
    pub fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, color: Rgb) {
        if ![x, y, width, height, x + width, y + height]
            .iter()
            .all(|v| v.is_finite())
            || width <= 0.
            || height <= 0.
        {
            return;
        }
        let [r, g, b, a] = color.components();
        Arc::make_mut(&mut self.quads).push([x, y, width, height, r, g, b, a]);
    }

    pub fn same_snapshot(&self, other: &Self) -> bool {
        self.background == other.background && Arc::ptr_eq(&self.quads, &other.quads)
    }

    /// Instances are packed as bounds (xywh) and color (rgba), matching Metal.
    pub fn instances(&self) -> &[[f32; 8]] {
        &self.quads
    }

    /// Reference paint order for headless assertions.
    pub fn sample(&self, x: f32, y: f32) -> Option<[f32; 4]> {
        if !(0.0..1.).contains(&x) || !(0.0..1.).contains(&y) {
            return None;
        }
        Some(
            self.quads
                .iter()
                .rev()
                .find(|q| x >= q[0] && y >= q[1] && x < q[0] + q[2] && y < q[1] + q[3])
                .map_or_else(
                    || self.background.components(),
                    |q| [q[4], q[5], q[6], q[7]],
                ),
        )
    }
}
