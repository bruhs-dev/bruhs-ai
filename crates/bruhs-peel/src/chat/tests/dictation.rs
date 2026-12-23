use super::*;
use std::cell::Cell;

struct Mic {
    events: VecDeque<Speech>,
    stopped: Rc<Cell<bool>>,
    released: Rc<Cell<usize>>,
}
impl Recording for Mic {
    fn stop(&mut self) {
        assert!(!self.stopped.replace(true));
    }
    fn poll(&mut self, _: &mut task::Context<'_>) -> task::Poll<Speech> {
        self.events
            .pop_front()
            .map_or(task::Poll::Pending, task::Poll::Ready)
    }
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.released.set(self.released.get() + 1);
    }
}

fn fixture(events: Vec<Speech>) -> (Session<Sidebar>, Rc<Cell<bool>>, Rc<Cell<usize>>) {
    let mut model = build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("unexpected provider request")),
    );
    let (stopped, released) = install(&mut model, events);
    (Session::new(model, 1280., 740.), stopped, released)
}

fn install(model: &mut Sidebar, events: Vec<Speech>) -> (Rc<Cell<bool>>, Rc<Cell<usize>>) {
    let stopped = Rc::new(Cell::new(false));
    let released = Rc::new(Cell::new(0));
    let live = model.live.as_mut().unwrap();
    let store = test_store();
    #[cfg(target_os = "macos")]
    let store = store.with_window_capture(|| Ok(None), |_| {});
    live.store = Some(store);
    let stop = stopped.clone();
    let drop_count = released.clone();
    live.dictation = Some(Dictation::local(move |_| {
        Box::new(Mic {
            events: events.clone().into(),
            stopped: stop.clone(),
            released: drop_count.clone(),
        })
    }));
    (stopped, released)
}

fn shortcut_fixture(hold: bool) -> (Session<Sidebar>, Rc<Cell<bool>>, Rc<Cell<usize>>) {
    let mut model = build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("unexpected provider request")),
    );
    let (stopped, released) = install(
        &mut model,
        vec![Speech::Recording, Speech::Text("pear".into())],
    );
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    let mut bindings = default_keybindings();
    bindings.push(Keybinding {
        command: "voice.dictate".into(),
        key: "mod+alt+v".into(),
        when: Some("composerFocus".into()),
    });
    bindings.push(Keybinding {
        command: "voice.dictate".into(),
        key: "mod+alt+space".into(),
        when: Some("composerFocus && composerDraft".into()),
    });
    model.keybindings = crate::dock::keyboard::Shortcuts::new(bindings);
    model.dock.voice.settings.shortcut_mode = if hold {
        crate::chat::ShortcutMode::Hold
    } else {
        crate::chat::ShortcutMode::Toggle
    };
    (Session::new(model, 1280., 740.), stopped, released)
}

#[test]
fn dictation_saved_shortcut_matches_desktop_space_and_draft_condition() {
    let (mut ui, _, _) = shortcut_fixture(false);
    let space = peel::Shortcut::character(' ', false, true);
    assert!(!ui.shortcut(space, Some("draft")));
    assert!(ui.input("draft", Input::Edit("Draft".into())));
    assert!(ui.shortcut(space, Some("draft")));
    assert!(ui.dismiss_dialog());
    assert_eq!(draft(&ui), "Draft");
}

