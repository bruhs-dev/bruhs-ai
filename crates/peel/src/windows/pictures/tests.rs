use super::*;
use crate::{reference::Frame, Paragraph, TextBuffer, TextStyle};
use std::{
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetModuleHandleW, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        UI::{
            Controls::{EM_GETSEL, EM_SETSEL},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, ES_MULTILINE, ES_READONLY, WS_CHILD, WS_POPUP,
            },
        },
    },
};

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    Frame::from_rgba(8, 4, &[255, 0, 0, 255].repeat(32))
        .unwrap()
        .write_png(&mut bytes)
        .unwrap();
    bytes
}

fn decorated(image: DocumentImage) -> TextBuffer {
    let mut text = TextBuffer::default();
    text.set_paragraph(Some(Paragraph {
        after: 80,
        inset: 12,
        end_inset: 16,
        decoration: Some(TextDecoration::Image {
            image,
            height: 64,
            gap: 8,
            fill: Some(Rgb(0, 0, 255)),
        }),
        ..Default::default()
    }));
    text
}

#[test]
fn preflight_rejects_external_sources_truncated_headers_and_excessive_pixel_counts() {
    assert_eq!(dimensions(b"https://invalid.example/test.jpg"), None);
    assert_eq!(
        dimensions(br#"<svg><image href="file:///C:/image.png"/></svg>"#),
        None
    );
    let mut bytes = png();
    assert_eq!(dimensions(&bytes), Some((8, 4)));
    assert_eq!(dimensions(&bytes[..23]), None);
    for (w, h) in [(0u32, 5u32), (8193, 1), (8192, 2049), (u32::MAX, u32::MAX)] {
        bytes[16..20].copy_from_slice(&w.to_be_bytes());
        bytes[20..24].copy_from_slice(&h.to_be_bytes());
        assert_eq!(dimensions(&bytes), None);
    }
    let jpeg = [
        0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc2, 0, 7, 8, 1, 2, 3, 4,
    ];
    assert_eq!(dimensions(&jpeg), Some((772, 258)));
    assert_eq!(dimensions(&jpeg[..16]), None);
    assert_eq!(dimensions(&[0xff, 0xd8, 0xff, 0xe0, 0, 1]), None);
}

#[test]
fn a_split_caption_and_its_styled_line_break_have_one_utf16_anchor() {
    let image = DocumentImage::new(Arc::from(&b"split picture"[..])).unwrap();
    let mut text = decorated(image);
    for part in ["📷 ", "résumé", "\n"] {
        text.push_styled(part, TextStyle::default());
    }
    let snapshot = text.snapshot();
    let anchors: Vec<_> = snapshot
        .runs()
        .iter()
        .filter_map(|run| Anchor::new(&snapshot.slice(0), run))
        .map(|a| a.end)
        .collect();
    assert_eq!(anchors, [9]);
    assert_eq!(snapshot.text(), "📷 résumé\n");
    image.release();
}

#[test]
fn aspect_fit_centers_portraits_and_landscapes() {
    let frame = RECT {
        left: 12,
        top: 30,
        right: 112,
        bottom: 110,
    };
    let rect = |r: RECT| (r.left, r.top, r.right, r.bottom);
    assert_eq!(rect(fitted(frame, (5, 10))), (42, 30, 82, 110));
    assert_eq!(rect(fitted(frame, (800, 400))), (12, 45, 112, 95));
}

struct Document {
    library: HMODULE,
    parent: HWND,
    hwnd: HWND,
}

impl Document {
    fn new() -> Self {
        // SAFETY: The hidden parent and child live on this thread. The system
        // library and static class names remain valid through destruction.
        unsafe {
            let library =
                LoadLibraryExW(w!("msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            assert!(!library.is_null());
            let instance = GetModuleHandleW(null());
            let parent = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                800,
                600,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!parent.is_null());
            let hwnd = CreateWindowExW(
                0,
                w!("RICHEDIT50W"),
                null(),
                WS_CHILD | u32::try_from(ES_MULTILINE | ES_READONLY).unwrap(),
                0,
                0,
                800,
                600,
                parent,
                null_mut(),
                instance,
                null(),
            );
            assert!(!hwnd.is_null());
            Self {
                library,
                parent,
                hwnd,
            }
        }
    }

    fn pixel(&self, x: i32, y: i32) -> u32 {
        // SAFETY: Restore the original bitmap before disposing of the test
        // surface and release the borrowed window DC after painting.
        unsafe {
            let dc = GetDC(self.hwnd);
            let memory = CreateCompatibleDC(dc);
            let surface = CreateCompatibleBitmap(dc, 800, 600);
            let old = SelectObject(memory, surface);
            paint(self.hwnd, Some(memory));
            let pixel = GetPixel(memory, x, y);
            SelectObject(memory, old);
            DeleteObject(surface);
            DeleteDC(memory);
            ReleaseDC(self.hwnd, dc);
            pixel
        }
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        remove(self.hwnd);
        // SAFETY: The parent owns the child and both are gone before unloading.
        unsafe {
            DestroyWindow(self.parent);
            FreeLibrary(self.library);
        }
    }
}

#[test]
fn rich_edit_paints_below_the_caption_preserving_selection_and_clears_spacing_on_replacement() {
    let control = Document::new();
    let hwnd = control.hwnd;
    let image = DocumentImage::new(Arc::from(png())).unwrap();
    let mut text = decorated(image);
    text.push_styled("📷 Chart", TextStyle::default());
    let mut appearance = style::Appearance::new(None).unwrap();
    let mut shown = None;
    style::document(hwnd, &mut appearance, &mut shown, &text.snapshot());
    let scale = style::scale(hwnd);
    assert_eq!(
        control.pixel(400, position(hwnd, 7).unwrap() + style::pixels(61. * scale)),
        style::rgb(Rgb(255, 0, 0))
    );
    // SAFETY: Select the caption after the surrogate pair and space.
    unsafe { SendMessageW(hwnd, EM_SETSEL, 3, 8) };
    text.push_styled("\n", TextStyle::default());
    style::document(hwnd, &mut appearance, &mut shown, &text.snapshot());
    text.push("more\nend");
    style::document(hwnd, &mut appearance, &mut shown, &text.snapshot());
    // SAFETY: This small selection fits both halves of the packed result.
    let selected = unsafe { SendMessageW(hwnd, EM_GETSEL, 0, 0) };
    assert_eq!(selected, 3 | (8 << 16));
    assert_eq!(
        super::super::text(hwnd)
            .replace("\r\n", "\n")
            .replace('\r', "\n"),
        text.snapshot().text()
    );
    let below = position(hwnd, 9).unwrap();
    let following = position(hwnd, 14).unwrap();
    assert!(below - position(hwnd, 8).unwrap() >= style::pixels(80. * scale));
    assert!(following - below < style::pixels(80. * scale));
    assert_eq!(
        control.pixel(400, below - style::pixels(40. * scale)),
        style::rgb(Rgb(255, 0, 0))
    );
    let mut plain = TextBuffer::default();
    plain.push(&text.snapshot().text());
    style::document(hwnd, &mut appearance, &mut shown, &plain.snapshot());
    assert!(position(hwnd, 9).unwrap() < below);
    assert!(PICTURES.with_borrow(|map| !map.contains_key(&hwnd)));
    image.release();
}

#[test]
fn repeated_handles_share_one_bitmap_and_only_recent_captions_get_space() {
    let control = Document::new();
    let hwnd = control.hwnd;
    let mut bytes = Vec::new();
    Frame::from_rgba(1, 1, &[12, 34, 56, 255])
        .unwrap()
        .write_png(&mut bytes)
        .unwrap();
    let image = DocumentImage::new(Arc::from(bytes)).unwrap();
    let mut text = decorated(image);
    for _ in 0..=MAX_PICTURES {
        text.push_styled("x\n", TextStyle::default());
    }
    let mut appearance = style::Appearance::new(None).unwrap();
    let mut shown = None;
    style::document(hwnd, &mut appearance, &mut shown, &text.snapshot());
    PICTURES.with_borrow(|map| {
        let layer = &map[&hwnd];
        assert_eq!(layer.images.len(), 1);
        assert_eq!(layer.anchors.len(), MAX_PICTURES);
        assert_eq!(layer.anchors.last().unwrap().end, 3);
        let mut too_small = layer.images[&image].cost - 1;
        assert!(Picture::load(image, Some(layer), &mut too_small).is_none());
    });
    image.release();
    text.push_styled("gone", TextStyle::default());
    style::document(hwnd, &mut appearance, &mut shown, &text.snapshot());
    assert!(PICTURES.with_borrow(|map| !map.contains_key(&hwnd)));
}
