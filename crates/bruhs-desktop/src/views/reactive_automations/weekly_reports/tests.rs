use super::{value, ReactiveAutomations, WeeklyEditor};
use crate::theme;
use bruhs_models::{reactive::ReactiveSnapshot, weekly_reports::WeeklyReportsSnapshot};
use gpui::AppContext as _;
use std::rc::Rc;
#[gpui::test]
fn weekly_preset_controls_retain_inputs_and_toggle_only_on_owner_action(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(1400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.loaded = true;
        panel.snapshot = Some(ReactiveSnapshot::default());
        panel.open_weekly_preset(None, window, cx);
        let Some(WeeklyEditor::Preset {
            preset,
            path,
            model,
            ..
        }) = panel.weekly.editor.as_deref_mut()
        else {
            panic!("report preset editor");
        };
        assert!(!preset.scheduled);
        assert!(preset.local_git);
        assert!(!preset.github_pull_requests);
        path.update(cx, |input, cx| {
            input.set_value("/fixture/report project", window, cx)
        });
        model.update(cx, |input, cx| {
            input.set_value("claude-haiku-4-5", window, cx)
        });
        panel.weekly.snapshot = WeeklyReportsSnapshot::default();
        cx.notify();
    });
    cx.run_until_parked();
    let checkbox = cx
        .debug_bounds("reactive-Repeat every seven days")
        .expect("schedule checkbox");
    cx.simulate_click(checkbox.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    panel.update_in(cx, |panel, _, cx| {
        let Some(WeeklyEditor::Preset {
            preset,
            path,
            model,
            ..
        }) = panel.weekly.editor.as_deref()
        else {
            panic!("report preset editor");
        };
        assert!(preset.scheduled);
        assert_eq!(value(path, cx), "/fixture/report project");
        assert_eq!(value(model, cx), "claude-haiku-4-5");
        assert!(
            panel.weekly.snapshot.presets.is_empty(),
            "toggling a local form must not save or enable a preset"
        );
    });
}
