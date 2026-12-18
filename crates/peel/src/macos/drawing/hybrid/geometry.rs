use super::{Device, Shape};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandBufferStatus, MTLDevice, MTLResourceOptions,
};

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

#[derive(Default)]
pub(super) struct Geometry {
    buffer: Option<Buffer>,
    previous: Vec<Shape>,
    submitted: Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>>,
    pub writes: usize,
}

impl Geometry {
    pub fn ready(&self) -> bool {
        self.submitted.as_ref().is_none_or(|b| {
            matches!(
                b.status(),
                MTLCommandBufferStatus::Completed | MTLCommandBufferStatus::Error
            )
        })
    }

    pub fn upload(&mut self, device: &Device, shapes: &[Shape]) -> Option<&Buffer> {
        if !self.ready() || shapes.len() > 65536 {
            return None;
        }
        let bytes = size_of_val(shapes).max(size_of::<Shape>());
        if self.buffer.as_ref().is_none_or(|b| b.length() < bytes) {
            self.buffer = Some(device.newBufferWithLength_options(
                bytes.next_power_of_two(),
                MTLResourceOptions::StorageModeShared,
            )?);
            self.previous.clear();
        }
        let buffer = self.buffer.as_ref()?;
        self.writes = 0;
        let destination = buffer.contents().cast::<Shape>().as_ptr();
        for (i, shape) in shapes.iter().enumerate() {
            if self.previous.get(i) != Some(shape) {
                // SAFETY: This completed slot has shared storage sized for every instance.
                // The CPU finishes writing before the next command buffer is committed.
                unsafe { destination.add(i).write(*shape) };
                self.writes += 1;
            }
        }
        if self.writes > 0 || shapes.len() != self.previous.len() {
            self.previous.clear();
            self.previous.extend_from_slice(shapes);
        }
        Some(buffer)
    }

    pub fn submit(&mut self, buffer: &Retained<ProtocolObject<dyn MTLCommandBuffer>>) {
        self.submitted = Some(buffer.clone());
    }
}
