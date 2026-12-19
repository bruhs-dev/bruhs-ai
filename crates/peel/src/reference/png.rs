use super::Frame;
use std::io::{self, Write};

const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    let mut n = 0u32;
    while i < table.len() {
        let mut value = n;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ if value & 1 != 0 { 0xedb88320 } else { 0 };
            bit += 1;
        }
        table[i] = value;
        i += 1;
        n += 1;
    }
    table
};

fn chunk(out: &mut impl Write, kind: &[u8; 4], bytes: &[u8]) -> io::Result<()> {
    let len = u32::try_from(bytes.len()).expect("bounded PNG chunk");
    out.write_all(&len.to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(bytes)?;
    let mut crc = !0u32;
    for byte in kind.iter().chain(bytes) {
        crc = CRC[usize::from(crc.to_le_bytes()[0] ^ *byte)] ^ (crc >> 8);
    }
    out.write_all(&(!crc).to_be_bytes())
}

impl Frame {
    #[cfg(any(test, all(feature = "native", target_os = "windows")))]
    pub(crate) fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Self> {
        let count = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        if count == 0 || rgba.len() != count.checked_mul(4)? {
            return None;
        }
        let pixels = rgba.as_chunks::<4>().0.to_vec();
        Some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Write a deterministic RGBA PNG with stored DEFLATE blocks. The
    /// temporary buffer is bounded independently of the frame size.
    pub fn write_png(&self, mut out: impl Write) -> io::Result<()> {
        if self.pixels.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty frame"));
        }
        out.write_all(b"\x89PNG\r\n\x1a\n")?;
        let mut header = [0u8; 13];
        header[..4].copy_from_slice(&self.width.to_be_bytes());
        header[4..8].copy_from_slice(&self.height.to_be_bytes());
        header[8] = 8;
        header[9] = 6;
        chunk(&mut out, b"IHDR", &header)?;
        chunk(&mut out, b"IDAT", &[0x78, 0x01])?;
        let stride = usize::try_from(self.width).expect("bounded width") * 4;
        let (mut a, mut b) = (1u32, 0u32);
        let mut buffer = Vec::with_capacity(65540);
        buffer.resize(5, 0);
        let total = self.rgba().len() + usize::try_from(self.height).expect("bounded height");
        let raw = self
            .rgba()
            .chunks_exact(stride)
            .flat_map(|row| std::iter::once(0).chain(row.iter().copied()));
        for (index, byte) in raw.enumerate() {
            a = (a + u32::from(byte)) % 65521;
            b = (b + a) % 65521;
            buffer.push(byte);
            let last = index + 1 == total;
            if last || buffer.len() == 65540 {
                let len = u16::try_from(buffer.len() - 5).expect("stored block");
                buffer[0] = u8::from(last);
                buffer[1..3].copy_from_slice(&len.to_le_bytes());
                buffer[3..5].copy_from_slice(&(!len).to_le_bytes());
                chunk(&mut out, b"IDAT", &buffer)?;
                buffer.truncate(5);
            }
        }
        chunk(&mut out, b"IDAT", &((b << 16) | a).to_be_bytes())?;
        chunk(&mut out, b"IEND", &[])
    }
}
