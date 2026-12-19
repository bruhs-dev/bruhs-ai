use crate::reference::Frame;

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const MASKS: [u32; 3] = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff];

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn signed(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

pub(crate) fn png(dib: &[u8]) -> Option<Vec<u8>> {
    let header = usize::try_from(word(dib, 0)?).ok()?;
    let width = signed(dib, 4)?;
    let height = signed(dib, 8)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = word(dib, 16)?;
    let palette = usize::try_from(word(dib, 32)?).ok()?;
    if header < 40 || width <= 0 || height == 0 || !matches!(bits, 24 | 32) {
        return None;
    }
    let masks = match compression {
        BI_RGB => 0,
        BI_BITFIELDS if bits == 32 => {
            let found = [word(dib, 40)?, word(dib, 44)?, word(dib, 48)?];
            if found != MASKS {
                return None;
            }
            if header == 40 {
                12
            } else {
                0
            }
        }
        _ => return None,
    };
    let start = header
        .checked_add(masks)?
        .checked_add(palette.checked_mul(4)?)?;
    let columns = usize::try_from(width).ok()?;
    let rows = usize::try_from(height.unsigned_abs()).ok()?;
    let depth = usize::from(bits / 8);
    let stride = columns.checked_mul(depth)?.checked_add(3)? & !3;
    let data = dib.get(start..start.checked_add(stride.checked_mul(rows)?)?)?;
    let alpha = depth == 4
        && data.chunks_exact(stride).any(|row| {
            row[..columns * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] != 0)
        });
    let mut rgba = Vec::with_capacity(columns * rows * 4);
    for row in 0..rows {
        let line = if height > 0 { rows - 1 - row } else { row };
        let line = &data[line * stride..line * stride + columns * depth];
        for pixel in line.chunks_exact(depth) {
            let opacity = if alpha { pixel[3] } else { u8::MAX };
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], opacity]);
        }
    }
    let frame = Frame::from_rgba(width.unsigned_abs(), height.unsigned_abs(), &rgba)?;
    let mut out = Vec::new();
    frame.write_png(&mut out).ok()?;
    Some(out)
}

#[cfg(test)]
#[path = "dib_tests.rs"]
mod tests;
