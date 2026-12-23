use super::*;

#[test]
fn folder_prompts_ask_for_one_folder_and_share_the_single_chooser() {
    struct Chooser(Vec<String>);
    impl App for Chooser {
        type Action = Option<String>;
        fn view(&self) -> View<Option<String>> {
            crate::label("chosen", self.0.join(","))
        }
        fn update(&mut self, action: Option<String>, cx: &mut Context<Option<String>>) {
            match action {
                Some(path) => self.0.push(path),
                None => {
                    let first = cx.pick_folder("Folder", |picked| {
                        picked
                            .ok()
                            .and_then(|paths| paths.into_iter().next())
                            .map(|path| path.display().to_string())
                    });
                    let second = cx.pick_folder("Again", |_| None);
                    self.0.push(format!("{first}:{second}"));
                }
            }
        }
    }
    let mut ui = Session::new(Chooser(Vec::new()), 100., 100.);
    ui.dispatch(None);
    let prompt = ui.take_file_prompt();
    if !FOLDER_PICKER {
        assert!(prompt.is_none());
        assert_eq!(ui.model().0, ["false:false"]);
        return;
    }
    assert_eq!(ui.model().0, ["true:false"]);
    let prompt = prompt.unwrap();
    assert!(prompt.folder);
    assert_eq!(prompt.title, "Folder");
    assert!(ui.complete(prompt.finish(Ok(vec!["/picked".into()])).unwrap()));
    assert_eq!(ui.model().0[1], "/picked");
}

#[test]
fn cancelling_a_timer_releases_the_sleeping_worker() {
    use std::{sync::mpsc, time::Duration};
    struct Clock;
    impl App for Clock {
        type Action = ();
        fn view(&self) -> View<()> {
            crate::label("time", "Time")
        }
        fn start(&mut self, cx: &mut Context<()>) {
            cx.after("deadline", Duration::from_secs(60), ());
        }
        fn update(&mut self, (): (), cx: &mut Context<()>) {
            cx.cancel("deadline");
        }
    }
    let mut ui = Session::new(Clock, 100., 100.);
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(timer.key(), Some("deadline"));
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        tx.send(false).unwrap();
        tx.send(timer.run_on_worker().is_none()).unwrap();
    });
    assert!(!rx.recv().unwrap());
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(30)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    ui.dispatch(());
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(true));
    worker.join().unwrap();
}

#[test]
fn replacing_a_missing_row_by_position_requires_an_anchored_focused_list() {
    struct Browser {
        anchored: bool,
        ids: Vec<u64>,
    }
    impl App for Browser {
        type Action = ();
        fn view(&self) -> View<()> {
            let rows = crate::Rows::new(self.ids.iter().map(|id| crate::Item::new(*id, "Thread")))
                .unwrap();
            let view = crate::list_box("rows", "Threads", rows, |_| ()).initial_selection(10);
            if self.anchored {
                view.on_rows_above(|_, _| ())
            } else {
                view
            }
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.ids.remove(1);
        }
    }

    for (anchored, focused, expected) in [(false, true, 10), (true, false, 10), (true, true, 12)] {
        let mut ui = Session::new(
            Browser {
                anchored,
                ids: vec![10, 11, 12],
            },
            320.,
            280.,
        );
        ui.set_focus(focused.then_some("rows"));
        assert!(ui.input("rows", Input::Select(11)));
        ui.dispatch(());
        assert_eq!(ui.node("rows").unwrap().selected, Some(expected));
    }
}

#[test]
fn anchor_fallback_never_selects_an_unrelated_row_after_switching_lists() {
    struct Mailbox(u64);
    impl App for Mailbox {
        type Action = ();
        fn view(&self) -> View<()> {
            let rows =
                crate::Rows::new((self.0..self.0 + 3).map(|id| crate::Item::new(id, "Thread")))
                    .unwrap();
            crate::list_box("conversations", "Messages", rows, |_| ()).on_rows_above(|_, _| ())
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.0 = 100;
        }
    }
    let mut ui = Session::new(Mailbox(10), 320., 280.);
    ui.set_focus(Some("conversations"));
    assert!(ui.input("conversations", Input::Select(11)));
    ui.dispatch(());
    assert_eq!(
        ui.node("conversations").unwrap().selected,
        Some(100),
        "An unrelated mailbox inherited the previous row position"
    );
}

