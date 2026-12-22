use super::*;
use bruhs_ui::{
    calendar as cal,
    tokens::{ThemeFamily, ThemeMode},
};

pub(super) fn light() -> bool {
    std::env::var_os("PEEL_TASK_DATES_LIGHT").is_some()
}

pub(super) fn now() -> bruhs_models::EpochMs {
    let day = cal::Date::new(2026, 12, if light() { 20 } else { 21 }).expect("fixture date");
    bruhs_models::EpochMs::new(cal::instant_from_wall_clock(
        cal::at_hour(day, 12),
        cal::local_offset_minutes_east,
    ))
    .expect("local fixture noon")
}

fn check(table: &NSTableView, row: isize, iso: &str, expected: &str, ink: u32) {
    let name = row_name(table, row);
    assert!(name.contains(iso), "{name} should include {iso}");
    let cell = table
        .viewAtColumn_row_makeIfNecessary(0, row, true)
        .expect("task cell");
    let labels = cell.subviews().to_vec();
    if let Some(button) = labels
        .iter()
        .find_map(|view| view.downcast_ref::<objc2_app_kit::NSButton>())
    {
        assert!(button
            .accessibilityLabel()
            .expect("task check")
            .to_string()
            .contains(iso));
    }
    let field = labels
        .iter()
        .filter_map(|view| view.downcast_ref::<NSTextField>())
        .find(|field| field.stringValue().to_string() == expected)
        .unwrap_or_else(|| panic!("Expected {expected} in {name}"));
    assert!(!field.isHidden());
    assert!(field.frame().size.width >= field.intrinsicContentSize().width - 1.);
    let peel::Rgb(r, g, b) = peel::Rgb::from_hex(ink);
    super::super::fields::check_color(&field.textColor().expect("date ink"), [r, g, b], expected);
    println!("Relative date {expected}, color #{ink:06x}, accessible {iso}");
}

pub(super) fn dates(window: &NSWindow, board: bool) {
    let list = |key| {
        control(window, key)
            .downcast::<NSTableView>()
            .expect("tasks")
    };
    let palette = ThemeFamily::Bruhs.palette(if light() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    });
    let (expected, ink) = if light() {
        ("tomorrow", palette.text[4])
    } else {
        ("today", palette.accent[3])
    };
    let overdue = if light() { 0xa03138 } else { 0xf06b65 };
    if board {
        check(&list("board-todo"), 0, "2026-12-21", expected, ink);
        check(&list("board-done"), 0, "2026-12-18", "Dec 18", overdue);
    } else {
        let table = list("task-list");
        check(&table, 0, "2026-12-18", "Dec 18", overdue);
        check(&table, 3, "2026-12-21", expected, ink);
    }
}
