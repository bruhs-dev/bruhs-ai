use super::*;

#[derive(Default)]
struct Probe {
    frame: Option<MobileConsole>,
    sent: Rc<RefCell<Vec<(Uuid, TerminalInput)>>>,
}

impl Shell for Probe {
    fn poll(&mut self, _: &mut task::Context<'_>) -> Poll<Result<Status, String>> {
        Poll::Pending
    }

    fn input(&mut self, _: DocumentKey) -> Result<(), String> {
        panic!("remote input reached local input path")
    }

    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }

    fn screen(&self) -> TextSnapshot {
        panic!("local display was used as a console")
    }

    fn title(&self) -> String {
        panic!("local title was used as a console")
    }

    fn phone_console(&self) -> Option<MobileConsole> {
        self.frame.clone()
    }

    fn phone_input(&mut self, session: Uuid, input: &TerminalInput) -> Result<(), String> {
        self.sent.borrow_mut().push((session, input.clone()));
        Ok(())
    }
}

fn tab(id: u64, probe: Probe) -> Tab {
    Tab {
        stop_for: None,
        id,
        location: Location::default(),
        shell: Rc::new(RefCell::new(Box::new(probe))),
        status: Status::Live,
        error: None,
    }
}

fn with_frame(session: Uuid, text: &str) -> Probe {
    Probe {
        frame: Some(MobileConsole {
            session,
            text: text.into(),
        }),
        ..Default::default()
    }
}

#[test]
fn phone_console_tracks_active_live_tab_even_while_hidden_and_rejects_stale_input() {
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let a = with_frame(first, "one");
    let b = with_frame(second, "two");
    let a_log = a.sent.clone();
    let b_log = b.sent.clone();
    let mut drawer = Drawer {
        tabs: vec![tab(1, a), tab(2, b)],
        ..Default::default()
    };
    assert!(!drawer.open);
    assert_eq!(drawer.phone_console().unwrap().text, "one");
    let input = TerminalInput::Text("draft".into());
    drawer.phone_input(first, &input).unwrap();
    assert_eq!(*a_log.borrow(), [(first, input)]);
    drawer.active = 1;
    assert_eq!(drawer.phone_console().unwrap().session, second);
    assert!(drawer.phone_input(first, &TerminalInput::Enter).is_err());
    assert!(drawer
        .phone_input(second, &TerminalInput::Text("bad\n".into()))
        .is_err());
    for status in [Status::Starting, Status::Ended] {
        drawer.tabs[1].status = status;
        assert!(drawer.phone_console().is_none());
        assert!(drawer.phone_input(second, &TerminalInput::Enter).is_err());
    }
    drawer.tabs.pop();
    assert!(drawer.phone_console().is_none());
    assert!(drawer.phone_input(first, &TerminalInput::Enter).is_err());
    assert_eq!(a_log.borrow().len(), 1);
    assert!(b_log.borrow().is_empty());
    assert!(!drawer.open);
}

#[test]
fn phone_console_refuses_invalid_or_oversized_screens_before_forwarding_keys() {
    let id = Uuid::new_v4();
    for probe in [
        Probe::default(),
        with_frame(Uuid::nil(), "unbound"),
        with_frame(id, "token\x1b[0m"),
        with_frame(id, &"x".repeat(RESPONSE_BYTES)),
        with_frame(id, &"\\".repeat(RESPONSE_BYTES / 2)),
    ] {
        let sent = probe.sent.clone();
        let mut drawer = Drawer {
            tabs: vec![tab(1, probe)],
            ..Default::default()
        };
        assert!(drawer.phone_console().is_none());
        assert!(drawer.phone_input(id, &TerminalInput::Enter).is_err());
        assert!(sent.borrow().is_empty());
    }
}

#[test]
fn phone_console_resize_signal_only_tracks_a_visible_live_grid_change() {
    let bounds = Rect {
        width: 1280.,
        height: 740.,
        ..Default::default()
    };
    let mut drawer = Drawer {
        open: true,
        tabs: vec![tab(1, Probe::default())],
        ..Default::default()
    };
    assert!(drawer.prepare(bounds, 640., false));
    assert!(!drawer.prepare(bounds, 640., false));
    drawer.open = false;
    assert!(!drawer.prepare(bounds, 900., false));
    drawer.open = true;
    assert!(drawer.prepare(bounds, 900., false));
    drawer.tabs[0].status = Status::Starting;
    assert!(!drawer.prepare(bounds, 640., false));
    drawer.tabs[0].status = Status::Ended;
    assert!(!drawer.prepare(bounds, 700., true));
}
