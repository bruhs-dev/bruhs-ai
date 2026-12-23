use super::*;
use crate::{button, canvas, column, Context, TextStyle, View};

const BLACK: Rgb = Rgb(0, 0, 0);
const WHITE: Rgb = Rgb(255, 255, 255);

struct Fixture(bool);
impl App for Fixture {
    type Action = ();
    fn theme(&self) -> Option<Theme> {
        Some(Theme {
            dark: true,
            window: BLACK,
            surface: BLACK,
            body: TextStyle::default(),
            heading: TextStyle::default(),
            secondary: TextStyle::default(),
            selection: WHITE,
            checks: None,
        })
    }
    fn view(&self) -> View<()> {
        if self.0 {
            return button("native", "Hello", ());
        }
        let mut scene = Scene::new(WHITE);
        scene.fill(-0.5, -0.2, 1., 1.2, Rgb(240, 10, 90));
        scene.fill(0.25, 0., 0.25, 1., BLACK);
        column([canvas("chart", "Chart", scene)]).padding(2).gap(0)
    }
    fn update(&mut self, (): (), _: &mut Context<()>) {}
}

#[test]
fn reference_reuses_storage_and_clips_paint_in_order() {
    let mut r = Renderer::default();
    let ui = Session::new(Fixture(false), 12., 10.);
    let f = r.render(&ui, 2., None).unwrap();
    assert_eq!(f.size(), (24, 20));
    let ptr = f.rgba().as_ptr();
    let pixel = |x: usize, y: usize| f.pixels[y * 24 + x];
    assert_eq!(pixel(3, 6), [0, 0, 0, 255]);
    assert_eq!(pixel(4, 6), [240, 10, 90, 255]);
    assert_eq!(pixel(8, 6), [0, 0, 0, 255]);
    assert_eq!(pixel(12, 6), [255, 255, 255, 255]);
    assert_eq!(pixel(20, 6), [0, 0, 0, 255]);
    assert_eq!(pixel(4, 16), [0, 0, 0, 255]);
    assert_eq!(r.render(&ui, 1.25, None).unwrap().rgba().as_ptr(), ptr);
}

#[test]
fn reference_rounding_border_and_subpixel_coverage() {
    let mut frame = Frame::default();
    let rect = Rect {
        x: 0.,
        y: 0.,
        width: 12.,
        height: 12.,
    };
    frame.reset(rect, 1., BLACK).unwrap();
    let area = BoxPx::from_rect(rect, 1.);
    frame.fill(area, 4., WHITE);
    let old = frame.pixels.clone();
    assert_eq!(old[0], [0, 0, 0, 255]);
    assert!(old[2][0] > 0 && old[2][0] < 255);
    assert_eq!(old[6], [255; 4]);
    for y in 0..12 {
        for x in 0..12 {
            assert_eq!(old[y * 12 + x], old[(11 - y) * 12 + 11 - x]);
        }
    }
    frame.outline(area, 4., 1., Rgb(255, 0, 0));
    assert_eq!(frame.pixels[6], [255, 0, 0, 255]);
    assert_eq!(frame.pixels[18], [255; 4]);
    assert_eq!(frame.pixels[0], [0, 0, 0, 255]);
}

#[test]
fn reference_rejects_unrepresentable_controls_and_frame_sizes() {
    let mut r = Renderer::default();
    let ui = Session::new(Fixture(true), 80., 24.);
    for scale in [0., -1., f64::NAN, f64::INFINITY, 1e12] {
        assert_eq!(r.render(&ui, scale, None).err(), Some(Error::InvalidSize));
    }
    assert_eq!(
        r.render(&ui, 1., None).err(),
        Some(Error::Native {
            key: "native",
            role: Role::Button
        })
    );
}

#[test]
fn reference_png_round_trips_multiple_stored_blocks() {
    let mut r = Renderer::default();
    let ui = Session::new(Fixture(false), 192., 120.);
    let frame = r.render(&ui, 1., None).unwrap();
    let mut png = Vec::new();
    frame.write_png(&mut png).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let mut idat = Vec::new();
    let mut chunks = &png[8..];
    while !chunks.is_empty() {
        let n = usize::try_from(u32::from_be_bytes(chunks[..4].try_into().unwrap())).unwrap();
        let payload = &chunks[4..8 + n];
        let mut crc = !0u32;
        for byte in payload {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 };
            }
        }
        assert_eq!((!crc).to_be_bytes(), chunks[8 + n..12 + n]);
        match &payload[..4] {
            b"IHDR" => assert_eq!(&payload[4..], &[0, 0, 0, 192, 0, 0, 0, 120, 8, 6, 0, 0, 0]),
            b"IDAT" => idat.extend_from_slice(&payload[4..]),
            b"IEND" => assert_eq!(chunks.len(), 12),
            _ => panic!(),
        }
        chunks = &chunks[12 + n..];
    }
    assert_eq!(&idat[..2], &[0x78, 1]);
    let mut blocks = &idat[2..];
    let mut raw = Vec::new();
    loop {
        let last = blocks[0];
        let n = u16::from_le_bytes([blocks[1], blocks[2]]);
        assert_eq!(!n, u16::from_le_bytes([blocks[3], blocks[4]]));
        raw.extend_from_slice(&blocks[5..5 + usize::from(n)]);
        blocks = &blocks[5 + usize::from(n)..];
        if last == 1 {
            break;
        }
        assert_eq!(last, 0);
    }
    let mut sum = 1u64;
    let mut accum = 0u64;
    for byte in &raw {
        sum += u64::from(*byte);
        accum += sum;
    }
    assert_eq!(
        u64::from(u32::from_be_bytes(blocks.try_into().unwrap())),
        ((accum % 65521) << 16) | (sum % 65521)
    );
    assert_eq!(raw.len(), (192 * 4 + 1) * 120);
    for (row, pixels) in raw
        .as_chunks::<769>()
        .0
        .iter()
        .zip(frame.rgba().as_chunks::<768>().0)
    {
        assert_eq!(row[0], 0);
        assert_eq!(&row[1..], pixels);
    }
}

#[test]
fn a_named_button_keeps_its_native_bezel() {
    struct Named;
    impl App for Named {
        type Action = ();
        fn theme(&self) -> Option<Theme> {
            Fixture(true).theme()
        }
        fn view(&self) -> View<()> {
            button("titled", "A", ()).accessibility("Archive")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let ui = Session::new(Named, 80., 60.);
    assert!(!button_candidate(&ui.nodes()[0]), "drawn without a bezel");
}
