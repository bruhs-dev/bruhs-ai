use crate::RowMark;
use objc2::{rc::Retained, AnyThread};
use objc2_app_kit::{NSAttributedStringNSStringDrawing, NSBezierPath, NSImage};
use objc2_foundation::{NSAttributedString, NSData, NSPoint, NSRect, NSSize, NSString};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
};

type Images = HashMap<*const RowMark, (Weak<RowMark>, Retained<NSImage>)>;
thread_local! {
    static IMAGES: RefCell<Images> = RefCell::default();
}

pub(in crate::macos) fn mark(mark: &Arc<RowMark>) -> Retained<NSImage> {
    IMAGES.with_borrow_mut(|images| {
        let key = Arc::as_ptr(mark);
        if let Some((_, image)) = images.get(&key) {
            return image.clone();
        }
        if images.len() >= 64 {
            images.retain(|_, (owner, _)| owner.strong_count() > 0);
            if images.len() >= 64 {
                if let Some(&old) = images.keys().next() {
                    images.remove(&old);
                }
            }
        }
        let image = mark
            .thumbnail()
            .and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)))
            .unwrap_or_else(|| tile(mark));
        images.insert(key, (Arc::downgrade(mark), image.clone()));
        image
    })
}

fn tile(mark: &RowMark) -> Retained<NSImage> {
    let mut text = mark.style;
    let fill = text.background.take().map(super::color);
    let attrs = super::super::apple_text::attributes(text);
    // SAFETY: The attributes pair each AppKit key with its native value type.
    let label = unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(&mark.text),
            Some(&attrs),
        )
    };
    let radius = f64::from(mark.radius);
    let draw = block2::RcBlock::new(move |rect: NSRect| {
        if let Some(fill) = &fill {
            fill.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        }
        let extent = label.size();
        label.drawAtPoint(NSPoint::new(
            rect.origin.x + (rect.size.width - extent.width) / 2.,
            rect.origin.y + (rect.size.height - extent.height) / 2.,
        ));
        objc2::runtime::Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(14., 14.), false, &draw)
}
