use bruhs_models::{
    logic::attachments::MAX_IMAGE_TOTAL_BYTES,
    num::{ToFloatLossy as _, ToIntSaturating as _},
    whiteboard::{export_svg, PortableBoard, ShapeKind, MAX_PORTABLE_BYTES},
};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::sync::{Arc, LazyLock};

const FAMILY: &str = "Monaspace Argon";
const LIMIT: &str = "This board exceeds the PNG export budget. Export SVG instead.";

static FONTS: LazyLock<Arc<usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = usvg::fontdb::Database::new();
    let argon: &[u8] = include_bytes!("../../../assets/fonts/MonaspaceArgon-Regular.otf");
    fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(argon)));
    fonts.set_monospace_family(FAMILY);
    Arc::new(fonts)
});

fn options() -> usvg::Options<'static> {
    usvg::Options {
        font_family: FAMILY.into(),
        fontdb: Arc::clone(&FONTS),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|mime, data, _| match mime {
                "image/png" => Some(usvg::ImageKind::PNG(data)),
                "image/jpeg" => Some(usvg::ImageKind::JPEG(data)),
                "image/webp" => Some(usvg::ImageKind::WEBP(data)),
                "image/gif" => Some(usvg::ImageKind::GIF(data)),
                _ => None,
            }),
        },
        ..Default::default()
    }
}

fn check_input(data: &PortableBoard) -> Result<(), String> {
    let mut bytes_left = MAX_IMAGE_TOTAL_BYTES;
    let mut label_bytes = 0usize;
    let mut points = 0usize;
    if data.board.shapes.len() > 100_000 {
        return Err(LIMIT.into());
    }
    for shape in data.board.shapes.values() {
        label_bytes = label_bytes.saturating_add(shape.text.len());
        match &shape.kind {
            ShapeKind::Image { asset_id } => {
                let asset = data
                    .board
                    .assets
                    .get(asset_id)
                    .ok_or("Missing board image.")?;
                bytes_left = bytes_left.checked_sub(asset.bytes).ok_or(LIMIT)?;
            }
            ShapeKind::Freehand { points: path } => {
                points = points.saturating_add(path.len());
            }
            _ => {}
        }
        if label_bytes > 512 * 1024 || points > 1_000_000 {
            return Err(LIMIT.into());
        }
    }
    Ok(())
}

fn dimensions(size: usvg::Size) -> Result<(u32, u32, Transform), String> {
    let width = f64::from(size.width());
    let height = f64::from(size.height());
    let scale = (MAX_IMAGE_TOTAL_BYTES.to_f64_lossy() / (width * height * 4.))
        .sqrt()
        .min(1.)
        .min(8192. / width)
        .min(8192. / height);
    if !scale.is_finite() || scale <= 0. {
        return Err(LIMIT.into());
    }
    let w = (width * scale).to_u32_saturating().clamp(1, 8192);
    let h = (height * scale).to_u32_saturating().clamp(1, 8192);
    if u64::from(w) * u64::from(h) * 4 > MAX_IMAGE_TOTAL_BYTES {
        return Err(LIMIT.into());
    }
    let scale = scale.to_f32_lossy();
    Ok((w, h, Transform::from_scale(scale, scale)))
}

