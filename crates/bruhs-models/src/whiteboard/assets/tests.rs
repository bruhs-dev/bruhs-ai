use super::*;
#[test]
fn raster_metadata_is_derived_and_tampering_and_pixel_bombs_are_rejected() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend(2_u32.to_be_bytes());
    png.extend(3_u32.to_be_bytes());
    let (mut asset, payload) = AssetPayload::from_bytes(&png).unwrap();
    assert_eq!((asset.width, asset.height), (2, 3));
    payload.decode(&asset).unwrap();
    asset.width = 4;
    assert!(payload.decode(&asset).is_err());
    png[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(AssetPayload::from_bytes(&png).is_err());
}
