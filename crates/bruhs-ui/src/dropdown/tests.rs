use ::core::prelude::v1::test;
// Explicit imports: `super::*` would pull in gpui's `test` macro.
use super::{current_label, dropdown, navigation_index, DropdownGroup, DropdownOption, Listbox};
use crate::actions::CloseOverlays;
use gpui::{
    div, Context, InteractiveElement, IntoElement, KeyBinding, Modifiers, ParentElement, Render,
    Styled, TestAppContext, Window,
};
use std::rc::Rc;

#[test]
fn dropdown_exposes_option_details_separately_from_the_name() {
    use gpui::{accesskit::Node, Element, Role, StatefulInteractiveElement};
    for description in [Some("Ask before edits and commands"), None] {
        let option = DropdownOption {
            value: "default".into(),
            label: "Default".into(),
            description: description.map(str::to_owned),
        };
        let row = super::option_chrome("option".into(), &option).role(Role::ListBoxOption);
        let mut node = Node::new(Role::ListBoxOption);
        row.write_a11y_info(&mut node);
        assert_eq!(node.label(), Some("Default"));
        assert_eq!(node.description(), description);
    }
}

#[test]
fn current_label_finds_across_groups() {
    let groups = vec![
        DropdownGroup {
            label: Some("A".into()),
            mark: None,
            options: vec![DropdownOption {
                value: "a1".into(),
                label: "First".into(),
                description: None,
            }],
        },
        DropdownGroup {
            label: None,
            mark: None,
            options: vec![DropdownOption {
                value: "b1".into(),
                label: "Second".into(),
                description: Some("desc".into()),
            }],
        },
    ];
    assert_eq!(current_label(&groups, "b1").as_deref(), Some("Second"));
    assert_eq!(current_label(&groups, "a1").as_deref(), Some("First"));
    assert_eq!(current_label(&groups, "zz"), None);
}

#[test]
fn option_navigation_wraps_and_handles_empty_and_changed_lists() {
    assert_eq!(navigation_index(0, 3, "up"), Some(2));
    assert_eq!(navigation_index(2, 3, "down"), Some(0));
    assert_eq!(navigation_index(99, 2, "home"), Some(0));
    assert_eq!(navigation_index(0, 2, "end"), Some(1));
    assert_eq!(navigation_index(0, 0, "down"), None);
    assert_eq!(navigation_index(0, 3, "tab"), None);
}

struct DropdownHarness {
    open: bool,
    value: String,
    dismissed: bool,
    long: bool,
}

impl Render for DropdownHarness {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let toggle = cx.entity().downgrade();
        let select = toggle.clone();
        div()
            .size_full()
            .on_action(cx.listener(|this, _: &CloseOverlays, _, _| this.dismissed = true))
            .child(dropdown(
                "test-dropdown",
                "Test dropdown",
                &self.value,
                vec![DropdownGroup {
                    label: Some("Choices".into()),
                    mark: None,
                    options: (if self.long {
                        &[
                            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
                            "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
                        ][..]
                    } else {
                        &["a", "b", "c"][..]
                    })
                    .iter()
                    .copied()
                    .map(|value| DropdownOption {
                        value: value.into(),
                        label: value.into(),
                        description: None,
                    })
                    .collect(),
                }],
                Listbox::open_if(self.open),
                Rc::new(move |_, cx| {
                    let _ = toggle.update(cx, |this, cx| {
                        this.open = !this.open;
                        cx.notify();
                    });
                }),
                Rc::new(move |value, _, cx| {
                    let value = value.to_owned();
                    let _ = select.update(cx, |this, cx| {
                        this.value = value;
                        this.open = false;
                        cx.notify();
                    });
                }),
            ))
    }
}

#[gpui::test]
fn dropdown_keyboard_selection_escape_and_trigger_focus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        cx.bind_keys([KeyBinding::new("escape", CloseOverlays, None)]);
    });
    let (view, cx) = cx.add_window_view(|_, _| DropdownHarness {
        open: false,
        value: "b".into(),
        dismissed: false,
        long: false,
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("test-dropdown").expect("dropdown trigger");
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down end enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.value, "c");
        assert!(!view.open);
    });
    // Space can reopen only if selection returned focus to the trigger.
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.open));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.open);
        assert!(
            !view.dismissed,
            "Escape must close the dropdown before its parent"
        );
    });
    cx.simulate_keystrokes("down home enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.value, "a");
        assert!(!view.open);
    });
}

