mod atlas;
mod geometry;
mod pacing;
use super::{drawing_font, label, Canvas};
use crate::macos::metal::Pipeline;
use crate::retained::{origin, Cache};
use crate::{DrawItem, Drawing};
use objc2::{rc::Retained, runtime::ProtocolObject, AllocAnyThread};
use objc2_app_kit::{NSAffineTransformNSAppKitAdditions, NSAttributedStringNSStringDrawing};
use objc2_app_kit::{NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext};
use objc2_foundation::{NSAffineTransform, NSSize};
use objc2_metal::*;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer, CATransaction};
use std::time::{Duration, Instant};
use std::{ptr::NonNull, rc::Rc};

type Device = ProtocolObject<dyn MTLDevice>;
type Texture = Retained<ProtocolObject<dyn MTLTexture>>;
const MAX_BYTES: usize = 32 * 1024 * 1024;

struct Raster {
    texture: Texture,
    offset: [f64; 2],
    size: [f64; 2],
}

enum Ink {
    Sprite(Raster),
    Text(atlas::Run),
}

enum Command {
    Sprite(Texture, [f32; 4]),
    Shapes(std::ops::Range<usize>, Option<usize>),
}

type Shape = [[f32; 4]; 4];

#[expect(
    clippy::cast_possible_truncation,
    reason = "The Metal vertex ABI uses 32-bit floats for bounded pixel coordinates"
)]
fn vertex(v: f64) -> f32 {
    v as f32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Integral pixel counts are checked against both limits before conversion"
)]
fn dimension(v: f64) -> Option<usize> {
    (1.0..=4096.).contains(&v).then_some(v as usize)
}

fn premultiply(rgba: [u8; 4]) -> [f32; 4] {
    let [r, g, b, a] = rgba.map(|c| f32::from(c) / 255.);
    [r * a, g * a, b * a, a]
}

fn shape(item: &DrawItem, scale: f64, size: NSSize) -> Option<(Shape, [f32; 2])> {
    let DrawItem::Path {
        points,
        closed,
        fill,
        stroke,
    } = item
    else {
        return None;
    };
    let (ink, width) = stroke.unwrap_or(([0; 4], 0.));
    let mut third = None;
    let (kind, xy) = match *points.as_slice() {
        [(x, y), (a, b), (u, v)] if *closed && fill.is_some() && stroke.is_none() => {
            if ((a - x) * (v - y) - (b - y) * (u - x)).abs() < 1e-9
                || (u * scale).abs() > 1_000_000.
                || (v * scale).abs() > 1_000_000.
                || !u.is_finite()
                || !v.is_finite()
            {
                return None;
            }
            third = Some([vertex((u - x) * scale), vertex((v - y) * scale), 0., 0.]);
            (2., [x, y, a, b])
        }
        [(x, y), (u, v)] if !closed && width > 0. && (x != u || y != v) => (1., [x, y, u, v]),
        [(x, y), (a, b), (u, v), (c, d)]
            if *closed
                && x != u
                && y != v
                && ((x == a && b == v && c == u && y == d)
                    || (x == c && d == v && a == u && y == b)) =>
        {
            (0., [x.min(u), y.min(v), x.max(u), y.max(v)])
        }
        _ => return None,
    };
    let xy = xy.map(|v| v * scale);
    let width = width * scale;
    if !xy.iter().all(|v| v.abs() <= 1_000_000.) || !(0.0..=65536.).contains(&width) {
        return None;
    }
    let [x, y, u, v] = xy;
    Some((
        [
            [0., 0., vertex(u - x), vertex(v - y)],
            premultiply(fill.unwrap_or([0; 4])),
            third.unwrap_or_else(|| premultiply(ink)),
            [vertex(width), kind, vertex(size.width), vertex(size.height)],
        ],
        [vertex(x), vertex(y)],
    ))
}

pub(super) struct Compositor {
    pipeline: Rc<Pipeline>,
    layer: Retained<CAMetalLayer>,
    cache: Cache<Ink>,
    atlas: atlas::Atlas,
    empty: Texture,
    placements: Vec<[f32; 2]>,
    slots: [geometry::Geometry; 2],
    slot: usize,
    pacer: pacing::Pacer,
    uploads: usize,
    commands: Vec<Command>,
    shapes: Vec<Shape>,
}

