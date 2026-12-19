use super::png;

fn header(size: u32, width: i32, height: i32, bits: u16, compression: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(&compression.to_le_bytes());
    out.resize(40, 0);
    out
}

fn decoded(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    let mut stream = Vec::new();
    let mut at = 8;
    while at < png.len() {
        let len = usize::try_from(u32::from_be_bytes(png[at..at + 4].try_into().unwrap())).unwrap();
        if &png[at + 4..at + 8] == b"IDAT" {
            stream.extend_from_slice(&png[at + 8..at + 8 + len]);
        }
        at += 12 + len;
    }
    let stored = &stream[2..];
    let mut raw = Vec::new();
    let mut at = 0;
    loop {
        let last = stored[at] & 1;
        let len = usize::from(u16::from_le_bytes([stored[at + 1], stored[at + 2]]));
        raw.extend_from_slice(&stored[at + 5..at + 5 + len]);
        at += 5 + len;
        if last == 1 {
            break;
        }
    }
    let stride = usize::try_from(width).unwrap() * 4 + 1;
    let pixels = raw
        .chunks(stride)
        .flat_map(|row| row[1..].to_vec())
        .collect();
    (width, height, pixels)
}

#[test]
fn bottom_up_24_bit_rows_flip_and_turn_opaque() {
    let mut dib = header(40, 1, 2, 24, 0);
    dib.extend_from_slice(&[0, 0, 255, 0]);
    dib.extend_from_slice(&[255, 0, 0, 0]);
    let (width, height, pixels) = decoded(&png(&dib).unwrap());
    assert_eq!((width, height), (1, 2));
    assert_eq!(pixels, [0, 0, 255, 255, 255, 0, 0, 255]);
}

#[test]
fn top_down_bitfields_keep_alpha() {
    let mut dib = header(40, 2, -1, 32, 3);
    for mask in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff] {
        dib.extend_from_slice(&mask.to_le_bytes());
    }
    dib.extend_from_slice(&[1, 2, 3, 128, 4, 5, 6, 0]);
    let (_, _, pixels) = decoded(&png(&dib).unwrap());
    assert_eq!(pixels, [3, 2, 1, 128, 6, 5, 4, 0]);
}

#[test]
fn zero_alpha_32_bit_pixels_are_opaque() {
    let mut dib = header(40, 1, 1, 32, 0);
    dib.extend_from_slice(&[9, 8, 7, 0]);
    let (_, _, pixels) = decoded(&png(&dib).unwrap());
    assert_eq!(pixels, [7, 8, 9, 255]);
}

#[test]
fn palettes_odd_masks_and_short_data_are_refused() {
    assert!(png(&header(40, 1, 1, 8, 0)).is_none());
    assert!(png(&header(40, 1, 1, 24, 1)).is_none());
    let mut masked = header(40, 1, 1, 32, 3);
    for mask in [0x0000_00ffu32, 0x0000_ff00, 0x00ff_0000] {
        masked.extend_from_slice(&mask.to_le_bytes());
    }
    masked.extend_from_slice(&[0; 4]);
    assert!(png(&masked).is_none());
    let mut short = header(40, 4, 4, 32, 0);
    short.extend_from_slice(&[0; 8]);
    assert!(png(&short).is_none());
}
