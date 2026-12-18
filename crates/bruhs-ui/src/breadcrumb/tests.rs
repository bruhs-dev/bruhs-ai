use super::*;
use gpui::{Context, TestAppContext};

struct BreadcrumbHarness {
    back_clicks: usize,
}

impl gpui::Render for BreadcrumbHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        Breadcrumb::new(
            "test-breadcrumb",
            vec![
                BreadcrumbItem::root("Settings"),
                BreadcrumbItem::action(
                    "crumb-back-about",
                    "About",
                    "Back to About",
                    Rc::new(move |_, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.back_clicks += 1;
                            cx.notify();
                        });
                    }),
                ),
                BreadcrumbItem::current_with_selector("Open source licenses", "test-crumb-current"),
            ],
        )
    }
}

#[gpui::test]
fn breadcrumb_activates_action_and_lays_out_current_segment(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| BreadcrumbHarness { back_clicks: 0 });
    cx.run_until_parked();

    let action = cx.debug_bounds("crumb-back-about").expect("action crumb");
    let current = cx
        .debug_bounds("test-crumb-current")
        .expect("current crumb");
    assert!(current.left() > action.right());

    cx.simulate_click(action.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.back_clicks), 1);
}
