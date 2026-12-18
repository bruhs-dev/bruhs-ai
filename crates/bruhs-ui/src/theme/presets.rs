use super::Palette;

const fn light(accent: [u32; 6]) -> Palette {
    Palette {
        surface: [0xf7f3ee, 0xf8f5f1, 0xeae3d9, 0xeae3d9, 0xd5cec5],
        text: [0x15110d, 0x1e1a15, 0x29241f, 0x29241f, 0x645b53, 0x756a61],
        accent,
    }
}

pub(super) const PANDAN_LIGHT: Palette =
    light([0x283513, 0x344618, 0x344618, 0x445d20, 0x344618, 0x283513]);
pub(super) const BLUEBERRY_LIGHT: Palette =
    light([0x1d406e, 0x1d4e8e, 0x1d4e8e, 0x1f60b4, 0x1d4e8e, 0x1d406e]);
pub(super) const PERSIMMON_LIGHT: Palette =
    light([0x5d301b, 0x75391c, 0x75391c, 0x98481a, 0x75391c, 0x5d301b]);
pub(super) const MANGOSTEEN_LIGHT: Palette =
    light([0x393962, 0x49497c, 0x49497c, 0x5c5998, 0x49497c, 0x393962]);

const fn dark(accent: [u32; 6]) -> Palette {
    Palette {
        surface: [0x15110d, 0x1e1a15, 0x29241f, 0x2f2924, 0x3d3833],
        text: [0xf5ede7, 0xede1d8, 0xdfcfc3, 0xc3afa1, 0xab998f, 0x8b7c74],
        accent,
    }
}

pub(super) const PANDAN_DARK: Palette =
    dark([0xe3f7e1, 0xccf1c3, 0xafe194, 0x87be52, 0x76a441, 0x5e802f]);
pub(super) const BLUEBERRY_DARK: Palette =
    dark([0xdeebff, 0xc6ddff, 0xa8cbff, 0x7fb3ff, 0x599af6, 0x327de2]);
pub(super) const PERSIMMON_DARK: Palette =
    dark([0xf6ebd5, 0xf2d8ac, 0xeebe81, 0xe6974d, 0xda7825, 0xbc5c15]);
pub(super) const MANGOSTEEN_DARK: Palette =
    dark([0xefe9fb, 0xe2d7fb, 0xcdc0f8, 0xaba0ec, 0x9189db, 0x7f79c8]);
