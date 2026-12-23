use super::*;

fn read(position: &ReadingPosition, body: &str) -> TextSnapshot {
    let mut text = position.buffer();
    text.push(body);
    text.snapshot()
}

#[test]
fn reading_position_tracks_logical_lines_through_unicode_and_reflow() {
    let position = ReadingPosition::default();
    let before = read(&position, "🍊\r\nabc\nxyz");
    assert!(position.resolve(&before).is_none());
    before
        .reading_position()
        .unwrap()
        .record(&before, 5, 60., -3.);
    drop(before);
    let after = read(&position, "apple\nabc\nxyz");
    assert_eq!(position.resolve(&after), Some((7, 60., -3.)));
    assert_eq!(
        position.resolve(&read(&position, "apple\n🍊b")),
        Some((6, 60., -3.))
    );
    assert_eq!(
        position.resolve(&read(&position, "apple\n\n")),
        Some((6, 60., -3.))
    );
    assert_eq!(position.resolve(&read(&position, "")), None);
}

#[test]
fn reading_position_clamps_shortened_lines_and_stays_out_of_unrelated_buffers() {
    let position = ReadingPosition::default();
    let before = read(&position, "one\ntwo\nthree");
    position.record(&before, 12, 0., 1.);
    assert_eq!(
        position.resolve(&read(&position, "a\n🍊")),
        Some((2, 0., 1.))
    );
    let plain = TextBuffer::default();
    assert!(plain.snapshot().reading_position().is_none());
    assert!(ReadingPosition::default().resolve(&before).is_none());
    position.record(&before, usize::MAX, 0., 0.);
    assert!(position.resolve(&before).is_none());
}
