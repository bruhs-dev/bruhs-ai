use super::*;
use crate::Font;

const FACE: Font = Font::Embedded(b"face");
const BODY_INK: Rgb = Rgb(1, 1, 1);
const HEADING_INK: Rgb = Rgb(2, 2, 2);

fn body() -> TextStyle {
    TextStyle {
        font: Font::Monospace,
        size: 13,
        foreground: Some(BODY_INK),
        ..Default::default()
    }
}

fn styles(rows: &Rows) -> Vec<TextStyle> {
    rows.items()
        .iter()
        .map(|item| title_style(rows, item, body(), Some(HEADING_INK)))
        .collect()
}

fn list() -> Rows {
    Rows::new([
        Item::new(1, "Read").trailing("now"),
        Item::new(2, "Unread").emphasized(true),
    ])
    .expect("rows")
}

#[test]
fn a_list_draws_its_titles_in_the_face_it_asks_for() {
    for (style, ink) in styles(&list().with_title_font(FACE))
        .into_iter()
        .zip([BODY_INK, HEADING_INK])
    {
        assert!(style.font == FACE, "a title kept the body face");
        assert_eq!((style.size, style.foreground), (13, Some(ink)));
    }
}

#[test]
fn other_lists_keep_the_body_face_for_their_titles() {
    let [read, unread] = styles(&list())[..] else {
        panic!("two titles")
    };
    assert!(read == body());
    assert!(
        unread
            == TextStyle {
                foreground: Some(HEADING_INK),
                ..body()
            }
    );
}

#[test]
fn a_new_title_face_redraws_every_visible_row() {
    let rows = list();
    let next = rows.clone().with_title_font(FACE);
    assert!(rows.same_snapshot(&rows.clone()) && !rows.same_snapshot(&next));
    assert!(!restyles_every_row(&rows, &rows.clone()));
    assert!(
        restyles_every_row(&rows, &next),
        "visible titles keep the old face"
    );
}
