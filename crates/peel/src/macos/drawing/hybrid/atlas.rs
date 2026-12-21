use super::{bitmap, drawing_font, label, vertex, Device, DrawItem, Texture};
use objc2::{rc::Retained, AllocAnyThread};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSLayoutManager, NSTextContainer, NSTextStorage,
};
use objc2_core_text::CTFont;
use objc2_foundation::{NSPoint, NSSize};
use std::ptr::NonNull;

#[cfg(test)]
mod tests;

pub(super) const LIMIT: usize = 8 * 1024 * 1024;

pub(super) struct Glyph {
    pub offset: [f32; 2],
    pub uv: [f32; 2],
}

pub(super) struct Run {
    pub page: usize,
    pub color: [f32; 4],
    pub glyphs: Vec<Glyph>,
}

pub(super) struct Page {
    size: f64,
    ids: [u16; 95],
    pub texture: Texture,
    pub cell: f32,
}

struct Layout {
    storage: Retained<NSTextStorage>,
    manager: Retained<NSLayoutManager>,
    container: Retained<NSTextContainer>,
}

impl Layout {
    fn new() -> Self {
        let storage = NSTextStorage::new();
        let manager = NSLayoutManager::new();
        manager.setBackgroundLayoutEnabled(false);
        let container =
            NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(65536., 4096.));
        container.setLineFragmentPadding(0.);
        manager.addTextContainer(&container);
        storage.addLayoutManager(&manager);
        Self {
            storage,
            manager,
            container,
        }
    }
}

#[derive(Default)]
pub(super) struct Atlas {
    pub font: crate::Font,
    scale: f64,
    pub pages: Vec<Page>,
    bytes: usize,
    layout: Option<Layout>,
    pub uploads: usize,
}

impl Atlas {
    pub fn begin(&mut self, scale: f64) {
        if self.scale != scale {
            self.pages.clear();
            self.bytes = 0;
            self.scale = scale;
        }
        self.uploads = 0;
    }

    fn page(&mut self, device: &Device, size: f64) -> Option<usize> {
        if let Some(index) = self.pages.iter().position(|page| page.size == size) {
            return Some(index);
        }
        let scale = self.scale;
        let cell = (size * scale * 1.6).ceil() + 6.;
        let side = super::dimension(cell * 20.)?;
        if side * side > LIMIT - self.bytes || self.pages.len() >= 8 {
            return None;
        }
        let font = drawing_font(self.font, size);
        let ct: &CTFont = font.as_ref();
        let mut chars = std::array::from_fn::<_, 95, _>(|i| {
            32 + u16::try_from(i).expect("printable character index")
        });
        let mut ids = [0; 95];
        // SAFETY: Both arrays have 95 elements and remain live during the synchronous conversion.
        if !unsafe {
            ct.glyphs_for_characters(NonNull::from(&mut chars[0]), NonNull::from(&mut ids[0]), 95)
        } {
            return None;
        }
        let (texture, bytes) = bitmap(device, side, side, scale, [0., cell * 20.], true, || {
            for (i, ch) in (32u8..=126).enumerate() {
                let s = label(&char::from(ch).to_string(), size, [255; 4], self.font);
                for phase in 0..4u8 {
                    let pos = slot(i * 4 + usize::from(phase), cell);
                    s.drawAtPoint(NSPoint::new(
                        (pos[0] + 3. + f64::from(phase) * 0.25) / scale,
                        (pos[1] + 3.) / scale,
                    ));
                }
            }
        })?;
        if self.bytes + bytes > LIMIT {
            return None;
        }
        self.bytes += bytes;
        self.uploads += 1;
        self.pages.push(Page {
            size,
            ids,
            texture,
            cell: vertex(cell),
        });
        Some(self.pages.len() - 1)
    }

    pub fn shape(&mut self, device: &Device, item: &DrawItem) -> Option<Run> {
        let DrawItem::Text {
            text,
            size,
            color,
            rotation,
            centered,
            ..
        } = item
        else {
            return None;
        };
        if *rotation != 0.
            || !(6.0..=64.).contains(size)
            || text.len() > 512
            || !text.bytes().all(|b| (32..=126).contains(&b))
        {
            return None;
        }
        let index = self.page(device, *size)?;
        let page = &self.pages[index];
        let layout = self.layout.get_or_insert_with(Layout::new);
        let s = label(text, *size, *color, self.font);
        layout.storage.setAttributedString(&s);
        let range = layout.manager.glyphRangeForTextContainer(&layout.container);
        if range.location != 0 || range.length != text.len() {
            return None;
        }
        let extent = s.size();
        let left = if *centered { -extent.width * 0.5 } else { 0. };
        let mut glyphs = Vec::with_capacity(text.len());
        for (i, ch) in text.bytes().enumerate() {
            let id = usize::from(ch - 32);
            if layout.manager.CGGlyphAtIndex(i) != page.ids[id] {
                return None;
            }
            if ch == b' ' {
                continue;
            }
            let position = layout.manager.locationForGlyphAtIndex(i);
            let x = ((left + position.x) * self.scale * 4.).round() * 0.25;
            let phase = [0., 0.25, 0.5, 0.75]
                .iter()
                .position(|p| *p == x - x.floor())?;
            glyphs.push(Glyph {
                offset: [
                    vertex(x.floor() - 3.),
                    vertex((-extent.height * self.scale * 0.5).round() - 3.),
                ],
                uv: slot(id * 4 + phase, f64::from(page.cell)).map(vertex),
            });
        }
        Some(Run {
            page: index,
            color: super::premultiply(*color),
            glyphs,
        })
    }
}

fn slot(index: usize, cell: f64) -> [f64; 2] {
    let i = u32::try_from(index).expect("printable character index");
    [f64::from(i % 20) * cell, f64::from(i / 20) * cell]
}
