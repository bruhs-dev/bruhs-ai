use super::{send, Event};
use crate::{ImageFormat, PastedImage, Transfer};
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSDragOperation, NSDraggingInfo, NSPasteboard,
    NSPasteboardType, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString,
    NSPasteboardTypeTIFF, NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};
use std::path::PathBuf;

pub(super) fn copy_text(board: &NSPasteboard, text: &str) -> bool {
    let text = NSString::from_str(text);
    board.clearContents();
    // SAFETY: The string type is a constant supplied by AppKit.
    board.setString_forType(&text, unsafe { NSPasteboardTypeString })
}

pub(super) fn read_text() -> Option<String> {
    // SAFETY: AppKit supplies this immutable pasteboard type constant.
    NSPasteboard::generalPasteboard()
        .stringForType(unsafe { NSPasteboardTypeString })
        .map(|s| s.to_string())
}

pub(super) fn read() -> Transfer {
    transfer(&NSPasteboard::generalPasteboard())
}

fn transfer(board: &NSPasteboard) -> Transfer {
    let files = files(board);
    // SAFETY: AppKit exports this immutable pasteboard type constant.
    let has_text = board
        .stringForType(unsafe { NSPasteboardTypeString })
        .is_some();
    let image = if files.is_empty() && !has_text {
        image(board)
    } else {
        None
    };
    Transfer { files, image }
}

pub(super) fn accept_files(view: &NSView) {
    // SAFETY: AppKit exports this immutable pasteboard type constant.
    let kinds = NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]);
    view.registerForDraggedTypes(&kinds);
}

fn files(board: &NSPasteboard) -> Vec<PathBuf> {
    let Some(items) = board.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            // SAFETY: AppKit exports this immutable pasteboard type constant.
            let url = item.stringForType(unsafe { NSPasteboardTypeFileURL })?;
            let path = NSURL::URLWithString(&url)?.filePathURL()?.path()?;
            Some(PathBuf::from(path.to_string()))
        })
        .collect()
}

fn image(board: &NSPasteboard) -> Option<PastedImage> {
    let typed = |kind: &NSPasteboardType, format| {
        Some(PastedImage {
            bytes: board.dataForType(kind)?.to_vec(),
            format,
        })
    };
    let named = |name: &str, format| typed(&NSString::from_str(name), format);
    // SAFETY: AppKit exports these immutable pasteboard type constants.
    let (png, tiff) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    typed(png, ImageFormat::Png)
        .or_else(|| named("public.jpeg", ImageFormat::Jpeg))
        .or_else(|| named("com.compuserve.gif", ImageFormat::Gif))
        .or_else(|| named("org.webmproject.webp", ImageFormat::Webp))
        .or_else(|| {
            let data = board.dataForType(tiff)?;
            let bitmap = NSBitmapImageRep::imageRepWithData(&data)?;
            // SAFETY: An empty dictionary is a valid property set for PNG output.
            let png = unsafe {
                bitmap.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }?;
            Some(PastedImage {
                bytes: png.to_vec(),
                format: ImageFormat::Png,
            })
        })
}

fn point(view: &NSView, info: &ProtocolObject<dyn NSDraggingInfo>) -> (f64, f64) {
    let point = view.convertPoint_fromView(info.draggingLocation(), None);
    (point.x, view.bounds().size.height - point.y)
}

pub(super) fn drag(view: &NSView, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
    if send(Event::DragFiles(Some(point(view, info)))) {
        NSDragOperation::Copy
    } else {
        NSDragOperation::None
    }
}

pub(super) fn leave() {
    send(Event::DragFiles(None));
}

pub(super) fn drop(view: &NSView, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
    let (x, y) = point(view, info);
    send(Event::DropFiles(x, y, files(&info.draggingPasteboard())))
}

#[cfg(test)]
fn one_thread_at_a_time_with_private_pasteboard(test: impl FnOnce(&NSPasteboard)) {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|failed| failed.into_inner());
    objc2::rc::autoreleasepool(|_| test(&NSPasteboard::pasteboardWithUniqueName()));
}

#[test]
fn clipboard_round_trip_on_a_private_pasteboard() {
    one_thread_at_a_time_with_private_pasteboard(|board| {
        let value = "Example 🍊\n選択";
        assert!(copy_text(board, value));
        // SAFETY: The string type is a constant supplied by AppKit.
        let read = board.stringForType(unsafe { NSPasteboardTypeString });
        assert_eq!(read.unwrap().to_string(), value);
        assert_eq!(files(board), Vec::<PathBuf>::new());
        assert_eq!(image(board), None);
        board.clearContents();
    });
}

#[test]
fn copied_files_and_images_read_from_a_private_pasteboard() {
    one_thread_at_a_time_with_private_pasteboard(|board| {
        board.clearContents();
        let url = NSString::from_str("file:///tmp/peel%20notes.txt");
        // SAFETY: AppKit exports these immutable pasteboard type constants.
        let (file, png) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypePNG) };
        assert!(board.setString_forType(&url, file));
        assert_eq!(files(board), [PathBuf::from("/tmp/peel notes.txt")]);
        board.clearContents();
        let bytes = objc2_foundation::NSData::with_bytes(&[0x89, b'P', b'N', b'G']);
        assert!(board.setData_forType(Some(&bytes), png));
        assert_eq!(
            image(board),
            Some(PastedImage {
                bytes: vec![0x89, b'P', b'N', b'G'],
                format: ImageFormat::Png,
            })
        );
        board.clearContents();
    });
}

#[test]
fn copied_text_with_an_image_rendering_pastes_as_text() {
    one_thread_at_a_time_with_private_pasteboard(|board| {
        board.clearContents();
        // SAFETY: AppKit exports these immutable pasteboard type constants.
        let (string, png) = unsafe { (NSPasteboardTypeString, NSPasteboardTypePNG) };
        let bytes = objc2_foundation::NSData::with_bytes(&[0x89, b'P', b'N', b'G']);
        assert!(board.setData_forType(Some(&bytes), png));
        assert!(transfer(board).image.is_some(), "an image alone pastes");
        assert!(board.setString_forType(&NSString::from_str("A1\tB1 🍊"), string));
        assert!(board.dataForType(png).is_some());
        assert_eq!(transfer(board), Transfer::default());
        board.clearContents();
    });
}
