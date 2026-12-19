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
