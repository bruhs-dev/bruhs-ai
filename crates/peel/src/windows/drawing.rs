use super::style;
use crate::{DrawItem, Drawing, Rect};
use std::{collections::HashMap, ffi::c_void, ptr::null_mut};
use windows_sys::{
    core::{w, IUnknown_Vtbl},
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{Gdi::*, GdiPlus as gp},
        UI::{Shell::SHCreateMemStream, WindowsAndMessaging::GetClientRect},
    },
};

pub(super) struct Engine(usize);

impl Engine {
    pub(super) fn start(builtin_codecs_only: bool) -> Option<Self> {
        let mut token = 0;
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: builtin_codecs_only.into(),
            ..Default::default()
        };
        // SAFETY: GDI+ receives a version-one input and writes its token before returning.
        let status = unsafe { gp::GdiplusStartup(&mut token, &input, null_mut()) };
        (status == gp::Ok).then(|| Self(token))
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: All cached images drop before their owning engine on the UI thread.
        unsafe { gp::GdiplusShutdown(self.0) }
    }
}

pub(super) struct Bitmap {
    image: *mut gp::GpImage,
    stream: *mut c_void,
}
impl Bitmap {
    pub(super) fn dimensions(&self) -> Option<(u32, u32)> {
        let (mut width, mut height) = (0, 0);
        // SAFETY: The loaded image and writable outputs live through both queries.
        unsafe {
            (gp::GdipGetImageWidth(self.image, &mut width) == gp::Ok
                && gp::GdipGetImageHeight(self.image, &mut height) == gp::Ok)
                .then_some((width, height))
        }
    }

    pub(super) fn draw(&self, dc: HDC, rect: RECT) {
        let mut graphics = null_mut();
        // SAFETY: The caller owns the DC through this draw. The engine, image
        // and its stream remain live until after the graphics object is deleted.
        unsafe {
            if gp::GdipCreateFromHDC(dc, &mut graphics) == gp::Ok {
                gp::GdipSetPageUnit(graphics, gp::UnitPixel);
                gp::GdipSetInterpolationMode(graphics, gp::InterpolationModeHighQualityBicubic);
                gp::GdipDrawImageRectI(
                    graphics,
                    self.image,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                );
                gp::GdipDeleteGraphics(graphics);
            }
        }
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let count = u32::try_from(bytes.len()).ok()?;
        if count == 0 {
            return None;
        }
        // SAFETY: The stream copies count readable bytes and stays alive through GDI+ disposal.
        unsafe {
            let stream = SHCreateMemStream(bytes.as_ptr(), count);
            if stream.is_null() {
                return None;
            }
            let mut item = Self {
                image: null_mut(),
                stream,
            };
            let mut image = null_mut();
            if gp::GdipLoadImageFromStream(stream, &mut image) != gp::Ok {
                return None;
            }
            item.image = image;
            Some(item)
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: The image, if loaded, owns no caller buffers. Release the one
        // reference returned by SHCreateMemStream through the IUnknown prefix.
        unsafe {
            if !self.image.is_null() {
                gp::GdipDisposeImage(self.image);
            }
            let vtable = *self.stream.cast::<*const IUnknown_Vtbl>();
            ((*vtable).Release)(self.stream);
        }
    }
}
pub(super) struct Layer {
    drawing: Drawing,
    images: HashMap<*const u8, Option<Bitmap>>,
    points: Vec<gp::PointF>,
    _engine: Engine,
}
impl Layer {
    pub(super) fn new(drawing: &Drawing) -> std::io::Result<Self> {
        let engine = Engine::start(false)
            .ok_or_else(|| std::io::Error::other("Windows drawing services unavailable"))?;
        Ok(Self {
            drawing: drawing.clone(),
            images: HashMap::new(),
            points: Vec::new(),
            _engine: engine,
        })
    }

    pub(super) fn sync(&mut self, drawing: &Drawing) -> bool {
        if self.drawing.same_snapshot(drawing) {
            return false;
        }
        if !self.images.is_empty() {
            let keep = drawing.image_keys();
            self.images.retain(|k, _| keep.contains(k));
        }
        self.drawing = drawing.clone();
        true
    }

