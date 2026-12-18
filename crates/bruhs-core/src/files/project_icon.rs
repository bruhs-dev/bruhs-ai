//! Discover local project artwork and render a small PNG for project lists.
use image::{ImageFormat, ImageReader, Limits};
use resvg::{tiny_skia, usvg};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
};

const ICON_SIDE: u16 = 96;
const MAX_ICON_BYTES: u64 = 1024 * 1024;

/// Find a checkout's favicon or logo and return a PNG thumbnail. Call on a blocking worker.
pub fn project_icon_png(root: &Path) -> Option<Vec<u8>> {
    let root = root.canonicalize().ok()?;
    if let Some(png) = app_icon(&root, &root) {
        return Some(png);
    }

    // Check conventional web app folders in a monorepo without walking its source tree.
    let mut apps = Vec::new();
    for parent in [root.clone(), root.join("apps")] {
        let Some(parent) = parent.canonicalize().ok().filter(|p| p.starts_with(&root)) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.take(256).flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let suffix = name.rsplit(['-', '_']).next().unwrap_or("");
            if let Some(rank) = ["web", "frontend", "client", "site", "website"]
                .iter()
                .position(|kind| *kind == suffix)
            {
                apps.push((rank, entry.path()));
            }
        }
    }
    apps.sort_unstable();
    apps.into_iter()
        .take(8)
        .find_map(|(_, app)| app_icon(&root, &app))
}

fn app_icon(root: &Path, app: &Path) -> Option<Vec<u8>> {
    const DIRECTORIES: &[&str] = &[
        "",
        "public",
        "app",
        "src/app",
        "static",
        "src/assets",
        "assets",
        "src-tauri/icons",
    ];
    const NAMES: &[&str] = &[
        "favicon.svg",
        "favicon.png",
        "favicon.ico",
        "favicon-32x32.png",
        "favicon-16x16.png",
        "icon.svg",
        "icon.png",
        "apple-touch-icon.png",
        "apple-icon.png",
        "logo.svg",
        "logo.png",
    ];
    let directories: Vec<_> = DIRECTORIES
        .iter()
        .filter_map(|dir| app.join(dir).canonicalize().ok())
        .filter(|dir| dir.starts_with(root) && dir.is_dir())
        .collect();
    NAMES.iter().find_map(|name| {
        directories
            .iter()
            .find_map(|dir| project_thumbnail(root, &dir.join(name)))
    })
}

fn project_thumbnail(root: &Path, candidate: &Path) -> Option<Vec<u8>> {
    let path = candidate.canonicalize().ok()?;
    let relative = path.strip_prefix(root).ok()?;
    #[cfg(unix)]
    let file = {
        use std::os::unix::ffi::OsStrExt;
        crate::mobile::diff::confined_file(root, relative.as_os_str().as_bytes()).ok()?
    };
    #[cfg(not(unix))]
    let file = fs::File::open(root.join(relative)).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_ICON_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ICON_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if u64::try_from(bytes.len()).ok()? > MAX_ICON_BYTES {
        return None;
    }
    if candidate.extension()?.eq_ignore_ascii_case("svg") {
        svg_thumbnail(&bytes)
    } else {
        raster_thumbnail(&bytes)
    }
}

fn raster_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Ico | ImageFormat::Png)) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let side = u32::from(ICON_SIDE);
    let thumb = reader.decode().ok()?.thumbnail(side, side).into_rgba8();
    if thumb.pixels().all(|pixel| pixel.0[3] == 0) {
        return None;
    }
    let mut png = Cursor::new(Vec::new());
    thumb.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

fn svg_thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let xml = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            nodes_limit: 16_384,
            ..Default::default()
        },
    )
    .ok()?;
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&xml, &options).ok()?;
    let size = tree.size();
    let side = f32::from(ICON_SIDE);
    let scale = side / size.width().max(size.height());
    if !scale.is_finite() {
        return None;
    }
    let target = tiny_skia::Size::from_wh(
        (size.width() * scale).clamp(1., side),
        (size.height() * scale).clamp(1., side),
    )?
    .to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(target.width(), target.height())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    if pixmap.pixels().iter().all(|pixel| pixel.alpha() == 0) {
        return None;
    }
    pixmap.encode_png().ok()
}

#[cfg(test)]
mod tests;
