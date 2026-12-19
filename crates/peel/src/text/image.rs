use std::sync::{Arc, Mutex};

struct Registration {
    bytes: Arc<[u8]>,
    owners: usize,
}

static IMAGES: Mutex<Vec<Option<Registration>>> = Mutex::new(Vec::new());

fn registry() -> std::sync::MutexGuard<'static, Vec<Option<Registration>>> {
    IMAGES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Encoded image bytes (PNG, JPEG, GIF, TIFF, HEIC or another format the
/// host decodes) registered once for [`crate::TextDecoration::Image`].
/// Registering the same bytes again returns the same handle until
/// [`Self::release`] frees them; a released handle is never reused.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DocumentImage(u32);

impl DocumentImage {
    /// Register encoded image bytes. Balance each registration with one
    /// call to [`Self::release`]. Copying a handle does not register it.
    /// Returns `None` when the registry is full.
    pub fn new(bytes: Arc<[u8]>) -> Option<Self> {
        let mut images = registry();
        let index = match images.iter().position(|known| {
            known
                .as_ref()
                .is_some_and(|known| Arc::ptr_eq(&known.bytes, &bytes) || *known.bytes == *bytes)
        }) {
            Some(index) => {
                let entry = images[index].as_mut()?;
                entry.owners = entry.owners.checked_add(1)?;
                index
            }
            None => {
                u32::try_from(images.len()).ok()?;
                images.push(Some(Registration { bytes, owners: 1 }));
                images.len() - 1
            }
        };
        drop(images);
        u32::try_from(index).ok().map(Self)
    }

    /// The registered bytes, or `None` once released.
    pub fn bytes(self) -> Option<Arc<[u8]>> {
        registry()
            .get(usize::try_from(self.0).ok()?)?
            .as_ref()
            .map(|entry| entry.bytes.clone())
    }

    /// Release one registration. The last owner frees the encoded bytes.
    pub fn release(self) {
        let Ok(index) = usize::try_from(self.0) else {
            return;
        };
        let mut images = registry();
        let Some(slot) = images.get_mut(index) else {
            return;
        };
        if let Some(entry) = slot.as_mut() {
            entry.owners -= 1;
            if entry.owners == 0 {
                *slot = None;
            }
        }
    }

    /// A stable number for hosts that key caches or attributes by image.
    pub fn index(self) -> u32 {
        self.0
    }

    /// The handle a host decoded from [`Self::index`], if it is registered
    /// and not released.
    pub fn from_index(index: u32) -> Option<Self> {
        registry()
            .get(usize::try_from(index).ok()?)?
            .is_some()
            .then_some(Self(index))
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

    #[test]
    fn a_released_image_frees_its_bytes_and_new_bytes_get_a_new_handle() {
        let image = DocumentImage::new(Arc::from(&b"peel-image-released"[..])).expect("registered");
        image.release();
        assert_eq!(image.bytes(), None);
        assert_eq!(DocumentImage::from_index(image.index()), None);
        let again = DocumentImage::new(Arc::from(&b"peel-image-released"[..])).expect("registered");
        assert_ne!(again, image);
        assert_eq!(again.bytes().as_deref(), Some(&b"peel-image-released"[..]));
    }
}