#[test]
fn dictation_saved_shortcut_respects_focus_and_toggles_the_same_recording() {
    let (mut ui, stopped, _) = shortcut_fixture(false);
    let chord = peel::Shortcut::character('v', false, true);
    assert!(!ui.shortcut(chord, Some("filter")));
    assert!(ui.shortcut(chord, Some("draft")));
    ui.poll_local(|| {});
    assert!(!stopped.get());
    assert!(ui.shortcut(chord, Some("dictation-dismiss")));
    assert!(stopped.get());
    ui.poll_local(|| {});
    assert_eq!(draft(&ui), "pear");
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn dictation_saved_shortcut_stops_once_on_key_modifier_or_deactivation() {
    use peel::ShortcutRelease::*;
    let chord = peel::Shortcut::character('v', false, true);
    for release in [Key(9), Alt, Primary, Deactivated] {
        let (mut ui, stopped, _) = shortcut_fixture(true);
        assert!(ui.input("draft", Input::Edit("a 🍊 z".into())));
        for source in [
            None,
            Some(("stale".into(), 0..0)),
            Some(("a 🍊 z".into(), 2..3)),
        ] {
            assert!(!ui.press_shortcut(chord, Some("draft"), 9, false, |_| source.clone()));
            assert!(ui.dialog_bounds().is_none());
        }
        assert!(ui.press_shortcut(chord, Some("draft"), 9, false, |editor| {
            assert_eq!(editor, "draft");
            Some(("a 🍊 z".into(), 2..6))
        }));
        ui.poll_local(|| {});
        ui.resize(740., 620.);
        assert!(ui.press_shortcut(chord, None, 9, true, |_| panic!("repeat read selection")));
        assert!(!ui.release_shortcut(Key(11)));
        assert!(!ui.release_shortcut(Shift));
        assert!(!stopped.get());
        assert!(ui.release_shortcut(release));
        assert!(!ui.release_shortcut(Key(9)));
        assert!(stopped.get());
        ui.poll_local(|| {});
        assert_eq!(draft(&ui), "a pear z");
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[test]
fn dictation_saved_shortcut_cancels_pending_access_and_ignores_a_stale_release() {
    let (mut ui, stopped, released) = shortcut_fixture(true);
    let chord = peel::Shortcut::character('v', false, true);
    let down = |ui: &mut Session<Sidebar>| {
        assert!(ui.press_shortcut(chord, Some("draft"), 9, false, |_| Some((
            String::new(),
            0..0
        ))));
    };
    down(&mut ui);
    assert!(ui.release_shortcut(peel::ShortcutRelease::Key(9)));
    assert!(ui.dialog_bounds().is_none());
    ui.poll_local(|| {});
    assert_eq!(released.get(), 1);
    down(&mut ui);
    ui.poll_local(|| {});
    assert!(ui.dismiss_dialog());
    assert!(ui.input("dictate", Input::Activate));
    ui.poll_local(|| {});
    ui.release_shortcut(peel::ShortcutRelease::Key(9));
    assert!(!stopped.get());
    assert!(ui.node("dictation-stop").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(released.get(), 3);
}

#[test]
fn dictation_replaces_only_the_selected_utf8_range_and_never_submits() {
    let (mut ui, stopped, released) = fixture(vec![Speech::Recording, Speech::Text("pear".into())]);
    let initial = "a 🍊 z";
    assert!(ui.input("draft", Input::Edit(initial.into())));
    for snapshot in [
        None,
        Some(("different".to_owned(), 0..4)),
        Some((initial.to_owned(), 2..4)),
    ] {
        assert!(!ui.input_with_selection("dictate", Input::Activate, |_| snapshot));
        assert!(ui.dialog_bounds().is_none());
    }
    assert!(ui.input_with_selection("dictate", Input::Activate, |key| {
        assert_eq!(key, "draft");
        Some((initial.to_owned(), 2..6))
    }));
    assert_eq!(ui.take_focus(), Some("dictation-dismiss"));
    assert!(!ui.input("dictate", Input::Activate));
    assert!(!ui.input("send", Input::Activate));
    assert!(!ui.shortcut(peel::Shortcut::character('n', false, false), None));
    ui.poll_local(|| {});
    assert!(ui.input("dictation-stop", Input::Activate));
    assert!(stopped.get());
    assert!(!ui.input("dictation-stop", Input::Activate));
    assert_eq!(
        ui.node("dictation-title").unwrap().control.name(),
        "Transcribing…"
    );
    ui.resize(320., 640.);
    ui.poll_local(|| {});
    assert_eq!(released.get(), 1);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(draft(&ui), "a pear z");
    ui.resize(1280., 740.);
    assert!(ui.input("new", Input::Activate));
    assert_eq!(draft(&ui), "");
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(draft(&ui), "a pear z");
}

#[test]
fn dictation_dismissal_releases_permission_recording_and_transcription() {
    for polls in 0..3 {
        let (mut ui, _, released) = fixture(vec![
            Speech::Recording,
            Speech::Transcribing,
            Speech::Text("late".into()),
        ]);
        assert!(ui.input("draft", Input::Edit("before".into())));
        assert!(ui.input("dictate", Input::Activate));
        for _ in 0..polls {
            ui.poll_local(|| {});
        }
        assert!(ui.dismiss_dialog());
        ui.poll_local(|| {});
        assert_eq!(released.get(), 1);
        assert_eq!(draft(&ui), "before");
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.input("dictate", Input::Activate));
        ui.poll_local(|| {});
        drop(ui);
        assert_eq!(released.get(), 2);
    }
}

#[test]
fn dictation_handles_denial_failure_changed_drafts_and_silent_recordings() {
    for event in [
        Speech::Denied("No access".into()),
        Speech::Failed("Unavailable".into()),
        Speech::Text("".into()),
        Speech::Text("pear".into()),
    ] {
        let (mut ui, _, released) = fixture(vec![event.clone()]);
        assert!(ui.input("draft", Input::Edit("before".into())));
        assert!(ui.input("dictate", Input::Activate));
        ui.dispatch(Action::Draft("edited".into()));
        ui.poll_local(|| {});
        assert_eq!(released.get(), 1);
        if let Speech::Failed(message) | Speech::Denied(message) = &event {
            assert_eq!(ui.node("dictation-detail").unwrap().control.name(), message);
            assert!(ui.input("dictation-dismiss", Input::Activate));
        }
        assert_eq!(
            draft(&ui),
            if matches!(event,Speech::Text(t) if !t.is_empty()) {
                "edited pear"
            } else {
                "edited"
            }
        );
    }
}

struct Pending;
impl Turn for Pending {
    fn poll_event(&mut self, _: &mut task::Context<'_>) -> task::Poll<Event> {
        task::Poll::Pending
    }
}

#[test]
fn dictation_footer_preserves_targets_with_queue_and_saved_prompt() {
    let mut model = build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| Box::new(Pending)),
    );
    install(&mut model, vec![]);
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("keep".into())));
    assert!(ui.shortcut(peel::Shortcut::character('s', false, false), Some("draft")));
    for state in ["Send", "Interrupt", "Queue", "Resume", "Save"] {
        match state {
            "Save" => assert!(ui.input("queued", Input::Open(1))),
            "Interrupt" => send(&mut ui, "first"),
            "Queue" => assert!(ui.input("draft", Input::Edit("second".into()))),
            "Resume" => {
                assert!(ui.input("send", Input::Activate));
                assert!(ui.input("send", Input::Activate));
            }
            _ => {}
        }
        assert_eq!(ui.node("send").unwrap().control.name(), state);
        for width in (320..=860).map(f64::from).chain([1280.]) {
            ui.resize(width, 740.);
            let mut previous = None;
            for key in ["attach", "capture", "stash", "model", "dictate", "send"] {
                if key == "capture" && !cfg!(target_os = "macos") {
                    continue;
                }
                let r = ui.node(key).unwrap().bounds;
                let min = if width < bruhs_models::logic::layout::SM_BREAKPOINT {
                    44.
                } else if key == "stash" {
                    24.
                } else {
                    32.
                };
                assert!(
                    r.width >= min && r.height >= min && r.x + r.width <= width - 12.,
                    "{state} {key} {width} {r:?}"
                );
                if let Some((right, bottom)) = previous {
                    assert!(r.x >= right || r.y >= bottom, "overlap {key} {width} {r:?}");
                }
                previous = Some((r.x + r.width, r.y + r.height));
            }
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn narrow_running_composer_gives_its_spare_gaps_to_the_model_name() {
    let mut model = build(
        "Example".into(),
        None,
        "claude-sonnet-4-6".into(),
        Box::new(|_| Box::new(Pending)),
    );
    install(&mut model, vec![]);
    let mut ui = Session::new(model, 1280., 740.);
    let natural = ui.node("model").unwrap().bounds.width;
    send(&mut ui, "first");
    let mut shortened = 0;
    let mut previous = None;
    for width in (680..=1000).map(f64::from) {
        ui.resize(width, 740.);
        let at = |key| ui.node(key).unwrap().bounds;
        let (model, effort) = (at("model"), at("effort"));
        let (mic, send) = (at("dictate"), at("send"));
        assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
        assert!(effort.width >= 32. && mic.width >= 32. && mic.height >= 32.);
        assert_eq!(effort.x, model.x + model.width);
        let before = mic.x - effort.x - effort.width;
        let after = send.x - mic.x - mic.width;
        if model.width < natural {
            shortened += 1;
            assert_eq!(
                (before, after),
                (0., 1.),
                "{width} keeps gaps beside a shortened model name"
            );
        }
        if let Some((sidebar, gap)) = previous.replace((model.x, before)) {
            let docked: f64 = model.x - sidebar;
            assert!(
                docked.abs() > 40. || (before - gap).abs() <= 1.,
                "the microphone jumped at {width}"
            );
        }
    }
    assert!(shortened > 30, "{shortened} widths shorten the model name");
    ui.resize(1280., 740.);
    let (effort, mic) = (ui.node("effort").unwrap(), ui.node("dictate").unwrap());
    assert_eq!(mic.bounds.x - effort.bounds.x - effort.bounds.width, 6.);
    assert_eq!(ui.node("send").unwrap().bounds.x - mic.bounds.x, 38.);
}

#[test]
fn dictation_preview_stays_out_of_draft_and_skip_inserts_only_the_final_pass() {
    let (mut ui, _, released) = fixture(vec![
        Speech::Recording,
        Speech::Preview("A partial".into()),
        Speech::Preview("A partial 🍊".into()),
        Speech::Transcribing,
        Speech::Cleaning,
        Speech::Text("Final.".into()),
    ]);
    assert!(ui.input("draft", Input::Edit("Before ".into())));
    assert!(ui.input("dictate", Input::Activate));
    ui.poll_local(|| {});
    for words in ["A partial", "A partial 🍊"] {
        ui.poll_local(|| {});
        let Control::Document { text, .. } =
            &ui.node("dictation-preview").expect("preview").control
        else {
            panic!()
        };
        assert_eq!(text.text(), words);
        assert!(ui.node("dictation-stop").is_some());
        assert_eq!(draft_while_dictating(&ui), "Before ");
    }
    assert!(ui.input("dictation-stop", Input::Activate));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("dictation-title").unwrap().control.name(),
        "Cleaning up transcript…"
    );
    assert!(ui.input("dictation-skip", Input::Activate));
    assert!(!ui.input("dictation-skip", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(released.get(), 1);
    assert_eq!(draft(&ui), "Before Final.");
    assert_eq!(ui.take_focus(), Some("draft"));
}

fn draft_while_dictating(ui: &Session<Sidebar>) -> &str {
    let model = ui.model();
    &model.threads[&model.current].draft
}

#[test]
fn dictation_cleanup_failure_preserves_the_raw_transcript_and_warns_before_dismissal() {
    let (mut ui, _, released) = fixture(vec![
        Speech::Recording,
        Speech::Transcribing,
        Speech::Cleaning,
        Speech::Warning {
            text: "Raw.".into(),
            message: "Cleanup unavailable".into(),
        },
    ]);
    assert!(ui.input("dictate", Input::Activate));
    for _ in 0..4 {
        ui.poll_local(|| {});
    }
    assert_eq!(released.get(), 1);
    assert_eq!(draft_while_dictating(&ui), "Raw.");
    assert_eq!(
        ui.node("dictation-detail").unwrap().control.name(),
        "Cleanup unavailable"
    );
    assert_eq!(ui.node("dictation-dismiss").unwrap().control.name(), "Done");
    assert!(ui.node("dictation-skip").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(draft(&ui), "Raw.");
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn dictation_off_disables_the_composer_button_and_the_shortcut() {
    let mut model = build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("unexpected provider request")),
    );
    let (stopped, released) = install(&mut model, vec![Speech::Recording]);
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    let mut bindings = default_keybindings();
    bindings.push(Keybinding {
        command: "voice.dictate".into(),
        key: "mod+alt+v".into(),
        when: Some("composerFocus".into()),
    });
    model.keybindings = crate::dock::keyboard::Shortcuts::new(bindings);
    model.dock.voice.settings.destination = crate::chat::VoiceDestination::Off;
    let mut ui = Session::new(model, 1280., 740.);
    let Control::Button { title, enabled, .. } = &ui.node("dictate").unwrap().control else {
        panic!("expected the dictation button")
    };
    assert_eq!(title, "Dictation off");
    assert!(!enabled);
    let chord = peel::Shortcut::character('v', false, true);
    assert!(!ui.shortcut(chord, Some("draft")));
    ui.poll_local(|| {});
    assert!(ui.model().dictation().is_some_and(|d| !d.visible()));
    assert!(!stopped.get());
    assert_eq!(released.get(), 0);
    assert_eq!(draft(&ui), "");
}

#[cfg(target_os = "macos")]
#[test]
fn workspace_narrow_footer_fits_the_selected_model_and_effort() {
    let mut model = build(
        String::new(),
        Some("/fixture/General".into()),
        "claude-sonnet-4-6".into(),
        Box::new(|_| panic!("no submission")),
    );
    install(&mut model, vec![]);
    let ui = Session::new(model, 680., 720.);
    let model = ui.node("model").unwrap();
    let effort = ui.node("effort").unwrap();
    assert_eq!(model.control.name(), "Sonnet 4.6");
    assert!(
        model.bounds.width >= 104.,
        "narrow workspace clips the selected model name"
    );
    assert!(model.bounds.x + model.bounds.width <= effort.bounds.x);
    assert!(effort.bounds.x + effort.bounds.width <= ui.node("dictate").unwrap().bounds.x);
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_running_chat_keeps_interrupt_and_effort_beside_the_microphone() {
    let (mut model, _log) = test_model(None);
    model.threads.get_mut(&model.current).unwrap().model =
        crate::model_picker::Selection::new("claude-sonnet-4-6".into());
    install(&mut model, vec![]);
    let mut ui = Session::new(model, 680., 720.);
    send(&mut ui, "Question");
    let action = ui.node("send").unwrap();
    assert_eq!(action.control.name(), "Interrupt");
    assert!(
        matches!(&action.control, Control::Button { style: Some(s), .. } if !s.icon_only),
        "Interrupt collapsed despite room for its label"
    );
    let mut edge = 0.;
    for key in [
        "attach", "capture", "stash", "model", "effort", "dictate", "send",
    ] {
        let bounds = ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .bounds;
        assert!(bounds.x >= edge && bounds.width >= 30., "{key} {bounds:?}");
        edge = bounds.x + bounds.width;
    }
    assert!(edge <= 668.);
}