/// Like web, only the chosen option shows a check, at the right of its
/// label.
#[gpui::test]
fn dropdown_check_sits_at_the_right_of_the_chosen_option(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_view, cx) = cx.add_window_view(|_, _| DropdownHarness {
        open: true,
        value: "b".into(),
        dismissed: false,
        long: false,
    });
    cx.run_until_parked();
    let option = cx
        .debug_bounds("test-dropdown-option-b")
        .expect("chosen option");
    let check = cx
        .debug_bounds("test-dropdown-option-b-check")
        .expect("its check");
    assert!(
        check.left() > option.center().x,
        "the check sits at the right"
    );
    assert_eq!(check.size.width, gpui::px(crate::theme::ICON_XS_PX));
    assert!(cx.debug_bounds("test-dropdown-option-a-check").is_none());
}

#[gpui::test]
fn long_dropdown_keeps_keyboard_focused_option_in_view(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, _| DropdownHarness {
        open: false,
        value: "a".into(),
        dismissed: false,
        long: true,
    });
    cx.run_until_parked();
    let bounds = cx.debug_bounds("test-dropdown").expect("dropdown trigger");
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("down end");
    cx.run_until_parked();
    let list = cx
        .debug_bounds("test-dropdown-list")
        .expect("dropdown list");
    let last = cx
        .debug_bounds("test-dropdown-option-z")
        .expect("last option");
    assert!(last.top() >= list.top(), "focused row above viewport");
    assert!(last.bottom() <= list.bottom(), "focused row below viewport");
}

struct DropdownScrollHarness {
    scroll: gpui::ScrollHandle,
    overflow: bool,
}

impl Render for DropdownScrollHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let values: &[_] = if self.overflow {
            &["standard", "fast", "ultrafast"]
        } else {
            &["standard"]
        };
        let group = DropdownGroup {
            label: None,
            mark: None,
            options: values
                .iter()
                .map(|&value| DropdownOption {
                    value: value.into(),
                    label: value.into(),
                    description: None,
                })
                .collect(),
        };
        let targets = values
            .iter()
            .enumerate()
            .map(|(row, &value)| super::OptionFocus {
                value: value.into(),
                row,
                handle: cx.focus_handle(),
            })
            .collect::<Vec<_>>()
            .into();
        super::render_dropdown_list(
            "scrolling-dropdown",
            "Service Tier".into(),
            "standard",
            None,
            vec![group],
            Rc::new(|_, _, _| {}),
            super::ListNavigation {
                action_menu: false,
                destructive_command: None,
                option_mark: None,
                accessory: None,
                focus: super::ListFocus {
                    targets,
                    scroll: self.scroll.clone(),
                },
                unavailable: None,
                tab_stops: false,
                max_height: gpui::px(55.),
            },
        )
    }
}

#[gpui::test]
fn dropdown_scroll_extent_excludes_the_scrollbar_overlay(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, _| DropdownScrollHarness {
        scroll: gpui::ScrollHandle::new(),
        overflow: false,
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.scroll.max_offset().y, gpui::px(0.))
    });
    view.update(cx, |view, cx| {
        view.overflow = true;
        cx.notify();
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.scroll.max_offset().y > gpui::px(0.))
    });
}

struct TriggerGeometryHarness {
    focus: gpui::FocusHandle,
    marked: bool,
}

impl Render for TriggerGeometryHarness {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(
            super::dropdown_trigger(
                super::TriggerProps {
                    id: "focus-dropdown".into(),
                    aria_label: "Model".into(),
                    label: "Claude Sonnet 4.6".into(),
                    icon: None,
                    mark: self.marked.then(|| {
                        div()
                            .debug_selector(|| "focus-dropdown-mark".to_string())
                            .size(gpui::px(12.0))
                            .flex_none()
                            .into_any_element()
                    }),
                    open: false,
                    compact: false,
                    variant: super::DropdownTriggerVariant::Field,
                    disabled: false,
                },
                &self.focus,
            )
            .w(gpui::px(240.0)),
        )
    }
}

#[gpui::test]
fn native_dropdown_keeps_the_mark_next_to_its_label(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, cx| TriggerGeometryHarness {
        focus: cx.focus_handle(),
        marked: true,
    });
    cx.run_until_parked();
    let mark = cx.debug_bounds("focus-dropdown-mark").unwrap();
    let label = cx.debug_bounds("focus-dropdown-label").unwrap();
    let gap = label.left() - mark.right();
    assert!((gpui::px(6.0)..=gpui::px(10.0)).contains(&gap));
    assert!((label.center().y - mark.center().y).abs() <= gpui::px(1.0));
}

