use super::*;
use gpui::{Context, TestAppContext};

#[test]
fn calendar_math_matches_gregorian_rules() {
    assert_eq!(first_weekday(1970, 1), 4); // Thursday
    assert_eq!(first_weekday(2024, 2), 4); // Thursday (leap year)
    assert_eq!(first_weekday(2026, 11), 0); // Sunday
    assert_eq!(step_month(2026, 1, -1), (2025, 12));
    assert_eq!(step_month(2026, 12, 1), (2027, 1));
    assert_eq!(parse_iso_date("2026-11-27"), Some((2026, 11, 27)));
    assert_eq!(
        parse_iso_datetime("2026-11-27T09:30:00"),
        Some((2026, 11, 27, 9, 30))
    );
    assert_eq!(trigger_label(false, ""), "Select date");
    assert_eq!(trigger_label(true, "2026-11-27T09:30"), "2026-11-27 09:30");
}

struct GridHarness {
    year: i32,
    month: u32,
    selected: Option<(i32, u32, u32)>,
}

impl gpui::Render for GridHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let step_entity = cx.entity().downgrade();
        let pick_entity = cx.entity().downgrade();
        div().w(px(256.0)).child(MonthGrid::new(
            self.year,
            self.month,
            self.selected,
            Rc::new(move |delta, _, cx| {
                let _ = step_entity.update(cx, |this, cx| {
                    let (y, m) = step_month(this.year, this.month, delta);
                    this.year = y;
                    this.month = m;
                    cx.notify();
                });
            }),
            Rc::new(move |date, _, cx| {
                let _ = pick_entity.update(cx, |this, cx| {
                    this.selected = Some(date);
                    cx.notify();
                });
            }),
        ))
    }
}

#[gpui::test]
fn month_grid_navigates_months_and_picks_days(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| GridHarness {
        year: 2026,
        month: 11,
        selected: None,
    });
    cx.run_until_parked();

    let next = cx.debug_bounds("date-picker-next").expect("next button");
    cx.simulate_click(next.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| (h.year, h.month)), (2026, 12));

    let day = cx
        .debug_bounds("date-picker-day-2026-12-15")
        .expect("dec 15 cell");
    cx.simulate_click(day.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.selected), Some((2026, 12, 15)));
}
