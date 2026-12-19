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
