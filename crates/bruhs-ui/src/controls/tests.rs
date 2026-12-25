use super::*;
use peel::{App, Context, Control, Font, Session, Theme};

struct Caps(&'static str, bool);

impl Caps {
    fn controls() -> Controls {
        let text = TextStyle::default();
        let ink = Rgb(0, 0, 0);
        Controls {
            prose: Prose {
                palette: tokens::BRUHS_LIGHT,
                body: text,
                heading: Font::Bold,
                strong: Font::Bold,
                emphasis: Font::System,
                strong_emphasis: Font::Bold,
                code: Font::Monospace,
                layout: None,
            },
            theme: Theme {
                dark: false,
                window: ink,
                surface: ink,
                body: text,
                secondary: text,
                selection: ink,
                checks: None,
                heading: text,
            },
            small: text,
        }
    }
}

impl App for Caps {
    type Action = ();
    fn view(&self) -> View<()> {
        let controls = Self::controls();
        let Self(name, large) = *self;
        column([if large {
            controls.keycap("cap", name)
        } else {
            controls.kbd("cap", name)
        }])
    }
    fn update(&mut self, (): (), _: &mut Context<()>) {}
}

#[test]
fn a_key_cap_centers_the_line_of_its_text() {
    for (name, large, height) in [
        ("B", true, 24.),
        ("⌘", true, 24.),
        ("Esc", true, 24.),
        ("/", false, 18.),
    ] {
        let caps = Session::new(Caps(name, large), 200., 100.);
        let node = caps
            .nodes()
            .iter()
            .find(|node| matches!(&node.control, Control::Label { text, .. } if text == name))
            .expect("the cap's text");
        let middle = node.bounds.y + node.bounds.height / 2.;
        assert!(
            (middle - height / 2.).abs() < 0.01,
            "{name} is centered at {middle} in a cap {height} points tall"
        );
        let Control::Label {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("{name} has no style")
        };
        assert_eq!(style.line_height, Some(node.bounds.height));
    }
}