#[cfg(all(feature = "native", target_os = "macos"))]
#[test]
fn control_return_requires_an_opted_in_key_and_a_new_press_outside_dialogs() {
    struct Confirm(usize);
    impl App for Confirm {
        type Action = ();
        fn view(&self) -> View<()> {
            crate::column([
                crate::editor("notes", "Notes", 1, "", |_| ()),
                crate::editor("review", "Review", 2, "", |_| ()),
            ])
        }
        fn control_return(&self, focus: Key) -> Option<()> {
            (focus != "notes").then_some(())
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.0 += 1;
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<()>> {
            (self.0 > 0).then(|| Dialog {
                body: crate::button("cancel", "Cancel", ()),
                bounds,
                dismiss: (),
            })
        }
    }
    let mut ui = Session::new(Confirm(0), 400., 300.);
    assert!(!ui.control_return(None, false));
    assert!(!ui.control_return(Some("absent"), false));
    assert!(!ui.control_return(Some("notes"), false));
    assert!(ui.control_return(Some("review"), true));
    assert_eq!(ui.model().0, 0);
    assert!(ui.control_return(Some("review"), false));
    assert!(!ui.control_return(Some("cancel"), false));
    assert_eq!(ui.model().0, 1);
}

#[test]
fn regenerated_row_ids_only_preserve_a_unique_opted_in_selection() {
    struct Model(crate::Rows, Option<crate::Rows>);
    impl App for Model {
        type Action = u64;
        fn view(&self) -> View<u64> {
            crate::list_box("list", "Sources", self.0.clone(), |id| id)
        }
        fn update(&mut self, _: u64, _: &mut Context<u64>) {
            self.0 = self.1.take().unwrap();
        }
    }
    let rows = |id, keys: Option<[&str; 2]>| {
        let list = crate::Rows::new([
            crate::Item::new(id, "Calendar"),
            crate::Item::new(id + 1, "Calendar"),
        ])
        .unwrap();
        if let Some(keys) = keys {
            list.with_selection_keys(keys.map(String::from))
        } else {
            list
        }
    };
    for (from, to, expected) in [
        (Some(["x", "a"]), Some(["y", "a"]), 21),
        (Some(["x", "a"]), Some(["a", "y"]), 20),
        (Some(["a", "a"]), Some(["y", "a"]), 20),
        (Some(["x", "a"]), Some(["a", "a"]), 20),
        (Some(["x", "a"]), Some(["y", "b"]), 20),
        (Some(["x", "a"]), None, 20),
        (None, Some(["y", "a"]), 20),
    ] {
        let mut ui = Session::new(Model(rows(10, from), Some(rows(20, to))), 380., 240.);
        assert!(ui.input("list", Input::Select(11)));

        ui.dispatch(0);
        assert_eq!(ui.node("list").unwrap().selected, Some(expected));
        assert!(!ui.input("list", Input::Open(11)));
    }
}

#[test]
fn resizing_only_rebuilds_the_covered_view_for_an_anchored_popover() {
    struct Popover {
        opted_in: bool,
        opener: crate::ButtonBinding,
        anchor: Option<(Key, Rect)>,
        layouts: std::cell::Cell<usize>,
    }
    impl App for Popover {
        type Action = ();
        fn view(&self) -> View<()> {
            self.layouts.set(self.layouts.get() + 1);
            crate::button("opener", "Open", ()).button_binding(&self.opener)
        }
        fn update(&mut self, _: (), _: &mut Context<()>) {}
        fn dialog(&self, bounds: Rect) -> Option<Dialog<()>> {
            Some(Dialog {
                bounds,
                body: crate::button("close", "Close", ()),
                dismiss: (),
            })
        }
        fn dialog_anchor(&mut self) -> Option<crate::ButtonBinding> {
            self.opted_in.then(|| self.opener.clone())
        }
        fn reanchor_dialog(&mut self, opener: Option<(Key, Rect)>) {
            self.anchor = opener;
        }
    }
    for opted_in in [true, false] {
        let mut ui = Session::new(
            Popover {
                opted_in,
                opener: Default::default(),
                anchor: None,
                layouts: Default::default(),
            },
            300.,
            240.,
        );
        ui.resize(512., 420.);
        ui.resize(512., 420.);
        assert_eq!(ui.model().layouts.get(), usize::from(opted_in));
        assert_eq!(ui.model().anchor, opted_in.then(|| ("opener", ui.bounds())));
        assert!(ui.node("opener").is_none());
        assert!(ui.node("close").is_some());
    }
}
