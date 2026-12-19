use super::*;
use gtk::gdk_pixbuf::Colorspace;

fn encoded(kind: &str, width: i32, height: i32) -> Vec<u8> {
    let image = Pixbuf::new(Colorspace::Rgb, false, 8, width, height).unwrap();
    image.fill(0x123456ff);
    image.save_to_bufferv(kind, &[]).unwrap()
}

#[test]
fn raster_headers_reject_external_sources_and_oversized_or_incomplete_data() {
    for bad in [
        &b"https://example.org/a.png"[..],
        b"/tmp/example.jpg",
        br#"<svg><image href="file:///foo.png"/></svg>"#,
        b"\xff\xd8\xff\xe0\0\x01",
        b"\xff\xd8\xff\xe0\0\xff\xff\xc0",
        b"\xff\xd8\xff\xc0\0\x07\x08\xff\xff\x01\x00",
    ] {
        assert_eq!(format(bad), None);
    }
    let mut png = encoded("png", 2, 2);
    for (width, height) in [
        (0, 1),
        (MAX_SIDE + 1, 1),
        (MAX_SIDE, MAX_SIDE),
        (u32::MAX, u32::MAX),
    ] {
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        assert_eq!(format(&png), None);
    }
    let jpeg = encoded("jpeg", 3, 2);
    assert_eq!(format(&jpeg), Some("jpeg"));
    assert_eq!(decode(&jpeg).unwrap().width(), 3);
    assert!(decode(&jpeg[..5]).is_none());
    let mut oversized = encoded("png", 2, 2);
    oversized.resize(MAX_BYTES + 1, 0);
    assert_eq!(format(&oversized), None);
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
