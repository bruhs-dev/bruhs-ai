mod font;

use super::wide;
use crate::{Font, Rgb, Role, Scene, TextSnapshot, TextStyle, Theme};
use std::{io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[expect(
    clippy::cast_possible_truncation,
    reason = "Win32 coordinates are rounded logical points saturated to signed device pixels"
)]
pub fn pixels(value: f64) -> i32 {
    value.round() as i32
}
pub fn scale(hwnd: HWND) -> f64 {
    // SAFETY: Called on the UI thread while the parent is live.
    f64::from(unsafe { GetDpiForWindow(hwnd) }.max(1)) / 96.
}
pub(super) fn rgb(Rgb(r, g, b): Rgb) -> u32 {
    u32::from_le_bytes([r, g, b, 0])
}

struct Face {
    font: Font,
    family: Vec<u16>,
    weight: i32,
    italic: bool,
    resource: HANDLE,
}
impl Face {
    fn new(font: Font) -> Self {
        let mut face = Self {
            font,
            family: wide(if font == Font::Monospace {
                "Consolas"
            } else {
                "Segoe UI"
            }),
            weight: if font == Font::Bold { 700 } else { 400 },
            italic: false,
            resource: null_mut(),
        };
        if let Font::Embedded(bytes) = font {
            if let (Some(parsed), Ok(size)) = (font::metadata(bytes), u32::try_from(bytes.len())) {
                let mut count = 0;
                // SAFETY: Windows copies the static font bytes. The count
                // output is writable and the registration is process-private.
                let handle = unsafe {
                    AddFontMemResourceEx(bytes.as_ptr().cast(), size, null_mut(), &raw mut count)
                };
                if !handle.is_null() {
                    face.resource = handle;
                    face.family = wide(&parsed.family);
                    face.weight = parsed.weight;
                    face.italic = parsed.italic;
                }
            }
        }
        face
    }
}
impl Drop for Face {
    fn drop(&mut self) {
        if !self.resource.is_null() {
            // SAFETY: Remove exactly this process-private registration once.
            unsafe {
                RemoveFontMemResourceEx(self.resource);
            }
        }
    }
}
pub(super) struct Appearance {
    theme: Option<Theme>,
    surface: HBRUSH,
    window: HBRUSH,
    faces: Vec<Face>,
    fonts: Vec<(TextStyle, i32, HFONT)>,
}
impl Appearance {
    pub fn new(theme: Option<Theme>) -> io::Result<Self> {
        let mut this = Self {
            theme,
            surface: null_mut(),
            window: null_mut(),
            faces: Vec::new(),
            fonts: Vec::new(),
        };
        if let Some(t) = theme {
            // SAFETY: These brushes remain owned until all child windows close.
            unsafe {
                this.window = CreateSolidBrush(rgb(t.window));
                this.surface = CreateSolidBrush(rgb(t.surface));
            }
            if this.window.is_null() || this.surface.is_null() {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(this)
    }
    pub fn color(&self, dc: HDC, role: Role) -> Option<LRESULT> {
        let theme = self.theme?;
        let (bg, brush) = if role == Role::Label {
            (theme.window, self.window)
        } else {
            (theme.surface, self.surface)
        };
        // SAFETY: WM_CTLCOLOR supplies a drawing context valid during dispatch.
        unsafe {
            SetBkColor(dc, rgb(bg));
            if let Some(ink) = theme.body.foreground {
                SetTextColor(dc, rgb(ink));
            }
        }
        Some(brush as isize)
    }
    pub fn erase(&self, hwnd: HWND, dc: HDC, fills: &[crate::Background]) -> Option<LRESULT> {
        if fills.is_empty() && self.theme.is_none() {
            return None;
        }
        let mut r = RECT::default();
        // SAFETY: WM_ERASEBKGND supplies a valid DC for the client area.
        unsafe { GetClientRect(hwnd, &mut r) };
        self.paint_background(dc, fills, scale(hwnd), r, POINT::default());
        Some(1)
    }

    pub fn draw_hit(&self, hwnd: HWND, item: &DRAWITEMSTRUCT, fills: &[crate::Background]) {
        let mut origin = POINT::default();
        // SAFETY: The parent and child share the thread dispatching WM_DRAWITEM.
        // The item DC is valid until we return from that message.
        unsafe {
            MapWindowPoints(item.hwndItem, hwnd, &mut origin, 1);
            self.paint_background(item.hDC, fills, scale(hwnd), item.rcItem, origin);
            if item.itemState & (ODS_FOCUS | ODS_SELECTED) != 0 {
                DrawFocusRect(item.hDC, &item.rcItem);
            }
        }
    }

    fn paint_background(
        &self,
        dc: HDC,
        fills: &[crate::Background],
        dpi: f64,
        r: RECT,
        origin: POINT,
    ) {
        // SAFETY: Both paint messages provide a live DC. The system owns
        // the default brush and we release each temporary layer brush.
        unsafe {
            let base = if self.theme.is_some() {
                self.window
            } else {
                GetSysColorBrush(COLOR_WINDOW)
            };
            FillRect(dc, &r, base);
            for fill in fills.iter().flat_map(crate::Background::layers) {
                let b = fill.bounds;
                let mut rect = RECT {
                    left: pixels(b.x * dpi),
                    top: pixels(b.y * dpi),
                    right: pixels((b.x + b.width) * dpi),
                    bottom: pixels((b.y + b.height) * dpi),
                };
                OffsetRect(&mut rect, -origin.x, -origin.y);
                if rect.left >= r.right
                    || rect.right <= r.left
                    || rect.top >= r.bottom
                    || rect.bottom <= r.top
                {
                    continue;
                }
                let brush = CreateSolidBrush(rgb(fill.color));
                if !brush.is_null() {
                    FillRect(dc, &rect, brush);
                    DeleteObject(brush);
                }
            }
        }
    }
    fn face(&mut self, font: Font) -> &Face {
        if let Some(index) = self.faces.iter().position(|f| f.font == font) {
            return &self.faces[index];
        }
        self.faces.push(Face::new(font));
        self.faces.last().expect("inserted face")
    }
    pub fn font(&mut self, heading: bool, scale: f64) -> io::Result<HFONT> {
        let style = match self.theme {
            Some(t) if heading => t.heading,
            Some(t) => t.body,
            None if heading => TextStyle {
                font: Font::Bold,
                size: 18,
                ..Default::default()
            },
            None => TextStyle::default(),
        };
        self.styled_font(style, scale)
    }
    pub(super) fn styled_font(&mut self, style: TextStyle, scale: f64) -> io::Result<HFONT> {
        let height = -pixels(f64::from(style.size) * scale);
        if let Some((_, _, h)) = self
            .fonts
            .iter()
            .find(|(s, n, _)| *s == style && *n == height)
        {
            return Ok(*h);
        }
        let face = self.face(style.font);
        // SAFETY: The family is nul-terminated and copied during creation.
        let h = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                face.weight,
                face.italic.into(),
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                CLEARTYPE_QUALITY.into(),
                0,
                face.family.as_ptr(),
            )
        };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        self.fonts.push((style, height, h));
        Ok(h)
    }
}
impl Drop for Appearance {
    fn drop(&mut self) {
        // SAFETY: The owning host outlives every window using these GDI objects.
        unsafe {
            for (_, _, font) in self.fonts.drain(..) {
                DeleteObject(font);
            }
            for brush in [self.surface, self.window] {
                if !brush.is_null() {
                    DeleteObject(brush);
                }
            }
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct CharFormat {
    size: u32,
    mask: u32,
    effects: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    pitch: u8,
    family: [u16; 32],
}
const EM_SETCHARFORMAT: u32 = WM_USER + 68;
const EM_SETBKGNDCOLOR: u32 = WM_USER + 67;
const SELECTION: usize = 1;
const FACE_SIZE_COLOR_AND_EFFECTS: u32 = 0xe000000f;

fn format(hwnd: HWND, style: TextStyle, appearance: &mut Appearance, start: usize, end: usize) {
    let face = appearance.face(style.font);
    let mut cf = CharFormat {
        size: u32::try_from(size_of::<CharFormat>()).expect("CHARFORMATW"),
        mask: FACE_SIZE_COLOR_AND_EFFECTS,
        effects: u32::from(face.weight >= 600)
            | (u32::from(face.italic) << 1)
            | (u32::from(style.underline) << 2)
            | (u32::from(style.strikethrough) << 3),
        height: i32::from(style.size) * 15,
        color: style.foreground.map_or(0, rgb),
        ..Default::default()
    };
    let n = face.family.len().min(31);
    cf.family[..n].copy_from_slice(&face.family[..n]);
    // SAFETY: Both messages are synchronous. The selection is in UTF-16
    // units of the text just inserted. CHARFORMATW is live during the send.
    unsafe {
        SendMessageW(
            hwnd,
            EM_SETSEL,
            start,
            isize::try_from(end).expect("run end"),
        );
        SendMessageW(hwnd, EM_SETCHARFORMAT, SELECTION, (&raw const cf) as isize);
    }
}

#[repr(C)]
#[derive(Default)]
struct ParagraphFormat {
    size: u32,
    mask: u32,
    numbering: u16,
    reserved: u16,
    indents: [i32; 3],
    alignment: u16,
    tab_count: i16,
    tabs: [i32; 32],
    before: i32,
    after: i32,
    line_spacing: i32,
    style: i16,
    spacing_rule: u8,
    outline_level: u8,
    shading_numbering_and_borders: [u16; 8],
}

fn align(hwnd: HWND, start: usize, end: isize, centered: bool) {
    const PFM_ALIGNMENT: u32 = 8;
    const PFA_LEFT: u16 = 1;
    const PFA_CENTER: u16 = 3;
    paragraph(
        hwnd,
        start,
        end,
        ParagraphFormat {
            mask: PFM_ALIGNMENT,
            alignment: if centered { PFA_CENTER } else { PFA_LEFT },
            ..Default::default()
        },
    );
}

pub(super) fn space_after(hwnd: HWND, start: usize, end: isize, points: u16) -> bool {
    const PFM_SPACEAFTER: u32 = 0x80;
    paragraph(
        hwnd,
        start,
        end,
        ParagraphFormat {
            mask: PFM_SPACEAFTER,
            after: i32::from(points) * 15,
            ..Default::default()
        },
    )
}

fn paragraph(hwnd: HWND, start: usize, end: isize, mut format: ParagraphFormat) -> bool {
    const EM_SETPARAFORMAT: u32 = WM_USER + 71;
    format.size = u32::try_from(size_of::<ParagraphFormat>()).expect("PARAFORMAT2");
    // SAFETY: The control copies this PARAFORMAT2 synchronously. An empty
    // selection changes only the paragraph containing the UTF-16 offset.
    unsafe {
        SendMessageW(hwnd, EM_SETSEL, start, end);
        SendMessageW(hwnd, EM_SETPARAFORMAT, 0, (&raw const format) as isize) != 0
    }
}

pub fn document(
    hwnd: HWND,
    appearance: &mut Appearance,
    shown: &mut Option<TextSnapshot>,
    next: &TextSnapshot,
) {
    let delta = shown
        .as_ref()
        .and_then(|old| next.appended_since(old).map(|n| (n, old.utf16_len())));
    let (start, units) = delta.unwrap_or_default();
    if delta.is_some() && units == next.utf16_len() {
        return;
    }
    let insert = wide(&next.slice(start).replace('\n', "\r"));
    let previous = shown.as_ref().filter(|old| next.same_document(old));
    let mut selected = 0..0;
    let mut top = None;
    let first;
    // SAFETY: All messages target our local Rich Edit control. Text buffers
    // and selection outputs remain valid for the synchronous calls.
    unsafe {
        SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
        first = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        if let Some(old) = previous {
            let (mut anchor, mut head) = (0u32, 0u32);
            SendMessageW(
                hwnd,
                EM_GETSEL,
                (&raw mut anchor) as usize,
                (&raw mut head) as isize,
            );
            let range =
                usize::try_from(anchor).expect("anchor")..usize::try_from(head).expect("head");
            selected = next.remap_utf16(old, range).unwrap_or(0..0);
            if delta.is_none() {
                let index =
                    SendMessageW(hwnd, EM_LINEINDEX, usize::try_from(first).unwrap_or(0), 0);
                top = usize::try_from(index)
                    .ok()
                    .and_then(|at| next.remap_utf16(old, at..at));
            }
        }
        if let Some(t) = appearance.theme {
            SendMessageW(
                hwnd,
                EM_SETBKGNDCOLOR,
                0,
                isize::try_from(rgb(t.surface)).expect("COLORREF"),
            );
        }
        super::pictures::before_insert(hwnd, units);
        SendMessageW(hwnd, EM_SETSEL, units, -1);
        SendMessageW(hwnd, EM_REPLACESEL, 0, insert.as_ptr() as isize);
    }
    format(
        hwnd,
        appearance.theme.map(|t| t.body).unwrap_or_default(),
        appearance,
        units,
        next.utf16_len(),
    );
    for run in next.suffix_runs(start).iter() {
        format(hwnd, run.style, appearance, run.utf16.start, run.utf16.end);
    }
    if shown
        .as_ref()
        .and_then(TextSnapshot::line_numbers)
        .is_some_and(|n| !n.dividers.is_empty())
    {
        align(hwnd, 0, -1, false);
    }
    if let Some(numbers) = next.line_numbers() {
        for &i in &numbers.dividers {
            let start = numbers.lines[i].utf16;
            align(hwnd, start, isize::try_from(start).expect("divider"), true);
        }
    }
    super::pictures::sync(hwnd, next, start, units);
    // SAFETY: The mapped range and anchor are UTF-16 offsets inside the
    // inserted content. These messages only access our own control.
    unsafe {
        SendMessageW(
            hwnd,
            EM_SETSEL,
            selected.start,
            isize::try_from(selected.end).expect("head"),
        );
        if previous.is_some() || next.starts_at_top() {
            let target = if let Some(top) = top {
                SendMessageW(hwnd, EM_LINEFROMCHAR, top.start, 0).max(0)
            } else if previous.is_some() {
                first
            } else {
                0
            };
            let now = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
            SendMessageW(hwnd, EM_LINESCROLL, 0, target - now);
        }
        SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
    *shown = Some(next.clone());
}

pub fn paint(hwnd: HWND, scene: &Scene) {
    let mut ps = PAINTSTRUCT::default();
    let mut r = RECT::default();
    // SAFETY: Within WM_PAINT, pair BeginPaint/EndPaint. FillRect does not
    // retain the brush and clips each instance to the invalidated region.
    unsafe {
        let dc = BeginPaint(hwnd, &mut ps);
        GetClientRect(hwnd, &mut r);
        let fill = |bounds: RECT, color| {
            let brush = CreateSolidBrush(color);
            if !brush.is_null() {
                FillRect(dc, &bounds, brush);
                DeleteObject(brush);
            }
        };
        fill(r, rgb(scene.background));
        for &[x, y, w, h, red, g, b, _] in scene.instances() {
            let px = |n: f32| pixels(f64::from(n) * f64::from(r.right));
            let py = |n: f32| pixels(f64::from(n) * f64::from(r.bottom));
            let part =
                |v: f32| u32::try_from(pixels(f64::from(v) * 255.)).expect("normalized channel");
            fill(
                RECT {
                    left: px(x),
                    top: py(y),
                    right: px(x + w),
                    bottom: py(y + h),
                },
                part(red) | (part(g) << 8) | (part(b) << 16),
            );
        }
        EndPaint(hwnd, &ps);
    }
}
