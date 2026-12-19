use super::*;

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(8u32.to_be_bytes());
    bytes.extend(4u32.to_be_bytes());
    bytes
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    header(bytes).map(|(_, size)| size)
}

#[test]
fn preflight_rejects_external_sources_truncated_headers_and_excessive_pixel_counts() {
    assert_eq!(dimensions(b"https://invalid.example/test.jpg"), None);
    assert_eq!(
        dimensions(br#"<svg><image href="file:///C:/image.png"/></svg>"#),
        None
    );
    let mut bytes = png();
    assert_eq!(dimensions(&bytes), Some((8, 4)));
    assert_eq!(dimensions(&bytes[..23]), None);
    for (w, h) in [(0u32, 5u32), (8193, 1), (8192, 2049), (u32::MAX, u32::MAX)] {
        bytes[16..20].copy_from_slice(&w.to_be_bytes());
        bytes[20..24].copy_from_slice(&h.to_be_bytes());
        assert_eq!(dimensions(&bytes), None);
    }
    let jpeg = [
        0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc2, 0, 7, 8, 1, 2, 3, 4,
    ];
    assert_eq!(dimensions(&jpeg), Some((772, 258)));
    assert_eq!(dimensions(&jpeg[..16]), None);
    assert_eq!(dimensions(&[0xff, 0xd8, 0xff, 0xe0, 0, 1]), None);
}

#[test]
fn header_scans_are_bounded_and_allow_jpeg_padding() {
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xff, 0xc0, 0, 7, 8, 0, 7, 0, 3];
    assert_eq!(header(&bytes), Some(("jpeg", (3, 7))));
    bytes.splice(2..2, [0xff, 0xe1, 0, 2].repeat(256));
    assert_eq!(header(&bytes), None);
    let mut png = png();
    assert_eq!(header(&png), Some(("png", (8, 4))));
    png.resize(MAX_BYTES + 1, 0);
    assert_eq!(header(&png), None);
}
