use super::*;
use gtk::gdk_pixbuf::Colorspace;

fn encoded(kind: &str, width: i32, height: i32) -> Vec<u8> {
    let image = Pixbuf::new(Colorspace::Rgb, false, 8, width, height).unwrap();
    image.fill(0x123456ff);
    image.save_to_bufferv(kind, &[]).unwrap()
}

#[test]
fn native_jpeg_decode_rejects_truncation() {
    let jpeg = encoded("jpeg", 3, 2);
    assert_eq!(format(&jpeg), Some("jpeg"));
    assert_eq!(decode(&jpeg).unwrap().width(), 3);
    assert!(decode(&jpeg[..5]).is_none());
}

#[test]
fn cache_bounds_previews_reuses_hits_and_drops_released_handles() {
    let mut cache = Cache::default();
    let mut images = Vec::new();
    for i in 1..=CACHE_SIZE {
        let bytes = encoded("png", PREVIEW_SIDE * 2, i32::try_from(i).unwrap() * 2);
        let id = DocumentImage::new(bytes.into()).unwrap();
        images.push(id);
        let preview = cache.get(id).unwrap();
        assert_eq!(preview.width(), PREVIEW_SIDE);
        assert_eq!(preview.height(), i32::try_from(i).unwrap());
    }
    let first = cache.0.front().unwrap().1.clone().unwrap();
    assert_eq!(cache.get(images[0]), Some(first));
    let extra = DocumentImage::new(encoded("png", 6, 7).into()).unwrap();
    assert!(cache.get(extra).is_some());
    assert_eq!(cache.0.len(), CACHE_SIZE);
    assert!(!cache.0.iter().any(|(key, _)| *key == images[1]));
    for id in images {
        id.release();
        assert!(cache.get(id).is_none());
    }
    let invalid = DocumentImage::new(b"invalid-linux-image".as_slice().into()).unwrap();
    assert!(cache.get(invalid).is_none());
    assert_eq!(cache.0.len(), 2);
    extra.release();
    invalid.release();
}
