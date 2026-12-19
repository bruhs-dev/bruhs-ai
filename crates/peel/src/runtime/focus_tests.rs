use super::super::{App, Context, Session};
use crate::{button, column, input, row, Rgb, View};

const REST: Rgb = Rgb(1, 1, 1);
const RING: Rgb = Rgb(2, 2, 2);
const INNER_REST: Rgb = Rgb(3, 3, 3);
const INNER_RING: Rgb = Rgb(4, 4, 4);

struct Form;

impl App for Form {
    type Action = ();
    fn view(&self) -> View<()> {
        column([
            column([
                input("name", "Name", "", |_| ()),
                row([button("save", "Save", ())])
                    .background(INNER_REST)
                    .focus_background(INNER_RING),
            ])
            .background(REST)
            .focus_background(RING),
            button("outside", "Outside", ()),
        ])
    }
    fn update(&mut self, (): (), _: &mut Context<()>) {}
}

fn colors(ui: &Session<Form>) -> Vec<Rgb> {
    ui.backgrounds().iter().map(|fill| fill.color).collect()
}

#[test]
fn a_container_rings_while_any_control_inside_it_holds_focus() {
    let mut ui = Session::new(Form, 300., 200.);
    assert_eq!(colors(&ui), [REST, INNER_REST]);
    assert!(ui.set_focus(Some("name")));
    assert_eq!(colors(&ui), [RING, INNER_REST]);
    assert!(ui.holds_focus(0) && !ui.holds_focus(1));
    assert!(ui.set_focus(Some("save")));
    assert_eq!(colors(&ui), [RING, INNER_RING], "nested groups both ring");
    assert!(
        !ui.set_focus(Some("save")),
        "an unchanged focus repaints nothing"
    );
    assert!(ui.set_focus(Some("outside")));
    assert_eq!(colors(&ui), [REST, INNER_REST]);
    assert!(ui.set_focus(Some("name")));
    ui.resize(320., 200.);
    assert_eq!(
        colors(&ui),
        [RING, INNER_REST],
        "a new layout keeps the ring"
    );
    assert!(ui.set_focus(None));
    assert_eq!(ui.focused(), None);
    assert_eq!(colors(&ui), [REST, INNER_REST]);
}

struct Composer;

impl App for Composer {
    type Action = ();
    fn view(&self) -> View<()> {
        column([
            column([
                input("draft", "Message", "", |_| ()),
                button("send", "Send", ()),
            ])
            .background(REST)
            .focus_background_for("draft", RING),
            button("outside", "Outside", ()),
        ])
    }
    fn update(&mut self, (): (), _: &mut Context<()>) {}
}

#[test]
fn a_container_can_ring_for_one_control_inside_it() {
    let mut ui = Session::new(Composer, 300., 200.);
    let color = |ui: &Session<Composer>| ui.backgrounds()[0].color;
    assert!(ui.set_focus(Some("draft")));
    assert_eq!(color(&ui), RING);
    assert!(ui.set_focus(Some("send")));
    assert_eq!(color(&ui), REST, "another control inside stays at rest");
    assert!(!ui.set_focus(Some("outside")));
    assert!(ui.set_focus(Some("draft")));
    ui.resize(320., 200.);
    assert_eq!(color(&ui), RING, "a new layout keeps the ring");
    assert!(ui.set_focus(None));
    assert_eq!(color(&ui), REST);
}
