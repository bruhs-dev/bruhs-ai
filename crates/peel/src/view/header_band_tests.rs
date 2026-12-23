use super::*;

type Placed = Vec<(Key, Rect, Option<Key>)>;

fn placed(scrolls: bool) -> (Placed, Vec<Background>, Rows) {
    let rows = Rows::new([crate::Item::new(1, "Row")])
        .expect("one row")
        .with_variable_cells(20, |_| 20, |item, _| label("cell", item.label.as_ref()));
    let header = row([label("search", "Search").height(30)]).background(crate::Rgb(1, 2, 3));
    let view: View<()> = list_box("list", "List", rows, |_| ()).header_band(header, 30, scrolls);
    let mut placed = Vec::new();
    let mut backgrounds = Vec::new();
    let mut list = None;
    view.place(
        Rect {
            x: 10.,
            y: 20.,
            width: 200.,
            height: 100.,
        },
        &mut backgrounds,
        None,
        Placement::default(),
        &mut Vec::new(),
        &mut |key, control, bounds, parent| {
            if let Control::List { rows, .. } = control {
                list = Some(rows);
            }
            placed.push((key, bounds, parent.header_of));
        },
    );
    (placed, backgrounds, list.expect("list placed"))
}

#[test]
fn a_fixed_header_band_sits_above_the_rows_and_a_scrolling_one_inside_them() {
    let band = Rect {
        x: 10.,
        y: 20.,
        width: 200.,
        height: 30.,
    };
    let (fixed, fills, rows) = placed(false);
    assert_eq!(
        fixed.iter().map(|(key, _, _)| *key).collect::<Vec<_>>(),
        ["search", "list"],
        "the header precedes the list"
    );
    assert_eq!(fixed[0], ("search", band, None));
    assert_eq!(
        fixed[1],
        (
            "list",
            Rect {
                y: 50.,
                height: 70.,
                ..band
            },
            None
        ),
        "rows start below the band"
    );
    assert_eq!(rows.header_height_at(0), 0);
    assert_eq!((fills[0].bounds, fills[0].header_of), (band, None));
    let (scrolling, fills, rows) = placed(true);
    assert_eq!(scrolling[0], ("search", band, Some("list")));
    assert_eq!(
        scrolling[1],
        (
            "list",
            Rect {
                height: 100.,
                ..band
            },
            None
        )
    );
    assert_eq!(
        rows.header_height_at(0),
        30,
        "the first row reserves the band"
    );
    assert_eq!(fills[0].header_of, Some("list"), "the list paints the fill");
}

#[test]
fn document_footer_keeps_status_out_of_selectable_text_and_reserves_space_on_fixed_hosts() {
    let outer = Rect {
        x: 10.,
        y: 20.,
        width: 200.,
        height: 100.,
    };
    for scrolls in [true, false] {
        let mut buffer = crate::TextBuffer::default();
        buffer.push("Hello");
        let footer = row([label("status", "Working").height(30)]).background(crate::Rgb(1, 2, 3));
        let view: View<()> =
            document("reply", "Reply", buffer.snapshot()).footer_band(footer, 30, scrolls);
        let mut placed = Vec::new();
        let mut fills = Vec::new();
        view.place(
            outer,
            &mut fills,
            None,
            Placement::default(),
            &mut Vec::new(),
            &mut |key, control, bounds, parent| {
                if let Control::Document {
                    text,
                    footer_height,
                    ..
                } = control
                {
                    assert_eq!(text.text(), "Hello");
                    assert_eq!(footer_height, if scrolls { 30 } else { 0 });
                }
                placed.push((key, bounds, parent.header_of));
            },
        );
        let band = Rect {
            y: if scrolls { 20. } else { 90. },
            height: 30.,
            ..outer
        };
        let doc = Rect {
            height: if scrolls { 100. } else { 70. },
            ..outer
        };
        let parent = scrolls.then_some("reply");
        assert_eq!(placed, [("reply", doc, None), ("status", band, parent)]);
        assert_eq!((fills[0].bounds, fills[0].header_of), (band, parent));
    }
}

#[test]
fn document_header_scrolls_before_the_text_or_reserves_a_fixed_band() {
    for scrolls in [true, false] {
        let outer = Rect {
            x: 11.,
            y: 40.,
            width: 368.,
            height: 260.,
        };
        let mut buffer = crate::TextBuffer::default();
        buffer.push("One reply 🍊");
        let header =
            row([button("load", "Earlier", ()).height(44)]).background(crate::Rgb(1, 2, 3));
        let view =
            document("history", "Messages", buffer.snapshot()).header_band(header, 44, scrolls);
        let mut nodes = Vec::new();
        let mut fills = Vec::new();
        view.place(
            outer,
            &mut fills,
            None,
            Placement::default(),
            &mut Vec::new(),
            &mut |key, control, bounds, parent| {
                if let Control::Document { text, .. } = control {
                    assert_eq!(text.text(), "One reply 🍊");
                }
                nodes.push((key, bounds, parent.header_of));
            },
        );
        let owner = scrolls.then_some("history");
        assert_eq!(
            nodes[0],
            (
                "load",
                Rect {
                    height: 44.,
                    ..outer
                },
                owner
            )
        );
        assert_eq!((fills[0].bounds, fills[0].header_of), (nodes[0].1, owner));
        let viewport = if scrolls {
            outer
        } else {
            Rect {
                y: 84.,
                height: 216.,
                ..outer
            }
        };
        assert_eq!(nodes[1], ("history", viewport, None));
    }
}

#[test]
fn overlay_layout_retains_the_underlying_frame_and_places_the_foreground_last() {
    let list = list_box("messages", "Messages", Rows::default(), |_| ());
    let marker = column([
        row([spacer(), button("marker", "New", ()).width(40), spacer()]).height(24),
        spacer(),
    ]);
    let mut nodes = Vec::new();
    let bounds = Rect {
        x: 12.,
        y: 8.,
        width: 240.,
        height: 90.,
    };
    overlay(list, marker).place(
        bounds,
        &mut Vec::new(),
        None,
        Placement::default(),
        &mut Vec::new(),
        &mut |key, _, rect, _| nodes.push((key, rect)),
    );
    assert_eq!(
        nodes,
        [
            ("messages", bounds),
            (
                "marker",
                Rect {
                    x: 112.,
                    y: 8.,
                    width: 40.,
                    height: 24.
                }
            )
        ]
    );
}
