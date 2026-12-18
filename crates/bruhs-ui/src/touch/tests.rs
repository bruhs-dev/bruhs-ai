use super::*;
use ::core::prelude::v1::test;
use gpui::TestAppContext;
struct Sample;

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let action = |name: &'static str| {
            icon_button(name, name, icons::PLUS, WebButtonVariant::Ghost, true)
                .debug_selector(move || name.to_owned())
        };
        let model = model_button(
            "model",
            "Choose a model".into(),
            "A very long model name with a context window",
            icons::BOT,
            true,
        )
        .debug_selector(|| "model".to_owned());
        div()
            .w(px(288.))
            .flex()
            .flex_col()
            .child(
                compact_composer(
                    div()
                        .h(px(theme::TOUCH_TARGET_PT))
                        .debug_selector(|| "prompt".to_owned()),
                    action("compact-attach"),
                    action("compact-model"),
                    action("compact-dictate"),
                )
                .debug_selector(|| "compact".to_owned()),
            )
            .child(composer_surface(
                true,
                div().h(px(theme::TOUCH_TARGET_PT)),
                action("attach"),
                model,
                Some(action("options")),
                action("dictate"),
                action("send"),
            ))
            .child(
                choice_row(
                    "choice",
                    "Long model name",
                    "Provider",
                    Some(icons::BOT),
                    true,
                )
                .debug_selector(|| "choice".to_owned()),
            )
    }
}

#[gpui::test]
fn mobile_composer_keeps_all_targets_on_one_row_at_compact_width(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, _| Sample);
    for zoom in [1., 1.5, 2.] {
        view.update(cx, |_, cx| {
            crate::zoom::set_zoom(zoom, cx);
            cx.notify();
        });
        cx.run_until_parked();
        let compact = cx.debug_bounds("compact").unwrap();
        assert!(compact.size.height <= px(56.), "{zoom} {compact:?}");
        let mut right = compact.left();
        for id in [
            "compact-attach",
            "prompt",
            "compact-model",
            "compact-dictate",
        ] {
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(
                bounds.size.width >= px(theme::TOUCH_TARGET_PT)
                    && bounds.size.height >= px(theme::TOUCH_TARGET_PT)
                    && bounds.left() >= right
                    && bounds.right() <= compact.right()
                    && bounds.top() >= compact.top()
                    && bounds.bottom() <= compact.bottom(),
                "{zoom} {id} {bounds:?}"
            );
            right = bounds.right();
        }
        assert!(cx.debug_bounds("prompt").unwrap().size.width >= px(135.));
        let mut right = px(0.);
        let attach = cx.debug_bounds("attach").unwrap();
        for id in ["attach", "model", "options", "dictate", "send"] {
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(
                bounds.size.width >= px(theme::TOUCH_TARGET_PT)
                    && bounds.size.height >= px(theme::TOUCH_TARGET_PT),
                "{zoom} {id} {bounds:?}"
            );
            assert!(
                bounds.left() >= right && bounds.right() <= px(288.),
                "{zoom} {id} {bounds:?}"
            );
            assert!(bounds.top() < attach.bottom() && bounds.bottom() > attach.top());
            right = bounds.right();
        }
        assert!(cx.debug_bounds("choice").unwrap().size.height >= px(theme::TOUCH_TARGET_PT));
    }
}