impl Drop for Compositor {
    fn drop(&mut self) {
        self.layer.removeFromSuperlayer();
    }
}

impl Compositor {
    pub(super) fn requested() -> Option<Self> {
        if std::env::var_os("PEEL_RENDERER").as_deref() != Some("hybrid".as_ref()) {
            return None;
        }
        Self::new()
    }

    fn new() -> Option<Self> {
        let pipeline = Pipeline::sprites().ok()?;
        let device = pipeline.queue.device();
        if !device.hasUnifiedMemory() {
            return None;
        }
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        Some(Self {
            pipeline,
            layer,
            cache: Cache::new(MAX_BYTES - atlas::LIMIT),
            atlas: atlas::Atlas::default(),
            empty: bitmap(&device, 1, 1, 1., [0., 0.], false, || {})?.0,
            placements: Vec::new(),
            slots: Default::default(),
            slot: 0,
            pacer: pacing::Pacer::default(),
            uploads: 0,
            commands: Vec::new(),
            shapes: Vec::new(),
        })
    }

    pub(super) fn set_font(&mut self, font: crate::Font) {
        if self.atlas.font != font {
            self.cache = Cache::new(MAX_BYTES - atlas::LIMIT);
            self.atlas = atlas::Atlas::default();
            self.atlas.font = font;
        }
    }

    fn prepare(
        &mut self,
        data: &Drawing,
        scale: f64,
        size: NSSize,
        render: impl Fn(&DrawItem),
    ) -> Option<()> {
        self.commands.clear();
        self.shapes.clear();
        self.placements.clear();
        self.atlas.begin(scale);
        self.uploads = 0;
        self.cache.begin(scale);
        let device = self.pipeline.queue.device();
        for item in data.items.iter() {
            if matches!(item, DrawItem::Path{points,..} if points.is_empty())
                || matches!(item,DrawItem::Text{text,..} if text.is_empty())
            {
                continue;
            }
            if let Some((primitive, origin)) = shape(item, scale, size) {
                self.placements.push(origin);
                self.shapes.push(primitive);
                extend(
                    &mut self.commands,
                    self.shapes.len() - 1..self.shapes.len(),
                    None,
                );
                continue;
            }
            let (x, y) = origin(item)?;
            let ink = self.cache.resolve(item, || {
                if let Some(run) = self.atlas.shape(&device, item) {
                    let bytes = size_of_val(run.glyphs.as_slice());
                    return Some((Ink::Text(run), bytes));
                }
                let (raster, bytes) = rasterize(&device, item, scale, self.atlas.font, &render)?;
                self.uploads += 1;
                Some((Ink::Sprite(raster), bytes))
            })?;
            let raster = match ink {
                Ink::Sprite(raster) => raster,
                Ink::Text(run) => {
                    let start = self.shapes.len();
                    let cell = self.atlas.pages[run.page].cell;
                    let (x, y) = (vertex((x * scale).round()), vertex((y * scale).round()));
                    for glyph in &run.glyphs {
                        self.placements
                            .push([x + glyph.offset[0], y + glyph.offset[1]]);
                        self.shapes.push([
                            [0., 0., cell, cell],
                            run.color,
                            [glyph.uv[0], glyph.uv[1], 0., 0.],
                            [0., 3., vertex(size.width), vertex(size.height)],
                        ]);
                    }
                    extend(&mut self.commands, start..self.shapes.len(), Some(run.page));
                    continue;
                }
            };
            let rect = [
                ((x * scale).round() + raster.offset[0]) / size.width,
                ((y * scale).round() + raster.offset[1]) / size.height,
                raster.size[0] / size.width,
                raster.size[1] / size.height,
            ];
            self.commands
                .push(Command::Sprite(raster.texture.clone(), rect.map(vertex)));
        }
        self.uploads += self.atlas.uploads;
        Some(())
    }

    pub(super) fn wake(&mut self) -> bool {
        self.pacer.wake()
    }

