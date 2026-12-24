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

fn draw(text: &'static str, wrap: bool) -> ink::Image {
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
    ink::draw(label.view(), SIZE.0, SIZE.1)
}