pub(super) fn encode(data: &PortableBoard) -> Result<Vec<u8>, String> {
    check_input(data)?;
    let svg = export_svg(&data.board, &data.payloads, None).map_err(|err| err.to_string())?;
    if u64::try_from(svg.len()).unwrap_or(u64::MAX) > MAX_PORTABLE_BYTES {
        return Err(LIMIT.into());
    }
    let tree = usvg::Tree::from_str(&svg, &options()).map_err(|err| err.to_string())?;
    drop(svg);
    let (width, height, transform) = dimensions(tree.size())?;
    let mut pixmap = Pixmap::new(width, height).ok_or(LIMIT)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    drop(tree);
    let bytes = pixmap.encode_png().map_err(|err| err.to_string())?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_IMAGE_TOTAL_BYTES {
        return Err(LIMIT.into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_models::whiteboard::{import_board_file, BoardDocument, Color, Rect, Shape};
    use bruhs_models::Uuid;

    fn board() -> PortableBoard {
        let mut board = BoardDocument::empty(
            Uuid::new_v4().to_string(),
            "/synthetic".into(),
            "Notes".into(),
            1,
        );
        board.background = Color::rgb(255, 255, 255);
        PortableBoard {
            board,
            payloads: Default::default(),
        }
    }

    fn render(data: &PortableBoard) -> Pixmap {
        Pixmap::decode_png(&encode(data).unwrap()).unwrap()
    }

    #[test]
    fn png_preserves_canvas_margins_rotation_and_channels() {
        let mut data = board();
        let empty = render(&data);
        assert_eq!((empty.width(), empty.height()), (680, 520));
        let mut shape = Shape::node(
            "example".into(),
            ShapeKind::Rectangle,
            Rect::new(-60., 30., 80., 40.),
            1,
            String::new(),
        );
        shape.rotation = std::f64::consts::FRAC_PI_2;
        shape.style.fill = Some(Color::rgb(210, 40, 83));
        data.board.shapes.insert(shape.id.clone(), shape);
        let image = render(&data);
        assert_eq!((image.width(), image.height()), (80, 120));
        let center = image.pixel(40, 60).unwrap();
        assert_eq!(
            (center.red(), center.green(), center.blue(), center.alpha()),
            (210, 40, 83, 255)
        );
        assert_eq!(image.pixel(5, 5).unwrap().red(), 255);
    }

    #[test]
    fn only_bundled_argon_renders_labels() {
        let opts = options();
        let mut faces = opts.fontdb.faces();
        assert!(faces
            .next()
            .unwrap()
            .families
            .iter()
            .any(|(family, _)| family == FAMILY));
        assert!(faces.next().is_none());
        let mut data = board();
        let mut text = Shape::node(
            "text".into(),
            ShapeKind::Text,
            Rect::new(0., 0., 160., 56.),
            1,
            "Peel & <Bruhs>".into(),
        );
        text.style.stroke = Color::rgb(10, 20, 30);
        data.board.shapes.insert(text.id.clone(), text);
        let image = render(&data);
        assert!(image.pixels().iter().filter(|p| p.red() < 80).count() > 30);
    }

    #[test]
    fn embedded_png_survives_legacy_import_and_corruption_is_rejected() {
        let mut data = import_board_file(
            include_str!("../../../../../bench/whiteboard/fixtures/excalidraw-v2.excalidraw"),
            "fixture.excalidraw",
            "/synthetic".into(),
            1,
        )
        .unwrap()
        .portable;
        let image = render(&data);
        assert!(image
            .pixels()
            .iter()
            .any(|p| p.red() > 200 && p.green() < 30 && p.blue() < 30 && p.alpha() == 255));
        data.payloads
            .values_mut()
            .next()
            .unwrap()
            .data_base64
            .clear();
        assert!(encode(&data).is_err());
    }

    #[test]
    fn no_paths_urls_or_nested_svg_are_resolved() {
        let opts = options();
        for href in [
            "file:///unused.png",
            "other.png",
            "https://example.invalid/test.png",
        ] {
            assert!((opts.image_href_resolver.resolve_string)(href, &opts).is_none());
        }
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#;
        assert!((opts.image_href_resolver.resolve_data)(
            "image/svg+xml",
            Arc::new(svg.to_vec()),
            &opts
        )
        .is_none());
    }

    #[test]
    fn scaling_obeys_pixel_and_edge_limits_without_large_allocations() {
        let size = |w, h| dimensions(usvg::Size::from_wh(w, h).unwrap()).unwrap();
        let (w, h, _) = size(16_384., 2048.);
        assert_eq!((w, h), (8192, 1024));
        let (w, h, _) = size(100_000., 100_000.);
        assert_eq!(w, h);
        assert!(u64::from(w) * u64::from(h) * 4 <= MAX_IMAGE_TOTAL_BYTES);
        assert!(u64::from(w + 1) * u64::from(h + 1) * 4 > MAX_IMAGE_TOTAL_BYTES);
    }

    #[test]
    fn repeated_embedded_images_are_bounded_before_svg_expansion() {
        use bruhs_models::{logic::attachments::MAX_IMAGE_BYTES, whiteboard::Asset};
        let mut data = board();
        let asset = Asset {
            id: "repeat".into(),
            mime: "image/png".into(),
            bytes: MAX_IMAGE_BYTES,
            width: 2,
            height: 2,
            sha256: "a".repeat(64),
        };
        data.board.assets.insert(asset.id.clone(), asset);
        for index in 0..=MAX_IMAGE_TOTAL_BYTES / MAX_IMAGE_BYTES {
            let shape = Shape::node(
                format!("piece-{index}"),
                ShapeKind::Image {
                    asset_id: "repeat".into(),
                },
                Rect::new(0., 0., 12., 12.),
                1,
                String::new(),
            );
            data.board.shapes.insert(shape.id.clone(), shape);
        }
        assert_eq!(check_input(&data), Err(LIMIT.into()));
    }
}
