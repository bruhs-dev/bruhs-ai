use super::super::{App, Context, Key, Session};
use crate::{button, column, input, Rgb, View};
use std::path::PathBuf;

const REST: Rgb = Rgb(1, 1, 1);
const OVER: Rgb = Rgb(2, 2, 2);
const INNER: Rgb = Rgb(3, 3, 3);
const INNER_OVER: Rgb = Rgb(4, 4, 4);

#[derive(Default)]
struct Drops {
    dropped: Vec<(Key, Vec<PathBuf>)>,
}

impl App for Drops {
    type Action = (Key, Vec<PathBuf>);
    fn view(&self) -> View<Self::Action> {
        column([
            column([column([input("draft", "Draft", "", |_| ("", Vec::new()))])
                .background(INNER)
                .drop_background(INNER_OVER)
                .height(40)])
            .background(REST)
            .accept_files("composer", OVER)
            .height(60),
            button("outside", "Outside", ("", Vec::new())),
        ])
    }
    fn drop_files(&self, zone: Key, paths: Vec<PathBuf>) -> Option<Self::Action> {
        Some((zone, paths))
    }
    fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
        self.dropped.push(action);
    }
}

fn colors(ui: &Session<Drops>) -> Vec<Rgb> {
    ui.backgrounds().iter().map(|fill| fill.color).collect()
}

#[test]
fn files_dragged_over_a_zone_highlight_it_and_drop_into_it() {
    let mut ui = Session::new(Drops::default(), 300., 200.);
    assert_eq!(colors(&ui), [REST, INNER]);
    assert_eq!(ui.drop_zone_at(10., 10.), Some("composer"));
    assert_eq!(ui.drop_zone_at(10., 150.), None);
    assert!(ui.in_drop_zone("draft") && !ui.in_drop_zone("outside"));
    assert!(ui.drag_files(Some((10., 10.))));
    assert_eq!(colors(&ui), [OVER, INNER_OVER]);
    assert!(
        !ui.drag_files(Some((12., 12.))),
        "moving inside repaints nothing"
    );
    assert!(ui.drag_files(Some((10., 150.))));
    assert_eq!(colors(&ui), [REST, INNER]);
    assert!(ui.drag_files(Some((10., 10.))));
    let path = PathBuf::from("/tmp/notes.txt");
    assert!(ui.drop_files(10., 10., vec![path.clone()]));
    assert_eq!(colors(&ui), [REST, INNER], "a drop clears the highlight");
    assert_eq!(ui.model().dropped, [("composer", vec![path.clone()])]);
    assert!(!ui.drop_files(10., 150., vec![path]), "outside every zone");
    assert!(!ui.drop_files(10., 10., Vec::new()), "nothing to drop");
    assert_eq!(ui.model().dropped.len(), 1);
}

#[test]
fn a_drag_leaving_the_window_clears_the_highlight() {
    let mut ui = Session::new(Drops::default(), 300., 200.);
    ui.drag_files(Some((10., 10.)));
    assert!(ui.drag_files(None));
    assert_eq!(colors(&ui), [REST, INNER]);
}