#[gpui::test]
fn native_select_has_aligned_value_and_chevron_insets(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (_, cx) = cx.add_window_view(|_, cx| TriggerGeometryHarness {
        focus: cx.focus_handle(),
        marked: false,
    });
    cx.run_until_parked();
    let trigger = cx.debug_bounds("focus-dropdown").unwrap();
    let label = cx.debug_bounds("focus-dropdown-label").unwrap();
    let chevron = cx.debug_bounds("focus-dropdown-chevron").unwrap();
    let inset = gpui::px(crate::theme::FIELD_PADDING_X_PX + 1.0);
    assert_eq!(trigger.size.height, gpui::px(crate::theme::CONTROL_PX));
    assert_eq!(label.left() - trigger.left(), inset);
    assert_eq!(trigger.right() - chevron.right(), inset);
    assert_eq!(chevron.left() - label.right(), gpui::px(8.0));
    assert_eq!(chevron.size, gpui::size(gpui::px(16.0), gpui::px(16.0)));
    assert!((label.center().y - chevron.center().y).abs() <= gpui::px(1.0));
}

#[gpui::test]
fn native_dropdown_keeps_content_still_during_keyboard_focus(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| TriggerGeometryHarness {
        focus: cx.focus_handle(),
        marked: false,
    });
    cx.run_until_parked();
    let before = cx.debug_bounds("focus-dropdown").unwrap();
    let children = cx.debug_bounds("focus-dropdown-chevron").unwrap();
    cx.simulate_mouse_move(before.center(), None, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("focus-dropdown"), Some(before));
    assert_eq!(cx.debug_bounds("focus-dropdown-chevron").unwrap(), children);
    cx.simulate_keystrokes("right");
    view.update_in(cx, |view, window, cx| {
        view.focus.focus(window, cx);
        assert!(window.last_input_was_keyboard());
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("focus-dropdown"), Some(before));
    assert_eq!(cx.debug_bounds("focus-dropdown-chevron").unwrap(), children);
}

#[gpui::test]
fn dynamic_dropdown_option_churn_prunes_removed_focus_entries(cx: &mut TestAppContext) {
    struct ChurnHarness {
        generation: usize,
        retained: Rc<std::cell::Cell<usize>>,
    }
    impl Render for ChurnHarness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            let gen = self.generation;
            let groups = vec![DropdownGroup {
                label: Some(format!("Group {gen}").into()),
                mark: None,
                options: (0..3)
                    .map(|i| DropdownOption {
                        value: format!("env-{gen}-{i}").into(),
                        label: format!("Environment {gen}-{i}"),
                        description: None,
                    })
                    .collect(),
            }];
            let (_, focus, _) =
                super::focus_targets("churn-dropdown", &groups, None, None, window, cx);
            assert_eq!(focus.targets.len(), 3);
            let state = window.use_keyed_state(
                gpui::SharedString::from("churn-dropdown-focus"),
                cx,
                |_, cx| super::DropdownFocus {
                    selection_revealed: false,
                    bounds: Rc::new(std::cell::Cell::new(gpui::Bounds::default())),
                    trigger: cx.focus_handle(),
                    options: std::collections::HashMap::new(),
                    scroll: gpui::ScrollHandle::new(),
                },
            );
            self.retained.set(state.read(cx).options.len());
            div().child(dropdown(
                "churn-dropdown",
                "Environment",
                &format!("env-{gen}-0"),
                groups,
                Listbox::Open,
                Rc::new(|_, _| {}),
                Rc::new(|_, _, _| {}),
            ))
        }
    }

    cx.update(crate::init);
    let retained = Rc::new(std::cell::Cell::new(0));
    let shared = retained.clone();
    let (view, cx) = cx.add_window_view(move |_, _| ChurnHarness {
        generation: 0,
        retained: shared,
    });
    for generation in 0..80 {
        view.update(cx, |this, cx| {
            this.generation = generation;
            cx.notify();
        });
        cx.run_until_parked();
    }
    assert_eq!(
        retained.get(),
        3,
        "removed dynamic option IDs should be dropped instead of accumulating"
    );
}
