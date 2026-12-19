use super::*;

fn reading(used: u64) -> ContextReading {
    ContextReading::new(used, "claude-sonnet-4-6")
}

#[test]
fn the_ring_turns_durian_from_75_percent_and_lychee_past_90() {
    assert_eq!(tone(reading(100_000)), Tone::Normal);
    assert_eq!(tone(reading(150_000)), Tone::Caution);
    assert_eq!(tone(reading(180_000)), Tone::Caution);
    assert_eq!(tone(reading(181_000)), Tone::Warning);
}

#[test]
fn the_ring_draws_a_track_and_a_clockwise_arc_from_the_top() {
    let track = Rgb(1, 2, 3);
    let arc = Rgb(255, 0, 16);
    let empty = ring_svg(0, arc, track);
    assert!(empty.contains("stroke=\"#010203\" stroke-opacity=\"0.25\""));
    assert!(!empty.contains("#FF0010"));
    let quarter = ring_svg(25, arc, track);
    assert!(
        quarter.contains("M 12 2.250 A 9.75 9.75 0 0 1 21.750 12.000"),
        "{quarter}"
    );
    assert!(quarter.contains("stroke-linecap=\"round\""));
    let most = ring_svg(75, arc, track);
    assert!(most.contains(" 0 1 1 2.250 12.000"), "{most}");
    let full = ring_svg(100, arc, track);
    assert_eq!(full.matches("<circle").count(), 2);
    assert!(!full.contains("<path"));
}