    pub(super) fn paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let mut r = RECT::default();
        // SAFETY: WM_PAINT owns the live window. Restore the previous bitmap before
        // deleting the back buffer and pair each DC with its matching release.
        unsafe {
            let dc = BeginPaint(hwnd, &mut ps);
            if !dc.is_null() && GetClientRect(hwnd, &mut r) != 0 && r.right > 0 && r.bottom > 0 {
                let memory = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, r.right, r.bottom);
                let old = if !memory.is_null() && !bitmap.is_null() {
                    SelectObject(memory, bitmap)
                } else {
                    null_mut()
                };
                let buffered = !old.is_null() && old.addr() != usize::MAX;
                let target = if buffered { memory } else { dc };
                let mut g = null_mut();
                if gp::GdipCreateFromHDC(target, &mut g) == gp::Ok {
                    gp::GdipSetPageUnit(g, gp::UnitPixel);
                    gp::GdipSetSmoothingMode(g, gp::SmoothingModeAntiAlias);
                    let scale = coord(style::scale(hwnd));
                    gp::GdipScaleWorldTransform(g, scale, scale, gp::MatrixOrderPrepend);
                    gp::GdipGraphicsClear(g, argb(self.drawing.background));
                    let items = self.drawing.items.clone();
                    for item in items.iter() {
                        self.item(g, item);
                    }
                    gp::GdipDeleteGraphics(g);
                    if buffered {
                        BitBlt(dc, 0, 0, r.right, r.bottom, memory, 0, 0, SRCCOPY);
                    }
                }
                if buffered {
                    SelectObject(memory, old);
                }
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                if !memory.is_null() {
                    DeleteDC(memory);
                }
            }
            EndPaint(hwnd, &ps);
        }
    }

    fn item(&mut self, g: *mut gp::GpGraphics, item: &DrawItem) {
        match item {
            DrawItem::Path {
                points,
                closed,
                fill,
                stroke,
            } => {
                let Ok(count) = i32::try_from(points.len()) else {
                    return;
                };
                if count < 2 || !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
                    return;
                }
                self.points.clear();
                self.points.extend(points.iter().map(|&(x, y)| gp::PointF {
                    X: coord(x),
                    Y: coord(y),
                }));
                let ptr = self.points.as_ptr();
                // SAFETY: The point array is stable for the synchronous drawing calls.
                // Every acquired pen and brush is deleted after its last use.
                unsafe {
                    if let Some(c) = fill.filter(|_| count > 2) {
                        brush(c, |ink| {
                            gp::GdipFillPolygon(g, ink, ptr, count, gp::FillModeWinding);
                        });
                    }
                    if let Some((color, width)) = stroke.filter(|(_, w)| w.is_finite() && *w > 0.) {
                        let mut pen = null_mut();
                        if gp::GdipCreatePen1(argb(color), coord(width), gp::UnitWorld, &mut pen)
                            == gp::Ok
                        {
                            if *closed && count > 2 {
                                gp::GdipDrawPolygon(g, pen, ptr, count);
                            } else {
                                gp::GdipDrawLines(g, pen, ptr, count);
                            }
                            gp::GdipDeletePen(pen);
                        }
                    }
                }
            }
            DrawItem::Image {
                bounds,
                rotation,
                bytes,
            } => {
                if let Some(bitmap) = self
                    .images
                    .entry(bytes.as_ptr())
                    .or_insert_with(|| Bitmap::decode(bytes))
                {
                    rotated(g, bounds, *rotation, |rect| {
                        // SAFETY: The cached image and its stream outlive this draw call.
                        unsafe {
                            gp::GdipDrawImageRect(
                                g,
                                bitmap.image,
                                rect.X,
                                rect.Y,
                                rect.Width,
                                rect.Height,
                            );
                        }
                    })
                }
            }
            DrawItem::Text {
                bounds,
                rotation,
                text,
                size,
                color,
                centered,
            } => {
                if text.is_empty() || !size.is_finite() || *size <= 0. {
                    return;
                }
                let units: Vec<_> = text.encode_utf16().collect();
                let Ok(len) = i32::try_from(units.len()) else {
                    return;
                };
                rotated(g, bounds, *rotation, |rect| {
                    brush(*color, |ink| {
                        let mut family = null_mut();
                        let mut font = null_mut();
                        let mut format = null_mut();
                        // SAFETY: The UTF-16 buffer covers len code units. The graphics,
                        // format, font and brush remain live until GdipDrawString returns.
                        unsafe {
                            if gp::GdipCreateFontFamilyFromName(
                                w!("Segoe UI"),
                                null_mut(),
                                &mut family,
                            ) != gp::Ok
                                && gp::GdipGetGenericFontFamilySansSerif(&mut family) != gp::Ok
                            {
                                return;
                            }
                            if gp::GdipCreateFont(
                                family,
                                coord(*size),
                                gp::FontStyleRegular,
                                gp::UnitPixel,
                                &mut font,
                            ) == gp::Ok
                            {
                                if gp::GdipCreateStringFormat(
                                    gp::StringFormatFlagsNoClip | gp::StringFormatFlagsNoWrap,
                                    0,
                                    &mut format,
                                ) == gp::Ok
                                {
                                    gp::GdipSetStringFormatAlign(
                                        format,
                                        if *centered {
                                            gp::StringAlignmentCenter
                                        } else {
                                            gp::StringAlignmentNear
                                        },
                                    );
                                    gp::GdipSetStringFormatLineAlign(
                                        format,
                                        gp::StringAlignmentCenter,
                                    );
                                    gp::GdipDrawString(
                                        g,
                                        units.as_ptr(),
                                        len,
                                        font,
                                        &rect,
                                        format,
                                        ink,
                                    );
                                    gp::GdipDeleteStringFormat(format);
                                }
                                gp::GdipDeleteFont(font);
                            }
                            gp::GdipDeleteFontFamily(family);
                        }
                    })
                });
            }
        }
    }
}

