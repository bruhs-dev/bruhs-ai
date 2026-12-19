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
