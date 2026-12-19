use super::*;

fn text_of(len: usize, unit: &str) -> String {
    unit.repeat(len)
}

#[test]
fn raw_modules_match_unreserved_cells() {
    for version in 1..=MAX_VERSION {
        let canvas = Canvas::new(version);
        let free = canvas.reserved.iter().filter(|&&r| !r).count();
        assert_eq!(free, raw_modules(version), "version {version}");
    }
    assert_eq!(raw_modules(1), 208);
    assert_eq!(raw_modules(40), 29648);
}

#[test]
fn alignment_centers_match_the_standard_table() {
    assert!(alignment_centers(1).is_empty());
    assert_eq!(alignment_centers(2), [6, 18]);
    assert_eq!(alignment_centers(7), [6, 22, 38]);
    assert_eq!(alignment_centers(14), [6, 26, 46, 66]);
    assert_eq!(alignment_centers(22), [6, 26, 50, 74, 98]);
    assert_eq!(alignment_centers(32), [6, 34, 60, 86, 112, 138]);
    assert_eq!(alignment_centers(36), [6, 24, 50, 76, 102, 128, 154]);
    assert_eq!(alignment_centers(40), [6, 30, 58, 86, 114, 142, 170]);
}

#[test]
fn format_and_version_words_match_the_standard() {
    assert_eq!(format_bits(QrEcc::Medium, 0), 0b101_0100_0001_0010);
    assert_eq!(format_bits(QrEcc::Low, 4), 0b110_0110_0010_1111);
    assert_eq!(format_bits(QrEcc::High, 7), 0b000_1000_0011_1011);
    assert_eq!(version_bits(7), 0x07C94);
    assert_eq!(version_bits(40), 0x28C69);
}

#[test]
fn hello_world_codewords_match_the_worked_example() {
    let text = "HELLO WORLD";
    let segment = Segment::of(text);
    let data = segment.codewords(text, 1, data_codewords(1, QrEcc::Medium));
    assert_eq!(
        data,
        [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17]
    );
    let stream = add_error_correction(&data, 1, QrEcc::Medium);
    assert_eq!(
        &stream[16..],
        [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]
    );
}

#[test]
fn single_block_interleave_keeps_order() {
    let data: Vec<u8> = (0..19).collect();
    let stream = add_error_correction(&data, 1, QrEcc::Low);
    assert_eq!(&stream[..19], &data[..]);
    assert_eq!(stream.len(), 26);
}

#[test]
fn version_one_capacities() {
    // (level, numeric, alphanumeric, byte) chars that fit version 1.
    let table = [
        (QrEcc::Low, 41, 25, 17),
        (QrEcc::Medium, 34, 20, 14),
        (QrEcc::Quartile, 27, 16, 11),
        (QrEcc::High, 17, 10, 7),
    ];
    for (ecc, numeric, alnum, byte) in table {
        for (unit, len) in [("7", numeric), ("A", alnum), ("a", byte)] {
            let fits = QrCode::encode_text(&text_of(len, unit), ecc).expect("fits");
            assert_eq!(fits.version(), 1, "{ecc:?} {unit} {len}");
            let over = QrCode::encode_text(&text_of(len + 1, unit), ecc).expect("fits");
            assert_eq!(over.version(), 2, "{ecc:?} {unit} {}", len + 1);
        }
    }
}

#[test]
fn version_forty_limits() {
    let table = [
        (QrEcc::Low, 7089, 4296, 2953),
        (QrEcc::High, 3057, 1852, 1273),
    ];
    for (ecc, numeric, alnum, byte) in table {
        for (unit, len) in [("1", numeric), ("Z", alnum), ("z", byte)] {
            let code = QrCode::encode_text(&text_of(len, unit), ecc).expect("fits");
            assert_eq!((code.version(), code.size()), (40, 177));
            assert_eq!(
                QrCode::encode_text(&text_of(len + 1, unit), ecc),
                Err(DataTooLong)
            );
        }
    }
}

#[test]
fn empty_text_is_version_one_boosted_to_high() {
    let code = QrCode::encode_text("", QrEcc::Low).expect("fits");
    assert_eq!(
        (code.version(), code.size(), code.ecc()),
        (1, 21, QrEcc::High)
    );
}

#[test]
fn ecc_boosts_only_while_data_fits() {
    // 17 bytes fill version 1 at Low, so nothing stronger fits.
    let full = QrCode::encode_text(&text_of(17, "a"), QrEcc::Low).expect("fits");
    assert_eq!(full.ecc(), QrEcc::Low);
    // 7 bytes fit version 1 at High.
    let short = QrCode::encode_text(&text_of(7, "a"), QrEcc::Low).expect("fits");
    assert_eq!(short.ecc(), QrEcc::High);
}

#[test]
fn function_patterns_are_drawn() {
    let code = QrCode::encode_text("https://example.com", QrEcc::Medium).expect("fits");
    let size = code.size();
    for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
        assert!(code.module(cx, cy));
        assert!(!code.module(cx + 2, cy));
        assert!(code.module(cx + 3, cy));
    }
    assert!(code.module(8, size - 8));
    for i in 8..size - 8 {
        assert_eq!(code.module(6, i), i % 2 == 0);
        assert_eq!(code.module(i, 6), i % 2 == 0);
    }
    assert!(!code.module(size, 0));
    assert!(!code.module(0, size));
}

#[test]
fn format_bits_decode_to_level_and_mask() {
    for ecc in [QrEcc::Low, QrEcc::Medium, QrEcc::Quartile, QrEcc::High] {
        let code = QrCode::encode_text("bruhs pairing", ecc).expect("fits");
        let size = code.size();
        let [near, split] = format_positions(size);
        let read = |copy: [(usize, usize); 15]| {
            copy.iter().enumerate().fold(0u32, |acc, (i, &(x, y))| {
                acc | u32::from(code.module(x, y)) << i
            })
        };
        assert_eq!(read(near), read(split));
        assert_eq!(read(near), format_bits(code.ecc(), code.mask()));
    }
}

#[test]
fn mode_choice_follows_the_text() {
    assert_eq!(Segment::of("0123").part, Some((Mode::Numeric, 4)));
    assert_eq!(Segment::of("AB:12").part, Some((Mode::Alphanumeric, 5)));
    assert_eq!(Segment::of("Ab").part, Some((Mode::Byte, 2)));
    assert_eq!(Segment::of("é").part, Some((Mode::Byte, 2)));
    assert_eq!(Segment::of("").part, None);
}

#[test]
fn line_penalty_counts_runs_and_finder_shapes() {
    let mut runs = Vec::new();
    // A lone 1:1:3:1:1 shape with light border on both sides scores
    // twice, plus N1 for nothing (no run reaches five).
    let line = [true, false, true, true, true, false, true];
    assert_eq!(line_penalty(&line, 7, &mut runs), 80);
    // A run of seven light modules scores 3 + 2.
    assert_eq!(line_penalty(&[false; 7], 7, &mut runs), 5);
}

#[test]
fn generator_has_the_known_degree_seven_coefficients() {
    // α exponents 87, 229, 146, 149, 238, 102, 21 (worked example).
    let expected: Vec<u8> = [87, 229, 146, 149, 238, 102, 21]
        .iter()
        .map(|&e| FIELD.exp[e])
        .collect();
    assert_eq!(generator(7), expected);
}