    pub(super) fn paint(&mut self, view: &Canvas, data: &Drawing) -> bool {
        let Some(parent) = view.layer() else {
            return false;
        };
        let bounds = view.bounds();
        let backing = view.convertRectToBacking(bounds).size;
        let size = NSSize::new(backing.width.round(), backing.height.round());
        if size.width < 1. || size.height < 1. {
            return true;
        }
        let start = Instant::now();
        let hz = view
            .window()
            .and_then(|w| w.screen())
            .map_or(60, |s| s.maximumFramesPerSecond());
        let interval = Duration::from_secs(1) / u32::try_from(hz.clamp(1, 480)).unwrap_or(60);
        match self.pacer.admit(
            start,
            interval,
            self.slots.each_ref().map(geometry::Geometry::ready),
        ) {
            pacing::Admission::Draw(slot) => self.slot = slot,
            pacing::Admission::Wake(delay) => {
                view.defer_display(delay);
                return true;
            }
            pacing::Admission::Pending => return true,
        }
        let scale = backing.width / bounds.size.width;
        if data.background[3] != 255
            || !scale.is_finite()
            || scale <= 0.
            || self
                .prepare(data, scale, size, |i| view.render(i))
                .is_none()
        {
            return false;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.layer.setFrame(bounds);
        self.layer.setContentsScale(scale);
        self.layer.setDrawableSize(size);
        if self.layer.superlayer().is_none() {
            parent.addSublayer(&self.layer);
        }
        CATransaction::commit();
        let Some(drawable) = self.layer.nextDrawable() else {
            return false;
        };
        let Some(buffer) = self.encode(&drawable.texture(), data.background) else {
            return false;
        };
        buffer.presentDrawable(ProtocolObject::from_ref(&*drawable));
        self.slots[self.slot].submit(&buffer);
        buffer.commit();
        self.pacer.submitted(start, start.elapsed());
        true
    }

    fn encode(
        &mut self,
        texture: &ProtocolObject<dyn MTLTexture>,
        background: [u8; 4],
    ) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        let instances =
            self.slots[self.slot].upload(&self.pipeline.queue.device(), &self.shapes)?;
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: The pipeline has one BGRA color attachment at index zero.
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(texture));
        target.setLoadAction(MTLLoadAction::Clear);
        target.setStoreAction(MTLStoreAction::Store);
        let [r, g, b, a] = background.map(|v| f64::from(v) / 255.);
        target.setClearColor(MTLClearColor {
            red: r,
            green: g,
            blue: b,
            alpha: a,
        });
        let buffer = self.pipeline.queue.commandBuffer()?;
        let encoder = buffer.renderCommandEncoderWithDescriptor(&pass)?;
        let mut sprites = false;
        for command in &self.commands {
            match command {
                Command::Shapes(range, page) => {
                    encoder.setRenderPipelineState(
                        self.pipeline.shapes.as_deref().expect("shape pipeline"),
                    );
                    sprites = false;
                    let texture = page.map_or(&self.empty, |i| &self.atlas.pages[i].texture);
                    // SAFETY: Texture zero is an immutable atlas or a placeholder for non-text batches.
                    unsafe { encoder.setFragmentTexture_atIndex(Some(texture), 0) };
                    let mut index = range.start;
                    for batch in self.placements[range.clone()].chunks(480) {
                        // SAFETY: The retained slot holds a 64-byte record per instance. The matching
                        // translations are copied into slot one in batches of at most 3840 bytes.
                        unsafe {
                            encoder.setVertexBuffer_offset_atIndex(
                                Some(instances),
                                index * size_of::<Shape>(),
                                0,
                            );
                            encoder.setVertexBytes_length_atIndex(
                                NonNull::from(&batch[0]).cast(),
                                size_of_val(batch),
                                1,
                            );
                            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                                MTLPrimitiveType::TriangleStrip,
                                0,
                                4,
                                batch.len(),
                            );
                        }
                        index += batch.len();
                    }
                }
                Command::Sprite(image, rect) => {
                    if !sprites {
                        encoder.setRenderPipelineState(&self.pipeline.state);
                        sprites = true;
                    }
                    // SAFETY: Slot zero receives a copied float4 and a retained, immutable texture.
                    // The shader synthesizes its four corners without reading a vertex array.
                    unsafe {
                        encoder.setVertexBytes_length_atIndex(
                            NonNull::from(rect).cast(),
                            size_of_val(rect),
                            0,
                        );
                        encoder.setFragmentTexture_atIndex(Some(image), 0);
                        encoder.drawPrimitives_vertexStart_vertexCount(
                            MTLPrimitiveType::TriangleStrip,
                            0,
                            4,
                        );
                    }
                }
            }
        }
        encoder.endEncoding();
        Some(buffer)
    }
}

