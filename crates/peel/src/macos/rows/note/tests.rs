use super::*;

const TITLE: &str = "A thread title that is much too long for its row";

fn font() -> TextStyle {
    TextStyle {
        font: crate::Font::Monospace,
        size: 12,
        ..Default::default()
    }
}

fn gap_before_note(item: &Item, available: f64, drawn: f64) -> f64 {
    let (title, _) = title_and_note_widths(item, available, font());
    (available - LABEL_INSET - drawn) - (title - LABEL_INSET)
}

#[test]
fn a_row_title_runs_up_to_a_short_note() {
    for note in ["now", "5", "12m"] {
        let item = Item::new(1, TITLE).trailing(note);
        let gap = gap_before_note(&item, 300., style::text_width(note, font()).ceil());
        assert!(
            (gap - NOTE_GAP).abs() < 0.01,
            "{gap} points are empty before {note:?}"
        );
    }
}

#[test]
fn a_note_is_never_narrower_than_its_text() {
    for note in ["now", "WWWWWWW", "Today"] {
        let (_, width) = title_and_note_widths(&Item::new(1, TITLE).trailing(note), 300., font());
        let text = width - 2. * LABEL_INSET;
        assert!(text >= style::text_width(note, font()), "{note:?} is cut");
    }
}

#[test]
fn a_long_note_leaves_the_title_two_thirds_of_the_row() {
    let item = Item::new(1, "Title").trailing("Waiting for someone to approve it");
    assert!((title_and_note_widths(&item, 120., font()).1 - 40.).abs() < 0.01);
    assert!((title_and_note_widths(&item, 600., font()).1 - WIDEST).abs() < 0.01);
}

#[test]
fn a_status_dot_leaves_the_title_everything_but_its_own_width() {
    let red = crate::Rgb::from_hex(0x00ff_0000);
    let item = Item::new(1, TITLE).status(red, "Waiting for approval");
    let (_, dot) = title_and_note_widths(&item, 300., font());
    assert!((dot - DOT - NOTE_GAP).abs() < 0.01, "{dot}");
    let (_, text) = title_and_note_widths(&item, 60., font());
    assert!(
        (text - 20.).abs() < 0.01,
        "too narrow for the dot, the note shows as text"
    );
}

#[test]
fn a_row_title_runs_up_to_its_status_dot() {
    let item = Item::new(1, TITLE).status(crate::Rgb(255, 0, 0), "Failed");
    let gap = gap_before_note(&item, 300., DOT);
    assert!(
        (gap - NOTE_GAP).abs() < 0.01,
        "{gap} points are empty before the dot"
    );
}
