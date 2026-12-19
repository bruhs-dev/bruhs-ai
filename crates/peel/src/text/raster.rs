#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u32 = 16 * 1024 * 1024;

fn jpeg_size(mut data: &[u8]) -> Option<(u32, u32)> {
    data = &data[..data.len().min(1024 * 1024)];
    for _ in 0..256 {
        data = data.strip_prefix(&[0xff])?;
        data = &data[data.iter().position(|&byte| byte != 0xff)?..];
        let (&marker, segment) = data.split_first()?;
        let len = usize::from(u16::from_be_bytes(segment.get(..2)?.try_into().ok()?));
        let fields = segment.get(2..len)?;
        match marker {
            0xc0..=0xc2 => {
                let height = u16::from_be_bytes(fields.get(1..3)?.try_into().ok()?);
                let width = u16::from_be_bytes(fields.get(3..5)?.try_into().ok()?);
                return Some((u32::from(width), u32::from(height)));
            }
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => data = &segment[len..],
            _ => return None,
        }
    }
    None
}

pub(crate) fn header(bytes: &[u8]) -> Option<(&'static str, (u32, u32))> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let (kind, (width, height)) =
        if let Some(header) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
            let width = u32::from_be_bytes(header.get(..4)?.try_into().ok()?);
            let height = u32::from_be_bytes(header.get(4..8)?.try_into().ok()?);
            ("png", (width, height))
        } else {
            ("jpeg", jpeg_size(bytes.strip_prefix(&[0xff, 0xd8])?)?)
        };
    ((1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && width * height <= MAX_PIXELS)
        .then_some((kind, (width, height)))
}