fn extend(commands: &mut Vec<Command>, range: std::ops::Range<usize>, page: Option<usize>) {
    if range.is_empty() {
        return;
    }
    if let Some(Command::Shapes(previous, texture)) = commands.last_mut() {
        if page.is_none() || texture.is_none() || *texture == page {
            previous.end = range.end;
            *texture = texture.or(page);
            return;
        }
    }
    commands.push(Command::Shapes(range, page));
}

fn extent(item: &DrawItem, font: crate::Font) -> Option<[f64; 4]> {
    match item {
        DrawItem::Path { points, stroke, .. } => {
            let (x, y) = origin(item)?;
            let mut b = [x, y, x, y];
            for &(x, y) in points {
                if !x.is_finite() || !y.is_finite() {
                    return None;
                }
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
            let pad = stroke.map_or(0., |(_, w)| w * 10.);
            Some([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
        }
        DrawItem::Image {
            bounds, rotation, ..
        }
        | DrawItem::Text {
            bounds, rotation, ..
        } => {
            let (mut w, mut h) = (bounds.width, bounds.height);
            let (mut x, mut y) = (bounds.x + w * 0.5, bounds.y + h * 0.5);
            let (s, c) = rotation.sin_cos();
            if let DrawItem::Text {
                text,
                size,
                color,
                centered,
                ..
            } = item
            {
                if !size.is_finite() || *size <= 0. || *size > 4096. {
                    return None;
                }
                let measured = label(text, *size, *color, font).size();
                if !centered {
                    let shift = (measured.width - w) * 0.5;
                    x += shift * c;
                    y += shift * s;
                }
                w = measured.width + size;
                h = measured.height + size;
            }
            let (rw, rh) = (
                (c.abs() * w + s.abs() * h) * 0.5,
                (s.abs() * w + c.abs() * h) * 0.5,
            );
            Some([x - rw, y - rh, x + rw, y + rh])
        }
    }
}

fn rasterize(
    device: &ProtocolObject<dyn MTLDevice>,
    item: &DrawItem,
    scale: f64,
    font: crate::Font,
    render: &impl Fn(&DrawItem),
) -> Option<(Raster, usize)> {
    let [left, top, right, bottom] = extent(item, font)?;
    let (x, y) = origin(item)?;
    let (ax, ay) = (x * scale, y * scale);
    let (l, t) = (
        ((left - x) * scale).floor() - 1.,
        ((top - y) * scale).floor() - 1.,
    );
    let (w, h) = (
        ((right - x) * scale).ceil() + 1. - l,
        ((bottom - y) * scale).ceil() + 1. - t,
    );
    let (width, height) = (dimension(w)?, dimension(h)?);
    if width * height * 4 > MAX_BYTES {
        return None;
    }
    let (texture, bytes) = bitmap(
        device,
        width,
        height,
        scale,
        [-l - ax, h + t + ay],
        false,
        || render(item),
    )?;
    Some((
        Raster {
            texture,
            offset: [l, t],
            size: [w, h],
        },
        bytes,
    ))
}

fn bitmap(
    device: &Device,
    width: usize,
    height: usize,
    scale: f64,
    offset: [f64; 2],
    mask: bool,
    render: impl FnOnce(),
) -> Option<(Texture, usize)> {
    let stride = isize::try_from(4 * width).ok()?;
    // SAFETY: AppKit allocates one packed 8-bit premultiplied RGBA plane of the bounded size.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            isize::try_from(width).ok()?,
            isize::try_from(height).ok()?,
            8,4,true,false,NSDeviceRGBColorSpace,stride,32,
        )
    }?;
    let row = usize::try_from(bitmap.bytesPerRow()).ok()?;
    let pixels = NonNull::new(bitmap.bitmapData())?;
    // SAFETY: The bitmap owns all rows and no drawing context references its memory yet.
    unsafe {
        pixels.as_ptr().write_bytes(0, row * height);
    }
    let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    let flipped = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx.CGContext(), true);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&flipped));
    let transform = NSAffineTransform::transform();
    transform.translateXBy_yBy(offset[0], offset[1]);
    transform.scaleXBy_yBy(scale, -scale);
    transform.concat();
    render();
    NSGraphicsContext::restoreGraphicsState_class();
    let mut alpha;
    let (format, pixels, row) = if mask {
        alpha = Vec::with_capacity(width * height);
        // SAFETY: The restored context has completed drawing into the live packed RGBA bitmap.
        let rgba = unsafe { std::slice::from_raw_parts(pixels.as_ptr(), row * height) };
        for line in rgba.chunks_exact(row) {
            alpha.extend(line[..4 * width].as_chunks::<4>().0.iter().map(|p| p[3]));
        }
        (MTLPixelFormat::R8Unorm, NonNull::from(&mut alpha[0]), width)
    } else {
        (MTLPixelFormat::RGBA8Unorm, pixels, row)
    };
    // SAFETY: Dimensions are bounded and the selected pixel format matches the source rows.
    let d = unsafe {
        MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            format, width, height, false,
        )
    };
    d.setStorageMode(MTLStorageMode::Shared);
    let texture = device.newTextureWithDescriptor(&d)?;
    let region = MTLRegion {
        origin: MTLOrigin { x: 0, y: 0, z: 0 },
        size: MTLSize {
            width,
            height,
            depth: 1,
        },
    };
    // SAFETY: The synchronous upload reads exactly the initialized rows of the live bitmap.
    unsafe {
        texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, 0, pixels.cast(), row);
    }
    let bytes = MTLResource::allocatedSize(&*texture).max(row * height);
    Some((texture, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_app_kit::NSBezierPath;
    use objc2_foundation::{NSPoint, NSRect};

    #[test]
    fn hybrid_retains_translated_ink_and_composites_in_painter_order() {
        objc2::rc::autoreleasepool(|_| {
            let Some(device) = MTLCreateSystemDefaultDevice() else {
                return;
            };
            if !device.hasUnifiedMemory() {
                return;
            }
            Pipeline::sprites().expect("sprite shader");
            let mut gpu = Compositor::new().expect("compositor");
            let square = |x: f64, color| DrawItem::Path {
                points: vec![(x, 2.), (x + 2., 2.), (x + 4., 2.), (x + 4., 6.), (x, 6.)],
                closed: true,
                fill: Some(color),
                stroke: None,
            };
            let frame = |x| Drawing {
                background: [255; 4],
                items: vec![
                    square(x, [255, 0, 0, 255]),
                    DrawItem::Path {
                        points: vec![(x + 1., 8.), (x + 3., 8.), (x + 3., 10.), (x + 1., 10.)],
                        closed: true,
                        fill: Some([0, 255, 0, 255]),
                        stroke: None,
                    },
                    square(x + 2., [0, 0, 255, 128]),
                    DrawItem::Path {
                        points: vec![(x + 6., 1.), (x + 6., 7.), (x + 12., 1.)],
                        closed: true,
                        fill: Some([255, 0, 255, 255]),
                        stroke: None,
                    },
                    DrawItem::Path {
                        points: vec![(-8000., 14.), (8000., 14.)],
                        closed: false,
                        fill: None,
                        stroke: Some(([0, 0, 0, 255], 2.)),
                    },
                ]
                .into(),
            };
            let size = NSSize::new(16., 16.);
            gpu.prepare(&frame(0.), 1., size, |item| {
                let DrawItem::Path {
                    points,
                    fill: Some(c),
                    ..
                } = item
                else {
                    unreachable!()
                };
                let (x, y) = points[0];
                let ink = super::super::color(*c);
                ink.setFill();
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(x, y), NSSize::new(4., 4.)));
            })
            .expect("initial raster");
            assert_eq!(gpu.cache.uploads, 2);
            gpu.prepare(&frame(3.), 1., size, |_| panic!("repainted retained ink"))
                .unwrap();
            assert_eq!(gpu.cache.uploads, 0);
            // SAFETY: The target is a fixed 16 by 16 BGRA render attachment.
            let descriptor = unsafe {
                MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                    MTLPixelFormat::BGRA8Unorm,
                    16,
                    16,
                    false,
                )
            };
            descriptor.setStorageMode(MTLStorageMode::Shared);
            descriptor.setUsage(MTLTextureUsage::RenderTarget);
            let image = device.newTextureWithDescriptor(&descriptor).unwrap();
            let buffer = gpu.encode(&image, [255; 4]).unwrap();
            buffer.commit();
            buffer.waitUntilCompleted();
            let mut bytes = [0_u8; 16 * 16 * 4];
            let region = MTLRegion {
                origin: MTLOrigin { x: 0, y: 0, z: 0 },
                size: MTLSize {
                    width: 16,
                    height: 16,
                    depth: 1,
                },
            };
            // SAFETY: The shared target has finished writing and the array holds all 16 rows.
            unsafe {
                image.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                    NonNull::from(&mut bytes).cast(),
                    64,
                    region,
                    0,
                );
            }
            let pixel = |x: usize, y: usize| &bytes[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
            assert_eq!(pixel(10, 2), [255, 0, 255, 255]);
            assert_eq!(pixel(14, 6), [255; 4]);
            assert_eq!(pixel(5, 9), [0, 255, 0, 255]);
            assert_eq!(pixel(5, 14), [0, 0, 0, 255]);
            assert_eq!(pixel(1, 3), [255; 4]);
            assert_eq!(pixel(4, 3), [0, 0, 255, 255]);
            assert_eq!(pixel(4, 12), [255; 4]);
            let overlap = pixel(6, 3);
            assert!(
                overlap[0].abs_diff(128) <= 1
                    && overlap[1] == 0
                    && overlap[2].abs_diff(127) <= 1
                    && overlap[3] == 255,
                "{overlap:?}"
            );
        })
    }
    #[test]
    fn hybrid_shapes_native_runs_and_reuses_geometry_across_translation() {
        objc2::rc::autoreleasepool(|_| {
            let Some(device) = MTLCreateSystemDefaultDevice() else {
                return;
            };
            if !device.hasUnifiedMemory() {
                return;
            }
            let mut gpu = Compositor::new().unwrap();
            let frame = |x, text: &str, rotation| Drawing {
                background: [255; 4],
                items: vec![DrawItem::Text {
                    bounds: crate::Rect {
                        x,
                        y: 2.,
                        width: 100.,
                        height: 20.,
                    },
                    rotation,
                    text: text.to_owned(),
                    centered: false,
                    color: [10, 20, 30, 255],
                    size: 14.,
                }]
                .into(),
            };
            let size = NSSize::new(400., 160.);
            let draw = |_: &DrawItem| panic!("unnecessary sprite");
            gpu.prepare(&frame(2., "AV 12", 0.), 2., size, draw)
                .unwrap();
            assert_eq!(gpu.uploads, 1);
            assert_eq!(gpu.shapes.len(), 4);
            let original = gpu.placements.clone();
            gpu.slots[0].upload(&device, &gpu.shapes).unwrap();
            assert_eq!(gpu.slots[0].writes, 4);
            gpu.prepare(&frame(12., "AV 12", 0.), 2., size, draw)
                .unwrap();
            assert_eq!(gpu.uploads, 0);
            assert_eq!(gpu.cache.uploads, 0);
            assert_eq!(gpu.placements[0][0], original[0][0] + 20.);
            gpu.slots[0].upload(&device, &gpu.shapes).unwrap();
            assert_eq!(gpu.slots[0].writes, 0);
            gpu.prepare(&frame(12., "AV 13", 0.), 2., size, draw)
                .unwrap();
            assert_eq!(gpu.uploads, 0);
            gpu.slots[0].upload(&device, &gpu.shapes).unwrap();
            assert_eq!(gpu.slots[0].writes, 1);
            gpu.prepare(&frame(12., "AV 13", 0.), 1., size, draw)
                .unwrap();
            assert_eq!(gpu.uploads, 1);
            for item in [
                frame(0., "👩🏽‍💻", 0.),
                frame(0., "e\u{301}", 0.),
                frame(0., "漢字", 0.),
                frame(0., "ABC", 0.5),
            ] {
                assert!(gpu.atlas.shape(&device, &item.items[0]).is_none());
            }
        });
    }
}
