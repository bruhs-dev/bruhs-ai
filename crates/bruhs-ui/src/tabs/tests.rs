use super::{tab_list, tab_panel, tab_trigger, TabItem, TabStyle, Tabs};
use ::core::prelude::v1::test;
use gpui::{
    actions, div, Context, FocusHandle, InteractiveElement, IntoElement, KeyBinding, ParentElement,
    Render, Styled, TestAppContext, Window,
};

actions!(tabs_test, [FocusNext]);

struct Sample;

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                tab_list("pills", "Sources", TabStyle::Line)
                    .child(
                        tab_trigger("p1", "First", true, TabStyle::Line)
                            .debug_selector(|| "tab-p1".to_owned())
                            .child("First"),
                    )
                    .child(
                        tab_trigger("p2", "Second", false, TabStyle::Line)
                            .debug_selector(|| "tab-p2".to_owned())
                            .child("Second"),
                    ),
            )
            .child(
                tab_list("segs", "Modes", TabStyle::Segmented).child(
                    tab_trigger("s1", "One", true, TabStyle::Segmented)
                        .debug_selector(|| "tab-s1".to_owned())
                        .child("One"),
                ),
            )
    }
}

struct KeyboardTabs {
    selected: usize,
    root_focus: FocusHandle,
    after_focus: FocusHandle,
}

impl Render for KeyboardTabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let labels = ["First", "Second", "Third"];
        div()
            .size_full()
            .track_focus(&self.root_focus)
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .child(
                Tabs::new("kb-tabs", "Choices", TabStyle::Segmented, self.selected)
                    .items(labels.into_iter().enumerate().map(|(i, label)| {
                        TabItem::new(("kb-tab", i), label)
                            .debug_selector(format!("kb-tab-{i}"))
                            .child(label)
                    }))
                    .on_select(move |index, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.selected = index;
                            cx.notify();
                        });
                    }),
            )
            .child(
                tab_panel("kb-panel", labels[self.selected]).child(
                    div()
                        .id("after-tabs")
                        .track_focus(&self.after_focus)
                        .tab_index(0)
                        .child("Panel control"),
                ),
            )
    }
}

#[gpui::test]
fn tabs_render_both_styles(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Sample);
    cx.run_until_parked();
    for selector in ["tab-p1", "tab-p2", "tab-s1"] {
        let bounds = cx.debug_bounds(selector).expect(selector);
        assert!(bounds.size.width > gpui::px(0.0), "{selector}");
        assert!(bounds.size.height > gpui::px(0.0), "{selector}");
    }
}

#[gpui::test]
fn tabs_support_roving_focus_and_arrow_navigation(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        cx.bind_keys([KeyBinding::new("tab", FocusNext, None)]);
    });
    let (view, cx) = cx.add_window_view(|_, cx| KeyboardTabs {
        selected: 0,
        root_focus: cx.focus_handle(),
        after_focus: cx.focus_handle().tab_index(0).tab_stop(true),
    });
    cx.update(|window, cx| {
        let root = view.read(cx).root_focus.clone();
        root.focus(window, cx);
    });
    cx.run_until_parked();

    // Tab enters the tablist on the active tab (single tab stop).
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 0);

    // Right/Left/End/Home move selection and wrap across tabs.
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 1);

    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 2);

    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 0);

    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 2);

    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.selected), 0);

    // Tab leaves the entire tablist straight to the panel control instead of
    // stopping on every unselected tab.
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert!(
            view.read(cx).after_focus.is_focused(window),
            "Tab should leave the tablist directly to the panel control"
        );
    });
}

struct Inline;

impl Render for Inline {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().w(gpui::px(600.0)).flex().items_start().child(
            Tabs::new("inline", "View", TabStyle::Segmented, 0)
                .radio()
                .item(
                    TabItem::new("short", "List")
                        .debug_selector("inline-short")
                        .child("List"),
                )
                .item(
                    TabItem::new("long", "Board view")
                        .debug_selector("inline-long")
                        .child("Board view"),
                ),
        )
    }
}

#[gpui::test]
fn segmented_items_take_their_words_width_in_a_32px_track(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| Inline);
    cx.run_until_parked();
    let short = cx.debug_bounds("inline-short").expect("short");
    let long = cx.debug_bounds("inline-long").expect("long");
    assert_eq!(short.size.height, gpui::px(crate::theme::CONTROL_XS_PX));
    assert!(long.size.width > short.size.width);
    // 1px ring and 3px inset above and below.
    assert_eq!(short.origin.y, gpui::px(4.0));
    assert!(long.origin.x + long.size.width < gpui::px(300.0));
}
