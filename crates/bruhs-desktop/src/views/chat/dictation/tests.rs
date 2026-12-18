use super::*;
use ::core::prelude::v1::test;

#[test]
fn cancellation_stops_capture_and_invalidates_pending_results() {
    for recording in [false, true] {
        let (stop, receiver) = mpsc::channel();
        let mut dictation = ComposerDictation {
            phase: DictationPhase::Starting(stop),
            generation: 3,
            ..Default::default()
        };
        if recording {
            dictation.capture_started();
        }
        dictation.cancel();
        assert!(!dictation.visible());
        assert_eq!(receiver.try_recv(), Ok(false));
        assert_ne!(dictation.generation, 3);
    }
}

#[gpui::test]
fn dictation_dialog_preserves_composer_geometry_and_keyboard_focus(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().unwrap());
    });
    let (chat, cx) = cx.add_window_view(ChatView::new);
    let composer_bounds = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        [
            "desktop-composer-input",
            "desktop-status-bar",
            "desktop-composer-dictate",
        ]
        .map(|id| cx.debug_bounds(id).expect(id))
    };

    for docked in [false, true] {
        if docked {
            chat.update(cx, |chat, cx| {
                chat.messages.push(Message::user("Earlier message"));
                cx.notify();
            });
        }
        chat.update_in(cx, |chat, window, cx| {
            chat.write_composer("Existing draft", window, cx);
            chat.focus_composer(window, cx);
        });
        let before = composer_bounds(cx);
        let (stop, receiver) = mpsc::channel();
        chat.update(cx, |chat, cx| {
            chat.dictation.phase = DictationPhase::Starting(stop);
            cx.notify();
        });
        assert_eq!(composer_bounds(cx), before);
        assert!(cx.debug_bounds("desktop-dictation-dialog").is_some());
        assert!(cx.debug_bounds("desktop-dictation-stop").is_none());
        chat.update_in(cx, |chat, window, _| {
            assert!(chat.dictation_dialog.dismiss.is_focused(window));
        });

        chat.update(cx, |chat, cx| {
            chat.dictation.capture_started();
            chat.dictation.preview = "A long live transcript. ".repeat(100);
            cx.notify();
        });
        assert_eq!(composer_bounds(cx), before);
        cx.simulate_keystrokes("tab");
        chat.update_in(cx, |chat, window, _| {
            assert!(chat.dictation_dialog.primary.is_focused(window));
        });
        cx.simulate_keystrokes("enter");
        assert_eq!(receiver.try_recv(), Ok(true));
        assert_eq!(composer_bounds(cx), before);
        assert!(cx.debug_bounds("desktop-dictation-stop").is_none());

        chat.update(cx, |chat, cx| {
            let generation = chat.dictation.generation;
            #[cfg(target_os = "macos")]
            let notice = Notice::Access(crate::voice_capture::permission::AccessError::Denied);
            #[cfg(not(target_os = "macos"))]
            let notice = Notice::Error("Could not open the microphone.".into());
            chat.fail_dictation(generation, notice, cx);
        });
        assert_eq!(composer_bounds(cx), before);
        assert!(cx.debug_bounds("desktop-dictation-detail").is_some());
        #[cfg(target_os = "macos")]
        assert!(cx.debug_bounds("desktop-dictation-settings").is_some());
        cx.simulate_keystrokes("escape");
        assert_eq!(composer_bounds(cx), before);
        assert!(cx.debug_bounds("desktop-dictation-dialog").is_none());
        chat.update_in(cx, |chat, window, cx| {
            assert!(chat.input_state.focus_handle(cx).is_focused(window));
            assert_eq!(chat.input_state.read(cx).value().as_ref(), "Existing draft");
        });
    }
}
