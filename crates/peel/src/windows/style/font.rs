use read_fonts::{
    tables::{name::NameId, os2::SelectionFlags},
    types::Version16Dot16,
    FontRef, TableProvider,
};

pub(super) struct Metadata {
    pub family: String,
    pub weight: i32,
    pub italic: bool,
}

pub(super) fn metadata(bytes: &[u8]) -> Option<Metadata> {
    let font = FontRef::from_index(bytes, 0).ok()?;
    let head = font.head().ok()?;
    font.hhea().ok()?;
    let maxp = font.maxp().ok()?;
    if !(16..=16384).contains(&head.units_per_em())
        || !matches!(head.index_to_loc_format(), 0 | 1)
        || maxp.num_glyphs() == 0
        || !matches!(
            maxp.version(),
            Version16Dot16::VERSION_0_5 | Version16Dot16::VERSION_1_0
        )
    {
        return None;
    }
    let names = font.name().ok()?;
    let family = names
        .name_record()
        .iter()
        .filter(|record| record.name_id() == NameId::FAMILY_NAME && record.is_unicode())
        .filter_map(|record| record.string(names.string_data()).ok())
        .map(|name| name.to_string())
        .find(|name| !name.is_empty() && !name.contains(['\0', char::REPLACEMENT_CHARACTER]))?;
    let os2 = font.os2().ok();
    let weight = os2
        .as_ref()
        .map_or(400, |table| i32::from(table.us_weight_class()));
    let italic = os2.is_some_and(|table| table.fs_selection().contains(SelectionFlags::ITALIC))
        || font
            .post()
            .is_ok_and(|table| table.italic_angle().to_bits() != 0);
    Some(Metadata {
        family,
        weight,
        italic,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const OS2: usize = 108;
    const HEAD: usize = 188;
    const MAXP: usize = 280;
    const NAME: usize = 288;
    const POST: usize = 312;

    fn face() -> Vec<u8> {
        let mut bytes = Vec::from(*b"OTTO\x00\x06\x00\x40\x00\x02\x00\x20");
        for (tag, offset, size) in [
            (b"OS/2", OS2, 78u32),
            (b"head", HEAD, 54),
            (b"hhea", 244, 36),
            (b"maxp", MAXP, 6),
            (b"name", NAME, 24),
            (b"post", POST, 32),
        ] {
            bytes.extend(tag);
            bytes.extend(0u32.to_be_bytes());
            bytes.extend(u32::try_from(offset).expect("small fixture").to_be_bytes());
            bytes.extend(size.to_be_bytes());
        }
        bytes.resize(NAME, 0);
        bytes[OS2 + 4..OS2 + 6].copy_from_slice(&600u16.to_be_bytes());
        bytes[HEAD + 18..HEAD + 20].copy_from_slice(&1000u16.to_be_bytes());
        bytes[MAXP..MAXP + 6].copy_from_slice(&[0, 0, 0x50, 0, 0, 1]);
        for field in [0u16, 1, 18, 3, 1, 0x0409, 1, 6, 0] {
            bytes.extend(field.to_be_bytes());
        }
        bytes.extend("Aé字".encode_utf16().flat_map(u16::to_be_bytes));
        bytes.extend(0x0003_0000u32.to_be_bytes());
        bytes.resize(POST + 32, 0);
        bytes
    }

    #[test]
    fn malformed_face_with_a_valid_family_is_rejected() {
        for offset in [MAXP + 5, MAXP + 2] {
            let mut bytes = face();
            bytes[offset] = 0;
            assert!(metadata(&bytes).is_none(), "invalid glyph header");
        }
        let mut bytes = face();
        bytes[HEAD + 18..HEAD + 20].fill(0);
        assert!(metadata(&bytes).is_none());
    }

    #[test]
    fn embedded_family_weight_and_both_italic_signals() {
        let mut bytes = face();
        let regular = metadata(&bytes).expect("Unicode family");
        assert_eq!(regular.family, "Aé字");
        assert_eq!(regular.weight, 600);
        assert!(!regular.italic);
        bytes[OS2 + 63] = 1;
        assert!(metadata(&bytes).expect("OS/2 selection").italic);
        bytes[OS2 + 63] = 0;
        bytes[POST + 4..POST + 8].copy_from_slice(&(-12i32 << 16).to_be_bytes());
        assert!(metadata(&bytes).expect("post angle").italic);
        bytes[12..16].copy_from_slice(b"NONE");
        assert_eq!(metadata(&bytes).expect("no OS/2").weight, 400);
    }

    #[test]
    fn malformed_or_unusable_family_keeps_system_fallback() {
        let mut bytes = face();
        assert!(metadata(&[]).is_none());
        assert!(metadata(&bytes[..NAME + 20]).is_none());
        bytes[NAME + 20..NAME + 22].fill(0);
        assert!(metadata(&bytes).is_none());
    }
}
