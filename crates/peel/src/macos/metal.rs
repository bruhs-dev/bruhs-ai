use crate::{Rgb, Scene};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::NSView;
use objc2_foundation::{MainThreadMarker, NSSize, NSString};
use objc2_metal::*;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::{
    cell::RefCell,
    io,
    ptr::NonNull,
    rc::{Rc, Weak},
};

pub(super) struct Pipeline {
    pub(super) queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pub(super) shapes: Option<Retained<ProtocolObject<dyn MTLRenderPipelineState>>>,
    pub(super) state: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
}

impl Pipeline {
    fn shared() -> io::Result<Rc<Self>> {
        Self::load(false)
    }

    pub(super) fn sprites() -> io::Result<Rc<Self>> {
        Self::load(true)
    }

    fn load(sprites: bool) -> io::Result<Rc<Self>> {
        thread_local! {
            static QUADS: RefCell<Weak<Pipeline>> = const { RefCell::new(Weak::new()) };
            static SPRITES: RefCell<Weak<Pipeline>> = const { RefCell::new(Weak::new()) };
        }
        let cache = if sprites { &SPRITES } else { &QUADS };
        if let Some(active) = cache.with_borrow(Weak::upgrade) {
            return Ok(active);
        }
        let pipeline = Rc::new(Self::new(sprites)?);
        cache.set(Rc::downgrade(&pipeline));
        Ok(pipeline)
    }

    fn new(sprites: bool) -> io::Result<Self> {
        let device = MTLCreateSystemDefaultDevice()
            .ok_or_else(|| io::Error::other("Metal is unavailable"))?;
        let queue = device
            .newCommandQueue()
            .ok_or_else(|| io::Error::other("Metal command queue unavailable"))?;
        let library = device
            .newLibraryWithSource_options_error(
                &NSString::from_str(include_str!("scene.metal")),
                None,
            )
            .map_err(|e| io::Error::other(e.to_string()))?;
        let function = |name: &str| {
            library
                .newFunctionWithName(&NSString::from_str(name))
                .ok_or_else(|| io::Error::other(format!("missing shader {name}")))
        };
        let descriptor = MTLRenderPipelineDescriptor::new();
        descriptor.setVertexFunction(Some(&*function(if sprites {
            "sprite_vertex"
        } else {
            "vertex_main"
        })?));
        descriptor.setFragmentFunction(Some(&*function(if sprites {
            "sprite_fragment"
        } else {
            "fragment_main"
        })?));
        // SAFETY: Color attachment zero is the first valid attachment.
        let target = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
        target.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        if sprites {
            target.setBlendingEnabled(true);
            target.setSourceRGBBlendFactor(MTLBlendFactor::One);
            target.setSourceAlphaBlendFactor(MTLBlendFactor::One);
            target.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            target.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
        }
        let state = device
            .newRenderPipelineStateWithDescriptor_error(&descriptor)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let shapes = if sprites {
            descriptor.setVertexFunction(Some(&*function("shape_vertex")?));
            descriptor.setFragmentFunction(Some(&*function("shape_fragment")?));
            Some(
                device
                    .newRenderPipelineStateWithDescriptor_error(&descriptor)
                    .map_err(|e| io::Error::other(e.to_string()))?,
            )
        } else {
            None
        };
        Ok(Self {
            queue,
            state,
            shapes,
        })
    }
}

pub(super) struct Surface {
    pub view: Retained<NSView>,
    layer: Retained<CAMetalLayer>,
    pipeline: Rc<Pipeline>,
    presented: RefCell<Option<(NSSize, Scene)>>,
}

impl Surface {
    pub fn new(mtm: MainThreadMarker) -> io::Result<Self> {
        let pipeline = Pipeline::shared()?;
        let view = NSView::new(mtm);
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&pipeline.queue.device()));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        Ok(Self {
            view,
            layer,
            pipeline,
            presented: RefCell::default(),
        })
    }

    pub fn paint(&self, scene: &Scene) -> io::Result<()> {
        let size = self.view.convertRectToBacking(self.view.bounds()).size;
        let size = NSSize::new(size.width.round(), size.height.round());
        if size.width < 1. || size.height < 1. {
            return Ok(());
        }
        if self
            .presented
            .borrow()
            .as_ref()
            .is_some_and(|(previous, last)| *previous == size && scene.same_snapshot(last))
        {
            return Ok(());
        }
        self.layer.setDrawableSize(size);
        let drawable = self
            .layer
            .nextDrawable()
            .ok_or_else(|| io::Error::other("Metal drawable unavailable"))?;
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: The pipeline and render pass agree on color attachment zero.
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(&drawable.texture()));
        target.setLoadAction(MTLLoadAction::Clear);
        target.setStoreAction(MTLStoreAction::Store);
        let Rgb(r, g, b) = scene.background;
        target.setClearColor(MTLClearColor {
            red: f64::from(r) / 255.,
            green: f64::from(g) / 255.,
            blue: f64::from(b) / 255.,
            alpha: 1.,
        });
        let buffer = self
            .pipeline
            .queue
            .commandBuffer()
            .ok_or_else(|| io::Error::other("Metal command buffer unavailable"))?;
        let encoder = buffer
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or_else(|| io::Error::other("Metal render encoder unavailable"))?;
        encoder.setRenderPipelineState(&self.pipeline.state);
        for batch in scene.instances().chunks(120) {
            // SAFETY: Metal copies each nonempty batch (at most 3840 bytes)
            // to slot 0. Each instance reads exactly two float4s and emits
            // four generated corners. No frame references Rust-owned memory.
            unsafe {
                encoder.setVertexBytes_length_atIndex(
                    NonNull::from(&batch[0]).cast(),
                    size_of_val(batch),
                    0,
                );
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                    batch.len(),
                );
            }
        }
        encoder.endEncoding();
        buffer.presentDrawable(ProtocolObject::from_ref(&*drawable));
        buffer.commit();
        self.presented.replace(Some((size, scene.clone())));
        Ok(())
    }
}

#[test]
fn shared_pipeline_lives_only_while_canvases_use_it() {
    objc2::rc::autoreleasepool(|_| {
        if MTLCreateSystemDefaultDevice().is_none() {
            return;
        }
        let first = Pipeline::shared().expect("first surface");
        let second = Pipeline::shared().expect("second surface");
        assert!(Rc::ptr_eq(&first, &second));
        let weak = Rc::downgrade(&first);
        drop(first);
        assert!(weak.upgrade().is_some());
        drop(second);
        assert!(weak.upgrade().is_none());
    });
}
