use super::*;
#[::core::prelude::v1::test]
fn local_raster_decode_and_png_export_paint_real_image_pixels() {
    let mut imported = import_board_file(
        include_str!("../../../../../../../bench/whiteboard/fixtures/excalidraw-v2.excalidraw"),
        "fixture.excalidraw",
        "/fixture".into(),
        1,
    )
    .unwrap();
    imported
        .portable
        .board
        .shapes
        .get_mut("a")
        .unwrap()
        .rotation = 0.2;
    let images = decode_images(&imported.portable).unwrap();
    assert_eq!(images.assets.len(), 1);
    assert!(images.layers.contains_key("a"));
    let bytes = png(&imported.portable).unwrap();
    let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert!(image.width() > 0 && image.height() > 0);
    assert!(image
        .pixels()
        .any(|pixel| pixel[0] > 200 && pixel[1] < 30 && pixel[2] < 30 && pixel[3] == 255));
}
