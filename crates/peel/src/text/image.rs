use std::sync::{Arc, Mutex};

static IMAGES: Mutex<Vec<Arc<[u8]>>> = Mutex::new(Vec::new());

fn registry() -> std::sync::MutexGuard<'static, Vec<Arc<[u8]>>> {
    IMAGES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Encoded image bytes (PNG, JPEG, GIF, TIFF, HEIC or another format the
/// host decodes) registered once for [`crate::TextDecoration::Image`]. A
/// handle stays valid for the life of the process, and registering the
/// same bytes again returns the same handle.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DocumentImage(u32);

impl DocumentImage {
    /// Register encoded image bytes. `None` when the registry is full.
    pub fn new(bytes: Arc<[u8]>) -> Option<Self> {
        let mut images = registry();
        let index = match images
            .iter()
            .position(|known| Arc::ptr_eq(known, &bytes) || **known == *bytes)
        {
            Some(index) => index,
            None => {
                u32::try_from(images.len()).ok()?;
                images.push(bytes);
                images.len() - 1
            }
        };
        drop(images);
        u32::try_from(index).ok().map(Self)
    }

    /// The registered bytes.
    pub fn bytes(self) -> Option<Arc<[u8]>> {
        registry().get(usize::try_from(self.0).ok()?).cloned()
    }

    /// A stable number for hosts that key caches or attributes by image.
    pub fn index(self) -> u32 {
        self.0
    }

    /// The handle a host decoded from [`Self::index`], if it was registered.
    pub fn from_index(index: u32) -> Option<Self> {
        let known = registry().len();
        (usize::try_from(index).ok()? < known).then_some(Self(index))
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentImage;
    use std::sync::Arc;

    #[test]
    fn the_same_bytes_share_one_handle_and_read_back() {
        let first = DocumentImage::new(Arc::from(&b"peel-image-a"[..])).expect("registered");
        let again = DocumentImage::new(Arc::from(&b"peel-image-a"[..])).expect("registered");
        let other = DocumentImage::new(Arc::from(&b"peel-image-b"[..])).expect("registered");
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert_eq!(first.bytes().as_deref(), Some(&b"peel-image-a"[..]));
        assert_eq!(DocumentImage::from_index(other.index()), Some(other));
        assert_eq!(DocumentImage::from_index(u32::MAX), None);
    }
}
