use crate::DrawItem;
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    hash::{Hash, Hasher},
    sync::Arc,
};

pub(crate) fn origin(item: &DrawItem) -> Option<(f64, f64)> {
    match item {
        DrawItem::Path { points, .. } => points.first().copied(),
        DrawItem::Text {
            bounds, centered, ..
        } => Some((
            bounds.x + if *centered { bounds.width * 0.5 } else { 0. },
            bounds.y + bounds.height * 0.5,
        )),
        DrawItem::Image { bounds, .. } => Some((bounds.x, bounds.y)),
    }
    .filter(|(x, y)| x.is_finite() && y.is_finite())
}

fn relative(points: &[(f64, f64)]) -> impl Iterator<Item = [u64; 2]> + '_ {
    let (a, b) = points.first().copied().unwrap_or_default();
    let unit = |v: f64| ((v * 4096.).round() + 0.).to_bits();
    points.iter().map(move |&(x, y)| [unit(x - a), unit(y - b)])
}

fn fingerprint(item: &DrawItem) -> u64 {
    let mut h = DefaultHasher::new();
    std::mem::discriminant(item).hash(&mut h);
    match item {
        DrawItem::Path {
            points,
            closed,
            fill,
            stroke,
        } => {
            (closed, fill, stroke.map(|(c, w)| (c, w.to_bits()))).hash(&mut h);
            for p in relative(points) {
                p.hash(&mut h);
            }
        }
        DrawItem::Text {
            bounds,
            rotation,
            text,
            centered,
            color,
            size,
        } => {
            (
                bounds.width.to_bits(),
                bounds.height.to_bits(),
                rotation.to_bits(),
                text,
                centered,
                color,
                size.to_bits(),
            )
                .hash(&mut h);
        }
        DrawItem::Image {
            bounds,
            rotation,
            bytes,
        } => {
            (
                bounds.width.to_bits(),
                bounds.height.to_bits(),
                rotation.to_bits(),
                bytes.as_ptr(),
            )
                .hash(&mut h);
        }
    }
    h.finish()
}

fn same(a: &DrawItem, b: &DrawItem) -> bool {
    use DrawItem::*;
    match (a, b) {
        (
            Path {
                points,
                closed,
                fill,
                stroke,
            },
            Path {
                points: p,
                closed: c,
                fill: f,
                stroke: s,
            },
        ) => closed == c && fill == f && stroke == s && relative(points).eq(relative(p)),
        (
            Text {
                bounds,
                rotation,
                text,
                centered,
                color,
                size,
            },
            Text {
                bounds: b,
                rotation: r,
                text: t,
                centered: c,
                color: i,
                size: s,
            },
        ) => {
            bounds.width == b.width
                && bounds.height == b.height
                && rotation == r
                && text == t
                && centered == c
                && color == i
                && size == s
        }
        (
            Image {
                bounds,
                rotation,
                bytes,
            },
            Image {
                bounds: b,
                rotation: r,
                bytes: i,
            },
        ) => {
            bounds.width == b.width
                && bounds.height == b.height
                && rotation == r
                && Arc::ptr_eq(bytes, i)
        }
        _ => false,
    }
}

struct Entry<T> {
    source: DrawItem,
    payload: T,
    bytes: usize,
    used: bool,
}

pub(crate) struct Cache<T> {
    entries: HashMap<u64, Entry<T>>,
    scale: f64,
    limit: usize,
    bytes: usize,
    pub(crate) uploads: usize,
}

