use crate::DocumentImage;
use gtk::{
    gdk_pixbuf::{InterpType, Pixbuf, PixbufLoader},
    prelude::*,
};
use std::collections::VecDeque;

#[cfg(test)]
mod tests;

const PREVIEW_SIDE: i32 = 1280;
const CACHE_SIZE: usize = 8;

pub(super) fn format(bytes: &[u8]) -> Option<&'static str> {
    crate::text::raster::header(bytes).map(|(format, _)| format)
}

fn decode(bytes: &[u8]) -> Option<Pixbuf> {
    let loader = PixbufLoader::with_type(format(bytes)?).ok()?;
    let result = loader.write(bytes);
    loader.close().ok()?;
    result.ok()?;
    let image = loader.pixbuf()?.apply_embedded_orientation()?;
    let (w, h) = (image.width(), image.height());
    let side = w.max(h);
    if side <= PREVIEW_SIDE {
        return Some(image);
    }
    let scale = |n: i32| (n * PREVIEW_SIDE / side).max(1);
    image.scale_simple(scale(w), scale(h), InterpType::Bilinear)
}

#[derive(Default)]
pub(super) struct Cache(VecDeque<(DocumentImage, Option<Pixbuf>)>);

impl Cache {
    pub(super) fn get(&mut self, id: DocumentImage) -> Option<Pixbuf> {
        let bytes = id.bytes()?;
        let image = if let Some(index) = self.0.iter().position(|(key, _)| *key == id) {
            self.0.remove(index)?.1
        } else {
            self.0.retain(|(key, _)| key.bytes().is_some());
            if self.0.len() == CACHE_SIZE {
                self.0.pop_front();
            }
            decode(&bytes)
        };
        self.0.push_back((id, image.clone()));
        image
    }
}
