use super::*;

fn widths(view: View<()>, width: f64) -> Vec<(Key, f64)> {
    let mut placed = Vec::new();
    view.place(
        Rect {
            x: 0.,
            y: 0.,
            width,
            height: 20.,
        },
        &mut Vec::new(),
        None,
        Placement::default(),
        &mut Vec::new(),
        &mut |key, _, bounds, _| placed.push((key, bounds.width)),
    );
    placed
}

fn titled(chip: View<()>) -> View<()> {
    row([label("title", "Title").width(300), chip, spacer()]).gap(0)
}

#[test]
fn an_overflowing_row_shrinks_only_the_children_that_may_shrink() {
    let kept = titled(label("chip", "Chip").width(60).no_shrink());
    assert_eq!(widths(kept, 200.), [("title", 140.), ("chip", 60.)]);
    let shared = titled(label("chip", "Chip").width(60));
    assert_eq!(widths(shared, 180.), [("title", 150.), ("chip", 30.)]);
}

#[test]
fn a_row_with_room_keeps_every_size_and_kept_children_shrink_last() {
    let roomy = titled(label("chip", "Chip").width(60).no_shrink());
    assert_eq!(widths(roomy, 400.), [("title", 300.), ("chip", 60.)]);
    let tight = titled(label("chip", "Chip").width(60).no_shrink());
    assert_eq!(widths(tight, 30.), [("title", 25.), ("chip", 5.)]);
}

#[test]
fn level_bars_stay_within_one_named_hit_area_when_scaled() {
    let bars = crate::LevelBars {
        count: 4,
        filled: 2,
        active: crate::Rgb(240, 230, 220),
        inactive: crate::Rgb(53, 48, 46),
        width: 2,
        gap: 1,
        first_height: 3,
        rise: 2,
        radius: 1,
    };
    for (width, height) in [(32., 32.), (5.5, 32.), (32., 4.5)] {
        let control = button("signal", "", ()).control_style(ControlStyle {
            level_bars: Some(bars),
            accessibility_label: Some("Signal, two of four".into()),
            ..Default::default()
        });
        let area = Rect {
            x: 10.,
            y: 30.,
            width,
            height,
        };
        let mut fills = Vec::new();
        let mut hits = 0;
        control.place(
            area,
            &mut fills,
            None,
            Placement::default(),
            &mut Vec::new(),
            &mut |_, control, rect, _| {
                assert_eq!(control.hit_label(), Some("Signal, two of four"));
                assert_eq!(area, rect);
                hits += 1;
            },
        );
        assert_eq!(hits, 1);
        assert_eq!(fills.len(), 4);
        for (i, fill) in fills.iter().enumerate() {
            let b = fill.bounds;
            assert!(b.x >= area.x && b.x + b.width <= area.x + area.width);
            assert!(b.y >= area.y && b.y + b.height <= area.y + area.height);
            assert_eq!(b.y + b.height, fills[0].bounds.y + fills[0].bounds.height);
            assert_eq!(fill.color, if i < 2 { bars.active } else { bars.inactive });
        }
    }
}
