use super::*;

#[test]
fn mac_search_passage_only_washes_a_block_containing_a_real_match() {
    let mut style = ControlStyle {
        search_match: Some(3..5),
        ..Default::default()
    };
    assert!(locate(0, &style, 30, Some(5..7)).is_none());
    let passage = crate::SearchOutline {
        range: 2..28,
        ink: Rgb(210, 210, 210),
        after: 0,
    };
    style.search_passage = Some(passage.clone());
    assert!(locate(0, &style, 30, None).is_none());
    assert!(locate(0, &style, 27, Some(5..7)).is_none());
    assert!(locate(0, &style, 30, Some(1..4)).is_none());
    assert!(locate(0, &style, 30, Some(27..29)).is_none());
    let item = locate(0, &style, 30, Some(5..7)).unwrap();
    assert!(item.kind == Kind::Passage);
    assert_eq!((item.first, item.last), (2, 27));
    style.search_outline = Some(passage);
    assert!(locate(0, &style, 30, Some(5..7)).unwrap().kind == Kind::Frame);
    style.search_outline = None;
    style.search_passage = None;
    style.search_line = Some(Rgb(200, 190, 185));
    let line = locate(0, &style, 30, Some(5..7)).unwrap();
    assert!(line.kind == Kind::Line);
    assert_eq!((line.first, line.last), (5, 6));
}
