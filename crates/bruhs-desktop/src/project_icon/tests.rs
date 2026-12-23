use super::thumbnail;

#[test]
fn project_artwork_normalizes_selected_files_and_rejects_unsafe_sizes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("icon.png");
    assert!(thumbnail(dir.path()).is_err());
    std::fs::write(&path, b"not an image").unwrap();
    assert!(thumbnail(&path).is_err());
    std::fs::File::create(&path)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(thumbnail(&path).unwrap_err().to_string().contains("16 MB"));
    image::RgbaImage::new(8193, 1).save(&path).unwrap();
    assert!(thumbnail(&path).is_err());
    for extension in ["png", "jpg", "gif", "webp"] {
        let path = dir.path().join(format!("icon.{extension}"));
        image::RgbImage::from_pixel(240, 120, image::Rgb([1, 13, 42]))
            .save(&path)
            .unwrap();
        let bytes = thumbnail(&path).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );
        let decoded = image::load_from_memory(&bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (96, 48));
    }
}
