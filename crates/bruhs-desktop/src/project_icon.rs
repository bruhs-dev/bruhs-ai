use std::{
    io::{self, Cursor, Read},
    path::Path,
};

pub(super) fn thumbnail(path: &Path) -> io::Result<Vec<u8>> {
    if !path.is_file() {
        return Err(io::Error::other("Choose a regular image file."));
    }
    let file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Choose an image smaller than 16 MB."));
    }
    let mut bytes = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Choose an image smaller than 16 MB."));
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let thumb = reader
        .decode()
        .map_err(|_| {
            io::Error::other("Choose a PNG, JPEG, GIF or WebP image up to 8192 pixels per side.")
        })?
        .thumbnail(96, 96);
    let mut png = Cursor::new(Vec::new());
    thumb
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(io::Error::other)?;

    Ok(png.into_inner())
}

#[cfg(test)]
#[path = "project_icon/tests.rs"]
mod tests;
