use crate::{ImageFormat, PastedImage, Transfer};
use gtk::{gdk, glib};

pub(super) fn read() -> Transfer {
    let Some(clipboard) = gdk::Display::default().and_then(|d| gtk::Clipboard::default(&d)) else {
        return Transfer::default();
    };
    let files: Vec<_> = clipboard
        .wait_for_uris()
        .iter()
        .filter_map(|uri| glib::filename_from_uri(uri).ok().map(|(path, _)| path))
        .collect();
    let image = if files.is_empty() && !clipboard.wait_is_text_available() {
        clipboard
            .wait_for_image()
            .and_then(|image| image.save_to_bufferv("png", &[]).ok())
            .map(|bytes| PastedImage {
                bytes,
                format: ImageFormat::Png,
            })
    } else {
        None
    };
    Transfer { files, image }
}
