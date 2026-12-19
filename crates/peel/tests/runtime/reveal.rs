use super::super::*;

#[derive(Default)]
struct Header {
    renames: u8,
}

impl App for Header {
    type Action = u8;
    fn view(&self) -> View<u8> {
        column([
            row([
                label("title", "Plan the week").width(120),
                button("rename", "Rename", 1)
                    .width(24)
                    .control_style(ControlStyle {
                        reveal_with: Some(&["title", "details"]),
                        ..ControlStyle::default()
                    }),
                spacer(),
                button("details", "Details", 2).width(80),
            ])
            .height(32),
            label("body", "Notes").height(40),
        ])
    }
    fn label_double_clicked(&self, label: Key) -> Option<u8> {
        (label == "title").then_some(1)
    }
    fn update(&mut self, action: u8, _: &mut Context<u8>) {
        if action == 1 {
            self.renames += 1;
        }
    }
}

fn center(ui: &Session<Header>, key: &str) -> (f64, f64) {
    let bounds = ui.node(key).expect("laid out").bounds;
    (bounds.x + bounds.width / 2., bounds.y + bounds.height / 2.)
}

#[test]
fn a_revealed_button_shows_on_hover_across_its_area_or_on_focus() {
    let mut ui = Session::new(Header::default(), 400., 200.);
    assert!(!ui.revealed("rename"));
    assert!(ui.revealed("details"), "other controls always show");
    assert_eq!(ui.reveals().collect::<Vec<_>>(), [("rename", false)]);
    assert!(ui.hover_at(Some(center(&ui, "title"))));
    assert!(ui.revealed("rename"));
    assert!(!ui.hover_at(Some(center(&ui, "details"))), "still inside");
    assert!(ui.revealed("rename"));
    assert!(ui.hover_at(Some(center(&ui, "body"))));
    assert!(!ui.revealed("rename"));
    assert!(!ui.hover_at(None));
    ui.set_focus(Some("rename"));
    assert!(ui.revealed("rename"), "keyboard focus shows it");
    assert!(ui.input("rename", Input::Activate));
    assert_eq!(ui.model().renames, 1);
}

#[test]
fn a_double_click_on_a_label_asks_the_app() {
    let mut ui = Session::new(Header::default(), 400., 200.);
    let (x, y) = center(&ui, "title");
    assert!(ui.double_click_at(x, y));
    assert_eq!(ui.model().renames, 1);
    let (x, y) = center(&ui, "body");
    assert!(!ui.double_click_at(x, y), "the app ignores this label");
    let (x, y) = center(&ui, "details");
    assert!(!ui.double_click_at(x, y), "buttons are not labels");
    assert_eq!(ui.model().renames, 1);
}
