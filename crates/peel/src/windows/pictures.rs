use super::{
    drawing::{Bitmap, Engine},
    style,
};
use crate::{DocumentImage, Rgb, TextDecoration, TextRun, TextSnapshot};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        Controls::EM_GETRECT,
        WindowsAndMessaging::{SendMessageW, WM_USER},
    },
};

const MAX_PICTURES: usize = 32;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const CACHE_BYTES: usize = 96 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Anchor {
    end: usize,
    image: DocumentImage,
    height: u16,
    gap: u16,
    after: u16,
    inset: u16,
    end_inset: u16,
    line_height: u16,
    fill: Option<Rgb>,
}

impl Anchor {
    fn new(text: &str, run: &TextRun) -> Option<Self> {
        let p = run.paragraph?;
        let TextDecoration::Image {
            image,
            height,
            gap,
            fill,
        } = p.decoration?
        else {
            return None;
        };
        let caption = text[run.bytes.clone()].trim_end_matches('\n');
        let end = run.bytes.start + caption.len();
        if caption.trim().is_empty()
            || !matches!(text.as_bytes().get(end), None | Some(b'\n'))
            || height == 0
            || height.checked_add(gap)? > p.after
            || p.after > 2048
        {
            return None;
        }
        Some(Self {
            end: run.utf16.end - (run.bytes.end - end),
            image,
            height,
            gap,
            after: p.after,
            inset: p.inset,
            end_inset: p.end_inset,
            line_height: p.line_height.max(run.style.size.saturating_mul(3) / 2),
            fill,
        })
    }

    fn frame(&self, hwnd: HWND, units: usize, area: RECT, scale: f64) -> Option<RECT> {
        let px = |n: u16| style::pixels(f64::from(n) * scale);
        let y = position(hwnd, self.end - 1)?;
        let top = if self.end < units {
            let next = position(hwnd, self.end + 1)?;
            let top = next.checked_sub(px(self.after - self.gap))?;
            if top <= y.checked_add(px(self.gap))? {
                return None;
            }
            top
        } else {
            y.checked_add(px(self.line_height))?
                .checked_add(px(self.gap))?
        };
        let frame = RECT {
            left: area.left.checked_add(px(self.inset))?,
            right: area.right.checked_sub(px(self.end_inset))?,
            top,
            bottom: top.checked_add(px(self.height))?,
        };
        (frame.left < frame.right && frame.top < area.bottom && frame.bottom > area.top)
            .then_some(frame)
    }
}

struct Picture {
    bitmap: Bitmap,
    size: (u32, u32),
    cost: usize,
}

impl Picture {
    fn load(
        image: DocumentImage,
        known: Option<&Pictures>,
        budget: &mut usize,
    ) -> Option<Rc<Self>> {
        let bytes = image.bytes()?;
        if let Some(cached) = known.and_then(|old| old.images.get(&image)) {
            *budget = budget.checked_sub(cached.cost)?;
            return Some(cached.clone());
        }
        let size = dimensions(&bytes)?;
        let cost = bytes.len() + usize::try_from(size.0 * size.1).ok()? * 4;
        *budget = budget.checked_sub(cost)?;
        let bitmap = Bitmap::decode(&bytes)?;
        (bitmap.dimensions()? == size).then(|| Rc::new(Self { bitmap, size, cost }))
    }
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let (w, h) = if let Some(header) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        (
            u32::from_be_bytes(header.get(..4)?.try_into().ok()?),
            u32::from_be_bytes(header.get(4..8)?.try_into().ok()?),
        )
    } else {
        jpeg_dimensions(bytes)?
    };
    ((1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 16 * 1024 * 1024)
        .then_some((w, h))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8])?;
    for _ in 0..256 {
        let [0xff, marker, high, low, ..] = rest else {
            return None;
        };
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let segment = rest.get(4..2 + length)?;
        match *marker {
            0xc0..=0xc2 => {
                let [_, a, b, c, d, ..] = segment else {
                    return None;
                };
                return Some((
                    u16::from_be_bytes([*c, *d]).into(),
                    u16::from_be_bytes([*a, *b]).into(),
                ));
            }
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => rest = &rest[2 + length..],
            _ => return None,
        }
    }
    None
}

struct Pictures {
    anchors: Vec<Anchor>,
    images: HashMap<DocumentImage, Rc<Picture>>,
    engine: Rc<Engine>,
    units: usize,
}

thread_local! {
    static PICTURES: RefCell<HashMap<HWND, Rc<Pictures>>> = RefCell::default();
}

pub(super) fn remove(hwnd: HWND) {
    PICTURES.with_borrow_mut(|map| map.remove(&hwnd));
}

pub(super) fn resize(hwnd: HWND) {
    if PICTURES.with_borrow(|map| map.contains_key(&hwnd)) {
        // SAFETY: Repaint the old and new image bounds on this live child.
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 1) };
    }
}

pub(super) fn before_insert(hwnd: HWND, units: usize) {
    let reset = PICTURES.with_borrow(|map| {
        map.get(&hwnd)
            .is_some_and(|old| units == 0 || old.anchors.first().is_some_and(|a| a.end == units))
    });
    if reset {
        style::space_after(hwnd, units, -1, 0);
    }
}