impl<T> Cache<T> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            scale: 0.,
            limit,
            bytes: 0,
            uploads: 0,
        }
    }

    pub(crate) fn begin(&mut self, scale: f64) {
        self.uploads = 0;
        self.entries.retain(|_, e| {
            let keep = scale == self.scale && e.used;
            if !keep {
                self.bytes -= e.bytes;
            }
            e.used = false;
            keep
        });
        self.scale = scale;
    }

    pub(crate) fn resolve(
        &mut self,
        item: &DrawItem,
        create: impl FnOnce() -> Option<(T, usize)>,
    ) -> Option<&T> {
        let key = fingerprint(item);
        if !self
            .entries
            .get(&key)
            .is_some_and(|e| same(&e.source, item))
        {
            let (payload, storage) = create()?;
            let bytes = storage.checked_add(match item {
                DrawItem::Path { points, .. } => std::mem::size_of_val(points.as_slice()),
                DrawItem::Text { text, .. } => text.len(),
                DrawItem::Image { bytes, .. } => bytes.len(),
            })?;
            if bytes > self.limit {
                return None;
            }
            if self.bytes > self.limit - bytes {
                self.entries.retain(|_, e| {
                    if !e.used {
                        self.bytes -= e.bytes;
                    }
                    e.used
                });
            }
            if self.bytes > self.limit - bytes || self.entries.len() >= 4096 {
                return None;
            }
            if let Some(old) = self.entries.insert(
                key,
                Entry {
                    source: item.clone(),
                    payload,
                    bytes,
                    used: true,
                },
            ) {
                self.bytes -= old.bytes;
            }
            self.bytes += bytes;
            self.uploads += 1;
        }
        let entry = self.entries.get_mut(&key)?;
        entry.used = true;
        Some(&entry.payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(x: f64, w: f64) -> DrawItem {
        DrawItem::Path {
            points: vec![(x, x), (x + 10., x + 1.)],
            closed: false,
            fill: None,
            stroke: Some(([0, 1, 2, 255], w)),
        }
    }

    #[test]
    fn retained_geometry_survives_translation_but_respects_style_shape_and_scale() {
        let mut c = Cache::new(1024);
        c.begin(2.);
        c.resolve(&path(0., 1.), || Some((1, 10))).unwrap();
        c.begin(2.);
        assert_eq!(c.resolve(&path(12.4, 1.), || panic!()), Some(&1));
        assert_eq!(c.uploads, 0);
        let mut changed = path(0., 1.);
        if let DrawItem::Path { points, .. } = &mut changed {
            points[1].1 += 0.1;
        }
        assert_eq!(c.resolve(&changed, || Some((2, 10))), Some(&2));
        assert_eq!(c.resolve(&path(0., 2.), || Some((3, 10))), Some(&3));
        c.begin(1.);
        assert_eq!(c.resolve(&path(0., 1.), || Some((4, 10))), Some(&4));
    }

    #[test]
    fn retained_budget_evicts_cold_entries_and_never_reuses_failed_uploads() {
        let mut c = Cache::new(64);
        c.begin(2.);
        assert!(origin(&path(f64::NAN, 1.)).is_none());
        assert!(c.resolve(&path(0., 1.), || Some((1, 32))).is_some());
        assert!(c.resolve(&path(0., 2.), || Some((2, 32))).is_none());
        c.begin(2.);
        assert_eq!(c.resolve(&path(0., 2.), || Some((3, 32))), Some(&3));
        assert_eq!(c.bytes, 64);
        c.begin(2.);
        c.begin(2.);
        assert_eq!(c.bytes, 0);
        assert!(c.resolve(&path(0., 2.), || None).is_none());
        assert!(c.entries.is_empty());
    }

    #[test]
    fn retained_label_and_image_keys_distinguish_appearance_and_content() {
        let rect = |x| crate::Rect {
            x,
            y: 1.,
            width: 20.,
            height: 10.,
        };
        let text = |x, ink, content: &str| DrawItem::Text {
            bounds: rect(x),
            rotation: 0.,
            text: content.into(),
            centered: true,
            color: [ink, 0, 0, 255],
            size: 12.,
        };
        let image = |x, bytes| DrawItem::Image {
            bounds: rect(x),
            rotation: 0.,
            bytes,
        };
        let mut c = Cache::new(4096);
        c.begin(2.);
        let bytes = std::sync::Arc::<[u8]>::from([1, 2, 3]);
        assert_eq!(c.resolve(&text(1., 0, "Hi"), || Some((1, 64))), Some(&1));
        assert_eq!(
            c.resolve(&image(1., bytes.clone()), || Some((2, 64))),
            Some(&2)
        );
        c.begin(2.);
        assert_eq!(c.resolve(&text(5., 0, "Hi"), || panic!()), Some(&1));
        assert_eq!(c.resolve(&image(4., bytes), || panic!()), Some(&2));
        assert_eq!(c.resolve(&text(1., 0, "Hi!"), || Some((3, 64))), Some(&3));
        assert_eq!(c.resolve(&text(1., 1, "Hi"), || Some((4, 64))), Some(&4));
        assert_eq!(
            c.resolve(&image(4., [4, 5, 6].into()), || Some((5, 64))),
            Some(&5)
        );
        assert_eq!(origin(&text(1., 0, "Hi")), Some((11., 6.)));
        assert_eq!(c.uploads, 3);
    }
}
