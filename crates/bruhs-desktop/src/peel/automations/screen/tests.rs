use super::*;

#[test]
fn crew_computer_frame_accepts_complete_jpeg_within_the_shared_dimension_cap() {
    fn jpeg(width: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut out);
        encoder
            .encode(
                &vec![127; usize::try_from(width).unwrap() * 3],
                width,
                1,
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        out
    }
    let valid = jpeg(4096);
    assert!(matches!(frame(valid.clone()), ScreenUpdate::Frame(data) if *data == valid));
    assert!(matches!(frame(jpeg(4097)), ScreenUpdate::Closed));
    assert!(matches!(
        frame(vec![0xff, 0xd8, 0xff, 0x01]),
        ScreenUpdate::Closed
    ));
}
