use super::*;

#[test]
fn finds_a_nested_ico_and_prefers_the_checkout_logo() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let public = root.path().join("apps/fixture-web/public");
    fs::create_dir_all(&public).unwrap();
    image::RgbaImage::from_pixel(16, 16, image::Rgba([60u8, 30, 90, 255]))
        .save(public.join("favicon.ico"))
        .unwrap();
    let icon = image::load_from_memory(&project_icon_png(root.path()).unwrap())
        .unwrap()
        .into_rgba8();
    assert_eq!(icon.get_pixel(0, 0).0, [60, 30, 90, 255]);

    fs::write(root.path().join("logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 4"><rect width="8" height="4" fill="red"/></svg>"#).unwrap();
    let icon = image::load_from_memory(&project_icon_png(root.path()).unwrap())
        .unwrap()
        .into_rgba8();
    assert_eq!(icon.dimensions(), (96, 48));
    assert_eq!(icon.get_pixel(0, 0).0, [255, 0, 0, 255]);
}

#[test]
fn unusable_or_external_art_falls_through() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let outside = bruhs_os::temp::tempdir().unwrap();
    let png = outside.path().join("logo.png");
    image::RgbaImage::from_pixel(16, 16, image::Rgba([60u8, 30, 90, 255]))
        .save(&png)
        .unwrap();
    fs::write(root.path().join("favicon.svg"), format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="16" height="16"><image xlink:href="{}" width="16" height="16"/></svg>"#, png.display())).unwrap();
    fs::write(root.path().join("icon.png"), b"not an image").unwrap();
    image::RgbaImage::new(16, 16)
        .save(root.path().join("favicon.png"))
        .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), root.path().join("web")).unwrap();
    assert!(project_icon_png(root.path()).is_none());
    fs::copy(png, root.path().join("logo.png")).unwrap();
    assert!(project_icon_png(root.path()).is_some());
}
