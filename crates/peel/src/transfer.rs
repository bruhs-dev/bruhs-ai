use std::path::PathBuf;

/// Files or an image that an explicit paste carries ahead of its text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transfer {
    pub files: Vec<PathBuf>,
    pub image: Option<PastedImage>,
}

impl Transfer {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }
}