fn brush(color: [u8; 4], draw: impl FnOnce(*mut gp::GpBrush)) {
    let mut ink = null_mut();
    // SAFETY: The engine is active and a solid fill is a GDI+ brush. The
    // callback uses the pointer synchronously and does not retain it.
    unsafe {
        if gp::GdipCreateSolidFill(argb(color), &mut ink) == gp::Ok {
            draw(ink.cast());
            gp::GdipDeleteBrush(ink.cast());
        }
    }
}
fn rotated(g: *mut gp::GpGraphics, r: &Rect, angle: f64, draw: impl FnOnce(gp::RectF)) {
    if ![r.x, r.y, r.width, r.height, angle]
        .into_iter()
        .all(f64::is_finite)
        || r.width <= 0.
        || r.height <= 0.
    {
        return;
    }
    let mut saved = 0;
    // SAFETY: The graphics object belongs to this paint call. Restore its
    // original world transform before the next display list command.
    unsafe {
        if gp::GdipSaveGraphics(g, &mut saved) != gp::Ok {
            return;
        }
        gp::GdipTranslateWorldTransform(
            g,
            coord(r.x + r.width / 2.),
            coord(r.y + r.height / 2.),
            gp::MatrixOrderPrepend,
        );
        gp::GdipRotateWorldTransform(g, coord(angle.to_degrees()), gp::MatrixOrderPrepend);
        draw(gp::RectF {
            X: coord(-r.width / 2.),
            Y: coord(-r.height / 2.),
            Width: coord(r.width),
            Height: coord(r.height),
        });
        gp::GdipRestoreGraphics(g, saved);
    }
}
fn argb([r, g, b, a]: [u8; 4]) -> u32 {
    u32::from_be_bytes([a, r, g, b])
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "GDI+ path coordinates use single precision"
)]
fn coord(value: f64) -> f32 {
    value as f32
}
