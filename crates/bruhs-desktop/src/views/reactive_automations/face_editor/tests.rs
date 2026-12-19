use super::super::create_bruh::CreateBruhHost;
use super::{still_view, ReactiveAutomations, STATES};
use crate::theme;
use bruhs_models::crew::{BruhColor, BruhLook, BruhStatus, Eyes, Look, MouthColor};
use gpui::AppContext as _;

#[test]
fn the_preview_shows_the_chosen_look_awake_and_still() {
    let look = BruhLook {
        look: Look::Right,
        face: BruhColor::Pandan,
        mouth: MouthColor::Longan,
    };
    let view = still_view(&look, BruhStatus::Working);
    assert!(!view.animates);
    assert_eq!(view.style.look_x, Look::Right.look_x());
    assert_eq!(view.style.face_rgb, BruhColor::Pandan.rgb());
    assert_eq!(view.style.eyes, Eyes::Open);
    assert!(STATES
        .iter()
        .all(|status| !still_view(&look, *status).animates));
}

/// Clicking a look, a face swatch and a mouth swatch changes the
/// dialog's look.
#[gpui::test]
fn the_editor_changes_the_look(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = std::rc::Rc::new(std::cell::RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        let host = cx.new(|_| CreateBruhHost(panel));
        bruhs_ui::Root::new(host, window, cx)
    });
    let panel = holder.borrow().clone().unwrap();
    panel.update_in(cx, |panel, window, cx| {
        panel.open_create_bruh(Vec::new(), window, cx);
    });
    cx.run_until_parked();
    for selector in [
        "desktop-bruh-look-right",
        "desktop-bruh-face-swatch-Pandan",
        "desktop-bruh-mouth-swatch-Longan",
    ] {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    panel.update(cx, |panel, _| {
        assert_eq!(
            panel.create.as_ref().map(|create| create.look.clone()),
            Some(BruhLook {
                look: Look::Right,
                face: BruhColor::Pandan,
                mouth: MouthColor::Longan,
            })
        );
    });
}
