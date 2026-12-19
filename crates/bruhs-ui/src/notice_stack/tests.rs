use super::*;
use gpui::{Context, TestAppContext};

struct NoticeHarness {
    visible: bool,
    actions: usize,
}

impl gpui::Render for NoticeHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let act = cx.entity().downgrade();
        let dis = cx.entity().downgrade();
        div().relative().size_full().when(self.visible, |el| {
            el.child(NoticeStack::new(
                "test-notice-rail",
                vec![
                    NoticeCard::new("test-notice", BannerTone::Warning, "Connection interrupted")
                        .action(NoticeAction::new(
                            "test-notice-action",
                            "Retry",
                            Rc::new(move |_, cx| {
                                let _ = act.update(cx, |this, cx| {
                                    this.actions += 1;
                                    cx.notify();
                                });
                            }),
                        ))
                        .on_dismiss(Rc::new(move |_, cx| {
                            let _ = dis.update(cx, |this, cx| {
                                this.visible = false;
                                cx.notify();
                            });
                        })),
                ],
            ))
        })
    }
}

#[gpui::test]
fn notice_stack_handles_action_and_dismiss(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, _| NoticeHarness {
        visible: true,
        actions: 0,
    });
    cx.run_until_parked();

    let action = cx
        .debug_bounds("test-notice-action")
        .expect("action button");
    cx.simulate_click(action.center(), gpui::Modifiers::default());
    assert_eq!(view.read_with(cx, |h, _| h.actions), 1);

    let dismiss = cx
        .debug_bounds("test-notice-dismiss")
        .expect("dismiss button");
    cx.simulate_click(dismiss.center(), gpui::Modifiers::default());
    assert!(!view.read_with(cx, |h, _| h.visible));
}
