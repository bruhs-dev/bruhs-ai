use super::*;
use crate::{hovered_reveal, HoverReveal, TextBuffer};

struct Doc(Rc<[HoverReveal]>);

impl crate::App for Doc {
    type Action = ();
    fn view(&self) -> View<()> {
        let mut text = TextBuffer::default();
        text.push_styled("Answer\nCopy  12s", crate::TextStyle::default());
        document("doc", "Transcript", text.snapshot()).hover_reveals(self.0.clone())
    }
    fn update(&mut self, (): (), _: &mut crate::Context<()>) {}
}

fn reveal(hover: std::ops::Range<usize>, shown: std::ops::Range<usize>) -> HoverReveal {
    HoverReveal { hover, shown }
}

#[test]
fn a_document_keeps_its_hover_reveals_for_the_host() {
    let reveals: Rc<[HoverReveal]> = vec![reveal(0..16, 7..16)].into();
    let ui = crate::Session::new(Doc(reveals.clone()), 300., 200.);
    let Some(Control::Document {
        reveals: mounted, ..
    }) = ui.node("doc").map(|n| &n.control)
    else {
        panic!("document mounted");
    };
    assert_eq!(**mounted, *reveals);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "assertion failed")]
fn a_reveal_past_the_text_is_rejected() {
    let _ = crate::Session::new(Doc(vec![reveal(0..40, 7..16)].into()), 300., 200.);
}

#[test]
fn the_reveal_under_the_pointer_includes_its_closing_line_break() {
    let reveals = [reveal(0..16, 7..16), reveal(20..30, 25..30)];
    assert_eq!(hovered_reveal(&reveals, Some(0)), Some(0));
    assert_eq!(hovered_reveal(&reveals, Some(16)), Some(0));
    assert_eq!(hovered_reveal(&reveals, Some(17)), None);
    assert_eq!(hovered_reveal(&reveals, Some(30)), Some(1));
    assert_eq!(hovered_reveal(&reveals, None), None);
}

#[test]
fn a_copy_leaves_out_shown_text_and_the_line_break_before_it() {
    let text = "Answer\nCopy  12s\nNext\nFork\n";
    let reveals = [reveal(0..17, 7..16), reveal(17..27, 22..26)];
    let all = crate::copied_without_reveals(text, 0..27, &reveals);
    assert_eq!(all.as_deref(), Some("Answer\nNext\n"));
    assert_eq!(
        crate::copied_without_reveals(text, 2..12, &reveals).as_deref(),
        Some("swer")
    );
    assert_eq!(crate::copied_without_reveals(text, 0..6, &reveals), None);
    assert_eq!(crate::copied_without_reveals(text, 17..21, &reveals), None);
}

#[test]
fn a_copy_counts_utf16_units_and_keeps_a_shown_line_with_no_break_before_it() {
    let text = "é😀 Copy";
    let reveals = [reveal(0..8, 4..8)];
    assert_eq!(
        crate::copied_without_reveals(text, 0..8, &reveals).as_deref(),
        Some("é😀 ")
    );
    assert_eq!(crate::copied_without_reveals(text, 0..8, &[]), None);
}

#[test]
fn a_copy_handles_reveals_out_of_order_and_overlapping() {
    let text = "Answer\nCopy  12s\nNext\nFork\n";
    let reveals = [
        reveal(17..27, 22..26),
        reveal(0..17, 9..16),
        reveal(0..17, 7..12),
    ];
    assert_eq!(
        crate::copied_without_reveals(text, 0..27, &reveals).as_deref(),
        Some("Answer\nNext\n")
    );
    assert_eq!(
        crate::copied_without_reveals(text, 10..24, &reveals).as_deref(),
        Some("\nNext")
    );
}

#[test]
fn a_select_all_copy_of_a_long_transcript_stays_linear() {
    let turn = "An answer that runs on for a while.\nCopy  12s\n";
    let turns = 20_000;
    let text = turn.repeat(turns);
    let len = turn.len();
    let reveals: Vec<_> = (0..turns)
        .map(|i| reveal(i * len..(i + 1) * len, i * len + 36..i * len + 45))
        .collect();
    let started = std::time::Instant::now();
    let copied = crate::copied_without_reveals(&text, 0..text.len(), &reveals).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert_eq!(
        copied,
        "An answer that runs on for a while.\n".repeat(turns)
    );
}
