use std::path::PathBuf;

/// Files or an image that an explicit paste carries instead of text. Apps
/// read it with [`crate::Context::paste_transfer`] and paste
/// [`crate::Context::paste_text`] when it is empty. Copied files come first.
/// An image is returned only when there are no files and the clipboard has
/// no text, so text copied with a rendering of itself (as office apps copy)
/// still pastes as text. Hosts install the reader with
/// [`crate::Session::set_transfer_reader`]: AppKit reads files and images,
/// Win32 reads files, and GTK and iOS return an empty transfer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transfer {
    pub files: Vec<PathBuf>,
    pub image: Option<PastedImage>,
}

impl Transfer {
    /// Whether the clipboard carried neither files nor an image.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.image.is_none()
    }
}

/// Encoded image bytes in a format agents can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastedImage {
    pub bytes: Vec<u8>,
    pub format: ImageFormat,
}

/// The encoding of a [`PastedImage`]. AppKit converts TIFF to PNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageFormat {
    /// The file extension for a file holding the image, without a dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }
}
