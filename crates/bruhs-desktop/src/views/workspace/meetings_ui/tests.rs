use super::{speaker_colors, speaker_label, status_label};
use bruhs_models::{MeetingStatus, Speaker};

struct KeyHarness {
    focus: gpui::FocusHandle,
    presses: usize,
}

impl gpui::Render for KeyHarness {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<'_, Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{InteractiveElement, ParentElement, StatefulInteractiveElement};
        gpui::div().child(
            super::text_button(
                "people-key-test",
                "rename",
                crate::theme::rambutan_500(),
                crate::theme::rambutan_300(),
            )
            .track_focus(&self.focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.presses += 1;
                cx.notify();
            })),
        )
    }
}

/// PEOPLE-16: People text buttons (rename, track, merge, enroll, delete,
/// alias remove, reminder edit and delete) press with Enter and Space.
#[gpui::test]
fn people_text_buttons_activate_from_the_keyboard(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| KeyHarness {
        focus: cx.focus_handle(),
        presses: 0,
    });
    view.update_in(cx, |view, window, cx| view.focus.focus(window, cx));
    cx.run_until_parked();
    for key in ["enter", "space"] {
        let keystroke = gpui::Keystroke::parse(key).unwrap();
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        cx.run_until_parked();
    }
    view.update_in(cx, |view, _, _| assert_eq!(view.presses, 2));
}

#[test]
fn speaker_labels_and_colors_follow_the_shared_grammar() {
    let speakers = vec![Speaker {
        id: "them_1".into(),
        label: "Alice".into(),
        person_id: None,
        color: None,
    }];
    assert_eq!(speaker_label(&speakers, Some("them_1")), "Alice");
    assert_eq!(speaker_label(&speakers, None), "Unknown");
    assert_ne!(speaker_colors(Some("me")).0, speaker_colors(Some("them")).0);
    assert_eq!(status_label(MeetingStatus::Live), "Live");
}
