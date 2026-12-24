use super::*;
use crate::macos::ink;

const SIZE: (u16, u16) = (150, 36);

struct Label(&'static str, bool);

impl App for Label {
    type Action = ();
    fn view(&self) -> crate::View<()> {
        crate::label("label", self.0).control_style(ControlStyle {
            text: crate::TextStyle {
                font: crate::Font::Monospace,
                size: 12,
                foreground: Some(crate::Rgb(0, 0, 0)),
                ..Default::default()
            },
            wrap_label: self.1,
            line_height: Some(18.),
            ..Default::default()
        })
    }
    fn update(&mut self, (): (), _: &mut crate::Context<()>) {}
}

fn draw(text: &'static str, wrap: bool) -> ink::Coverage {
    // SAFETY: These tests create, draw and drop unmounted labels on one thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let ui = Session::new(Label(text, wrap), SIZE.0.into(), SIZE.1.into());
    let node = &ui.nodes()[0];
    let mut label = Mounted::make(mtm, node.key, &node.control, None, None);
    let frame = NSRect::new(
        NSPoint::default(),
        NSSize::new(SIZE.0.into(), SIZE.1.into()),
    );
    label.sync(node, frame, None, &[], false);
    ink::draw_at_2x(label.view(), SIZE.0, SIZE.1)
}

#[test]
fn a_wrapped_label_cut_short_ends_in_an_ellipsis() {
    let whole = draw("HHHHHHHHHHHH HHHHHHHHHHHH", true);
    let cut = draw("HHHHHHHHHHHH HHHHHHHHHHHH HHHHHHHHHHHH", true);
    let lines = ink::row_bands(&whole);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(ink::row_bands(&cut), lines);
    let end = ink::column_range(&whole, lines[1]).1;
    assert!(
        ink::column_range(&cut, lines[1]).1 > end,
        "the cut is hidden"
    );
    assert!(
        ink::matches_left_of(&whole, &cut, lines[1], end),
        "letters were squeezed"
    );
}
