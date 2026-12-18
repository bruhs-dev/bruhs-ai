use super::{switch, SWITCH_HEIGHT_PX, SWITCH_WIDTH_PX};
use crate::press::Interactivity;
use ::core::prelude::v1::test;
use gpui::{div, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window};

struct Two;

impl Render for Two {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(switch("on", "On", true, Interactivity::Enabled))
            .child(switch("off", "Off", false, Interactivity::Disabled))
    }
}

#[gpui::test]
fn a_switch_has_the_webs_size_on_and_off(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Two);
    cx.run_until_parked();
    for id in ["on", "off"] {
        let bounds = cx.debug_bounds(id).expect(id);
        assert_eq!(bounds.size.width, gpui::px(SWITCH_WIDTH_PX), "{id}");
        assert_eq!(bounds.size.height, gpui::px(SWITCH_HEIGHT_PX), "{id}");
    }
}