pub(super) fn sync(hwnd: HWND, next: &TextSnapshot, start: usize, units: usize) {
    let old = PICTURES.with_borrow(|map| map.get(&hwnd).cloned());
    let mut anchors: Vec<_> = {
        let runs = next.suffix_runs(start);
        let text = next.slice(0);
        runs.iter()
            .rev()
            .filter_map(|run| Anchor::new(&text, run))
            .take(MAX_PICTURES)
            .collect()
    };
    if let Some(old) = old.as_ref().filter(|_| start > 0) {
        if anchors.is_empty() && old.anchors.first().is_some_and(|a| a.end < units) {
            return;
        }
        for &anchor in &old.anchors {
            if anchor.end == units && !next.slice(start).starts_with('\n') {
                continue;
            }
            if anchors.len() < MAX_PICTURES {
                anchors.push(anchor);
            } else {
                set_spacing(hwnd, anchor.end, 0);
            }
        }
    }
    if anchors.is_empty() {
        if old.is_some() {
            remove(hwnd);
        }
        return;
    }
    let Some(engine) = old
        .as_ref()
        .map(|old| old.engine.clone())
        .or_else(|| Engine::start(true).map(Rc::new))
    else {
        return;
    };
    let mut budget = CACHE_BYTES;
    let mut images = HashMap::new();
    anchors.retain(|a| {
        if let std::collections::hash_map::Entry::Vacant(entry) = images.entry(a.image) {
            let Some(picture) = Picture::load(a.image, old.as_deref(), &mut budget) else {
                if a.end < units {
                    set_spacing(hwnd, a.end, 0);
                }
                return false;
            };
            entry.insert(picture);
        }
        a.end < units || set_spacing(hwnd, a.end, a.after)
    });
    if anchors.is_empty() {
        remove(hwnd);
    } else {
        let layer = Pictures {
            anchors,
            images,
            engine,
            units: next.utf16_len(),
        };
        PICTURES.with_borrow_mut(|map| map.insert(hwnd, Rc::new(layer)));
    }
}

fn set_spacing(hwnd: HWND, at: usize, after: u16) -> bool {
    isize::try_from(at).is_ok_and(|end| style::space_after(hwnd, at, end, after))
}

fn position(hwnd: HWND, at: usize) -> Option<i32> {
    const EM_POSFROMCHAR: u32 = WM_USER + 38;
    let mut point = POINT { x: 0, y: i32::MIN };
    // SAFETY: The Rich Edit version of EM_POSFROMCHAR writes a full POINT
    // during this synchronous send, using the original UTF-16 character index.
    unsafe {
        SendMessageW(
            hwnd,
            EM_POSFROMCHAR,
            (&raw mut point) as usize,
            isize::try_from(at).ok()?,
        );
    }
    (point.y != i32::MIN).then_some(point.y)
}

fn fitted(frame: RECT, (width, height): (u32, u32)) -> RECT {
    let w = frame.right - frame.left;
    let h = frame.bottom - frame.top;
    let scale = (f64::from(w) / f64::from(width)).min(f64::from(h) / f64::from(height));
    let width = style::pixels(f64::from(width) * scale).max(1);
    let height = style::pixels(f64::from(height) * scale).max(1);
    let left = frame.left + (w - width) / 2;
    let top = frame.top + (h - height) / 2;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

pub(super) fn paint(hwnd: HWND, target: Option<HDC>) {
    let Some(layer) = PICTURES.with_borrow(|map| map.get(&hwnd).cloned()) else {
        return;
    };
    const EM_GETZOOM: u32 = WM_USER + 224;
    let mut area = RECT::default();
    let (mut numerator, mut denominator) = (0u32, 0u32);
    let mut scale = style::scale(hwnd);
    // SAFETY: These synchronous queries write into live stack buffers on the
    // owning thread. Only a DC acquired here is released after painting.
    unsafe {
        SendMessageW(hwnd, EM_GETRECT, 0, (&raw mut area) as isize);
        SendMessageW(
            hwnd,
            EM_GETZOOM,
            (&raw mut numerator) as usize,
            (&raw mut denominator) as isize,
        );
        if numerator > 0 && denominator > 0 {
            scale *= f64::from(numerator) / f64::from(denominator);
        }
        let dc = target.unwrap_or_else(|| GetDC(hwnd));
        if dc.is_null() {
            return;
        }
        for anchor in &layer.anchors {
            let Some(frame) = anchor.frame(hwnd, layer.units, area, scale) else {
                continue;
            };
            if DocumentImage::from_index(anchor.image.index()).is_none() {
                continue;
            }
            let picture = &layer.images[&anchor.image];
            if let Some(fill) = anchor.fill {
                let brush = CreateSolidBrush(style::rgb(fill));
                if !brush.is_null() {
                    FillRect(dc, &frame, brush);
                    DeleteObject(brush);
                }
            }
            picture.bitmap.draw(dc, fitted(frame, picture.size));
        }
        if target.is_none() {
            ReleaseDC(hwnd, dc);
        }
    }
}

#[cfg(test)]
mod tests;
