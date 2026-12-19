use super::*;
use gpui::{px, size, Context, TestAppContext, Window};

#[test]
fn animation_progress_maps_to_one_sweep() {
    let look = BruhLook::default();
    assert!(
        (face_at(&look, BruhStatus::Working, 0.25, false)
            .style
            .look_x
            - 0.6)
            .abs()
            < 1e-4
    );
    assert_eq!(
        face_at(&look, BruhStatus::Working, 0.25, true).style.look_x,
        0.0
    );
}

#[test]
fn the_sweep_steps_at_about_twelve_frames_a_second() {
    assert_eq!((SWEEP_STEPS, FACE_STEP_MS), (30, 80));
    assert_eq!(step_at(Duration::from_millis(79)), 0);
    assert_eq!(step_at(Duration::from_millis(80)), 1);
    assert_eq!(step_at(Duration::from_millis(2400)), 0);
    assert!((progress_of(15) - 0.5).abs() < 1e-6);
}

/// A view with one working face, `offset` pixels down a clipped box
/// 100 pixels tall, counting its renders.
struct Holder {
    offset: f32,
    renders: usize,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.renders += 1;
        div().size(px(200.0)).child(
            div()
                .id("clip")
                .h(px(100.0))
                .overflow_hidden()
                .child(div().h(px(self.offset)))
                .child(bruh_face(
                    "test".into(),
                    20.0,
                    BruhLook::default(),
                    BruhStatus::Working,
                    cx,
                )),
        )
    }
}

fn holder(
    cx: &mut TestAppContext,
    offset: f32,
    reduced: bool,
) -> (gpui::Entity<Holder>, &mut gpui::VisualTestContext) {
    cx.update(|cx| crate::motion::set_reduced_motion(reduced, cx));
    let (view, cx) = cx.add_window_view(|_, _| Holder { offset, renders: 0 });
    cx.simulate_resize(size(px(400.0), px(400.0)));
    cx.run_until_parked();
    (view, cx)
}

fn renders_over(
    view: &gpui::Entity<Holder>,
    cx: &mut gpui::VisualTestContext,
    steps: u64,
) -> usize {
    let before = view.read_with(cx, |view, _| view.renders);
    for _ in 0..steps {
        cx.executor()
            .advance_clock(Duration::from_millis(FACE_STEP_MS));
        cx.run_until_parked();
    }
    view.read_with(cx, |view, _| view.renders) - before
}

#[gpui::test]
fn a_visible_working_face_redraws_its_view_once_a_step(cx: &mut TestAppContext) {
    let (view, cx) = holder(cx, 0.0, false);
    cx.update(|_, cx| assert!(sweep_ticking(cx)));
    // One redraw per 80 ms step, not one per display frame.
    assert_eq!(renders_over(&view, cx, 5), 5);
    // Half steps: a tick that lands on the same step draws nothing.
    let before = view.read_with(cx, |view, _| view.renders);
    for _ in 0..4 {
        cx.executor()
            .advance_clock(Duration::from_millis(FACE_STEP_MS / 2));
        cx.run_until_parked();
    }
    let drawn = view.read_with(cx, |view, _| view.renders) - before;
    assert!(drawn <= 2, "{drawn} redraws in two steps");
}

#[gpui::test]
fn a_face_out_of_view_never_wakes_the_clock(cx: &mut TestAppContext) {
    let (view, cx) = holder(cx, 300.0, false);
    cx.update(|_, cx| assert!(!sweep_ticking(cx)));
    assert_eq!(renders_over(&view, cx, 3), 0);
}

#[gpui::test]
fn reduced_motion_holds_the_face_still_and_never_ticks(cx: &mut TestAppContext) {
    let (view, cx) = holder(cx, 0.0, true);
    assert!(cx.debug_bounds("desktop-bruh-face-test").is_some());
    assert!(cx.debug_bounds("desktop-bruh-face-sweep-test").is_none());
    cx.update(|_, cx| assert!(!sweep_ticking(cx)));
    assert_eq!(renders_over(&view, cx, 3), 0);
}
