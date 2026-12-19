use super::*;
use ::core::prelude::v1::test;

#[test]
fn regional_date_layout_keeps_field_order_and_literals() {
    for (pattern, order, literals) in [
        ("M/d/y,", [Month, Day, Year], ["", "/", "/", ","]),
        ("%d.%m.%Y", [Day, Month, Year], ["", ".", ".", ""]),
        ("y年M月d日", [Year, Month, Day], ["", "年", "月", "日"]),
        (
            "dd 'de' MM 'de' yyyy",
            [Day, Month, Year],
            ["", " de ", " de ", ""],
        ),
        ("%F", [Year, Month, Day], ["", "-", "-", ""]),
    ] {
        let layout = DateLayout::from_pattern(pattern).unwrap();
        assert_eq!(layout.order, order);
        assert_eq!(layout.literals, literals);
    }
    assert!(DateLayout::from_pattern("").is_none());
}
