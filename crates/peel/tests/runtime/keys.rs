use peel::*;

#[test]
fn focus_group_skips_disabled_collapsed_and_unrelated_buttons() {
    struct Menu(Option<Key>);
    impl App for Menu {
        type Action = Key;
        fn view(&self) -> View<Key> {
            let item = |key| button(key, key, key).height(24).focus_group("pages");
            column([
                item("start"),
                item("disabled").enabled(false),
                item("collapsed").height(0),
                item("other").focus_group("links"),
                item("end"),
            ])
        }
        fn update(&mut self, key: Key, _: &mut Context<Key>) {
            self.0 = Some(key);
        }
    }
    let mut ui = Session::new(Menu(None), 320., 320.);
    let revision = ui.revision();
    for (from, input, to) in [
        ("start", Input::Up, "start"),
        ("start", Input::Down, "end"),
        ("end", Input::Home, "start"),
        ("start", Input::End, "end"),
        ("end", Input::Up, "start"),
    ] {
        assert!(ui.input(from, input));
        assert_eq!(ui.take_focus(), Some(to));
    }
    assert!(!ui.input("disabled", Input::Up));
    assert_eq!(ui.revision(), revision);
    assert_eq!(ui.model().0, None);
    assert!(ui.input("end", Input::Activate));
    assert_eq!(ui.model().0, Some("end"));
}

#[test]
fn dialog_keeps_background_selection_separate_from_wrapping_navigation() {
    struct Picker {
        open: bool,
        applied: Vec<u64>,
    }
    impl App for Picker {
        type Action = u64;
        fn view(&self) -> View<u64> {
            column([
                button("launch", "Pick", 0),
                list_box(
                    "rows",
                    "Inbox",
                    Rows::new([Item::new(1, "First"), Item::new(2, "Second")]).unwrap(),
                    |key| key,
                ),
            ])
        }
        fn page_key(&self, ch: char, _: Option<Key>) -> Option<u64> {
            (ch == 's').then_some(10)
        }
        fn dialog_key(&self, ch: char, _: Option<Key>) -> Option<u64> {
            (ch == '/').then_some(9)
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<u64>> {
            self.open.then(|| Dialog {
                bounds,
                body: column([
                    input("search", "Find", "", |_| 4).navigates("rows"),
                    list_box(
                        "rows",
                        "Choices",
                        Rows::new([Item::new(1, "A"), Item::new(2, "B")]).unwrap(),
                        |key| key,
                    )
                    .on_extend(|key| key + 10)
                    .wrap_navigation(),
                ]),
                dismiss: 3,
            })
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            match id {
                0 => {
                    self.open = true;
                    cx.focus("search");
                }
                3 => {
                    self.open = false;
                    cx.focus("launch");
                }
                15 => cx.focus("launch"),
                _ => self.applied.push(id),
            }
        }
    }
    let mut ui = Session::new(
        Picker {
            open: false,
            applied: Vec::new(),
        },
        640.,
        420.,
    );
    assert!(!ui.dismiss_dialog());
    assert!(ui.input("rows", Input::Up));
    assert_eq!(ui.node("rows").unwrap().selected, Some(1));
    assert!(ui.input("rows", Input::Down));
    assert!(ui.input("launch", Input::Activate));
    assert!(!ui.input("launch", Input::Activate));
    assert_eq!(ui.take_focus(), Some("search"));
    ui.dispatch(15);
    assert_eq!(ui.take_focus(), None);
    assert_eq!(ui.node("rows").unwrap().selected, Some(1));
    assert!(ui.input("search", Input::Up));
    assert!(ui.input("search", Input::Extend));
    assert!(ui.input("search", Input::Down));
    assert!(ui.input("search", Input::Activate));
    assert_eq!(ui.model().applied, [12, 1]);
    assert!(!ui.character('s', Some("rows")));
    assert!(!ui.character('/', Some("search")));
    assert!(!ui.character('/', Some("launch")));
    assert!(ui.character('/', Some("rows")));
    assert_eq!(ui.model().applied, [12, 1, 9]);
    ui.resize(800., 500.);
    assert_eq!(ui.dialog_bounds().unwrap().width, 800.);
    assert!(ui.input("rows", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("launch"));
    assert!(ui.dialog_bounds().is_none());
    assert!(!ui.character('/', Some("rows")));
    assert!(ui.character('s', Some("rows")));
    assert_eq!(ui.model().applied, [12, 1, 9, 10]);
    assert_eq!(ui.node("rows").unwrap().selected, Some(2));
    assert!(!ui.input("search", Input::Activate));
}

#[test]
fn panel_access_keys_require_unambiguous_enabled_targets_and_local_focus() {
    struct Menu(u8);
    impl App for Menu {
        type Action = u8;
        fn page_key(&self, ch: char, _: Option<Key>) -> Option<u8> {
            matches!(ch, 'z' | '7').then_some(7)
        }
        fn update(&mut self, action: u8, _: &mut Context<u8>) {
            self.0 = action;
        }
        fn view(&self) -> View<u8> {
            column([
                editor("draft", "Draft", 1, "", |_| 0),
                document("terminal", "Terminal", TextBuffer::default().snapshot())
                    .on_document_key(|_| 0),
                button("open", "Open", 1).access_key("panel", 'O'),
                button("save", "Save", 2).access_key("panel", 's'),
                button("post", "Post", 3).access_key("panel", 'p'),
                button("paste", "Paste", 4).access_key("panel", 'P'),
                button("exit", "Exit", 5)
                    .access_key("panel", 'x')
                    .enabled(false),
                button("send", "Send", 6).access_key("composer", 'S'),
            ])
        }
    }
    let mut ui = Session::new(Menu(0), 500., 600.);
    let revision = ui.revision();
    for focus in [None, Some("draft"), Some("terminal"), Some("exit")] {
        assert!(!ui.character('s', focus));
    }
    for ch in ['p', 'x', 'z'] {
        assert!(!ui.character(ch, Some("open")));
    }
    assert_eq!(ui.revision(), revision);
    assert!(ui.character('S', Some("open")));
    assert_eq!(ui.model().0, 2);
    assert!(ui.character('s', Some("send")));
    assert_eq!(ui.model().0, 6);
    for focus in ["draft", "terminal"] {
        assert!(!ui.character('z', Some(focus)));
        assert!(!ui.character('7', Some(focus)));
    }
    assert!(ui.character('Z', None));
    assert_eq!(ui.model().0, 7);
    assert!(ui.character('7', None));
}

#[test]
fn number_keys_ignore_editors_disabled_buttons_and_ambiguous_choices() {
    struct Numbers(u8);
    impl App for Numbers {
        type Action = u8;
        fn update(&mut self, action: u8, _: &mut Context<u8>) {
            self.0 = action;
        }
        fn view(&self) -> View<u8> {
            column([
                editor("text", "Answer", 1, "", |_| 0),
                input("search", "Search", "", |_| 0),
                document("terminal", "Terminal", TextBuffer::default().snapshot())
                    .on_document_key(|_| 5),
                document("article", "Article", TextBuffer::default().snapshot()),
                button("one", "First", 1).digit('1'),
                button("two", "Second", 2).digit('2').enabled(false),
                button("three", "Third", 3).digit('3'),
                button("also-three", "Duplicate", 4).digit('3'),
            ])
        }
    }
    let mut ui = Session::new(Numbers(0), 400., 400.);
    let revision = ui.revision();
    assert!(!ui.digit('1', Some("text")));
    assert!(!ui.digit('1', Some("search")));
    assert!(
        !ui.digit('1', Some("terminal")),
        "typing in a terminal must not approve an unrelated prompt"
    );
    assert!(!ui.input("article", Input::DocumentKey(DocumentKey::Text("1".into()))));
    assert!(!ui.digit('2', None));
    assert!(!ui.digit('3', None));
    assert!(!ui.digit('9', None));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input(
        "terminal",
        Input::DocumentKey(DocumentKey::Text("1".into()))
    ));
    assert_eq!(ui.model().0, 5);
    assert!(ui.digit('1', Some("article")));
    assert_eq!(ui.model().0, 1);
}

#[test]
fn file_prompt_is_single_use_and_bound_to_the_initiating_session() {
    struct Picker(Vec<String>);
    #[derive(Clone)]
    enum Message {
        Open,
        Picked(usize),
    }
    impl App for Picker {
        type Action = Message;
        fn view(&self) -> View<Message> {
            button("open", "Open", Message::Open)
        }
        fn update(&mut self, action: Message, cx: &mut Context<Message>) {
            match action {
                Message::Open => {
                    if cx.pick_files("Pick", |files| Message::Picked(files.unwrap().len())) {
                        self.0.push("open".into());
                    }
                }
                Message::Picked(n) => self.0.push(format!("{n}")),
            }
        }
    }
    let window = || Session::new(Picker(Vec::new()), 320., 540.);
    let mut a = window();
    let mut b = window();
    for ui in [&mut a, &mut b] {
        ui.dispatch(Message::Open);
        ui.dispatch(Message::Open);
        assert_eq!(ui.model().0, ["open"]);
    }
    let prompt = a.take_file_prompt().unwrap();
    assert_eq!(prompt.title, "Pick");
    assert!(a.take_file_prompt().is_none());
    assert!(!b.complete(prompt.finish(Ok(vec!["one".into()])).unwrap()));
    let cancel = b.take_file_prompt().unwrap().finish(Ok(vec![])).unwrap();
    assert!(b.complete(cancel));
    assert_eq!(b.model().0, ["open", "0"]);
    b.dispatch(Message::Open);
    let closed = b.take_file_prompt().unwrap();
    drop(b);
    assert!(closed.finish(Ok(vec![])).is_none());
}

#[test]
fn shortcut_focus_follows_the_mounted_control_and_document_input_handler() {
    #[derive(Default)]
    struct Keys {
        received: Vec<Option<ShortcutFocus>>,
    }
    impl App for Keys {
        type Action = Option<ShortcutFocus>;
        fn view(&self) -> View<Self::Action> {
            let doc = document("same", "Log", TextBuffer::default().snapshot());
            match self.received.len() {
                0 => input("same", "Filter", "", |_| None),
                1 => doc,
                2 => doc.on_document_key(|_| None),
                3 => editor("same", "Draft", 1, "", |_| None),
                _ => button("other", "Done", None),
            }
        }
        fn shortcut_press(
            &self,
            _: Shortcut,
            focus: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<Self::Action>> {
            Some(ShortcutPress::Action(focus))
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.received.push(action);
        }
    }

    let mut ui = Session::new(Keys::default(), 320., 100.);
    let primary = Shortcut::character('r', false, false);
    let alt = Shortcut {
        primary: false,
        alt: true,
        ..primary
    };
    let focus = Some("same");
    let read = |_| panic!("shortcut focus should not read the native selection");
    assert!(!ui.shortcut(alt, focus));
    assert!(ui.press_shortcut(primary, focus, 0, false, read));
    assert!(ui.shortcut(alt, focus));
    assert!(!ui.press_shortcut(alt, focus, 0, false, read));
    assert!(ui.shortcut(primary, focus));
    assert!(ui.press_shortcut(primary, focus, 0, false, read));
    assert!(!ui.shortcut(alt, focus));
    assert!(ui.shortcut(primary, focus));
    let text = Some(ShortcutFocus {
        key: "same",
        accepts_text: true,
    });
    let log = Some(ShortcutFocus {
        key: "same",
        accepts_text: false,
    });
    assert_eq!(ui.model().received, [text, log, text, text, None]);
}

#[test]
fn option_arrows_reach_the_app_from_text_while_option_letters_stay_text() {
    struct Keys(Vec<ShortcutKey>);
    impl App for Keys {
        type Action = ShortcutKey;
        fn view(&self) -> View<Self::Action> {
            editor("draft", "Draft", 1, "", |_| ShortcutKey::Tab)
        }
        fn shortcut_press(
            &self,
            key: Shortcut,
            _: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<Self::Action>> {
            Some(ShortcutPress::Action(key.key))
        }
        fn update(&mut self, key: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(key);
        }
    }
    let mut ui = Session::new(Keys(Vec::new()), 320., 100.);
    let alt = |key| Shortcut {
        primary: false,
        shift: false,
        alt: true,
        key,
    };
    assert!(!ui.shortcut(alt(ShortcutKey::Character('r')), Some("draft")));
    assert!(!ui.shortcut(alt(ShortcutKey::Left), Some("draft")));
    assert!(ui.shortcut(alt(ShortcutKey::Up), Some("draft")));
    assert!(ui.shortcut(alt(ShortcutKey::Down), Some("draft")));
    assert_eq!(ui.model().0, [ShortcutKey::Up, ShortcutKey::Down]);
}

#[test]
fn held_shortcut_tracks_physical_release_without_swallowing_ordinary_repeats() {
    struct Keys(Vec<u8>);
    impl App for Keys {
        type Action = u8;
        fn view(&self) -> View<u8> {
            button("action", "Play", 0)
        }
        fn shortcut_press(
            &self,
            key: Shortcut,
            _: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<u8>> {
            match key.key {
                ShortcutKey::Character('h') => Some(ShortcutPress::Hold {
                    action: 1,
                    release: Box::new(|_| Some(2)),
                }),
                ShortcutKey::Up => Some(ShortcutPress::Action(3)),
                _ => None,
            }
        }
        fn update(&mut self, n: u8, _: &mut Context<u8>) {
            self.0.push(n);
        }
    }
    let mut ui = Session::new(Keys(Vec::new()), 100., 100.);
    let hold = Shortcut::character('h', true, false);
    let up = Shortcut {
        primary: true,
        key: ShortcutKey::Up,
        shift: false,
        alt: false,
    };
    let read = |_| panic!("unexpected selection read");
    assert!(ui.press_shortcut(hold, None, 4, false, read));
    let revision = ui.revision();
    assert!(ui.press_shortcut(hold, None, 4, true, read));
    assert!(!ui.release_shortcut(ShortcutRelease::Key(5)));
    assert!(!ui.release_shortcut(ShortcutRelease::Alt));
    assert_eq!(ui.revision(), revision);
    assert!(ui.press_shortcut(up, None, 5, true, read));
    assert!(ui.release_shortcut(ShortcutRelease::Shift));
    assert!(!ui.release_shortcut(ShortcutRelease::Key(4)));
    assert!(ui.press_shortcut(hold, None, 4, true, read));
    assert_eq!(ui.model().0, [1, 3, 2]);
    assert!(ui.shortcut(hold, None));
    assert_eq!(ui.model().0, [1, 3, 2, 1, 2]);
    let alt = Shortcut {
        primary: false,
        alt: true,
        ..hold
    };
    assert!(ui.press_shortcut(alt, None, 4, false, read));
    assert!(!ui.release_shortcut(ShortcutRelease::Primary));
    assert!(ui.release_shortcut(ShortcutRelease::Alt));
    assert_eq!(ui.model().0, [1, 3, 2, 1, 2, 1, 2]);
}

#[test]
fn function_keys_reach_the_model_from_an_editor_without_forwarding_typed_characters() {
    struct AppKeys;
    impl App for AppKeys {
        type Action = ();
        fn view(&self) -> View<()> {
            input("search", "Search", "", |_| ())
        }
        fn shortcut(&self, key: Shortcut, focus: Option<Key>) -> Option<()> {
            assert_eq!(focus, Some("search"));
            assert!(matches!(key.key, ShortcutKey::Function(6)));
            Some(())
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut ui = Session::new(AppKeys, 320., 160.);
    let mut key = Shortcut {
        primary: false,
        shift: false,
        alt: false,
        key: ShortcutKey::Function(6),
    };
    assert!(
        ui.shortcut(key, Some("search")),
        "F6 never reached the model"
    );
    key.shift = true;
    assert!(ui.shortcut(key, Some("search")));
    key.key = ShortcutKey::Character('a');
    assert!(!ui.shortcut(key, Some("search")));
    key.alt = true;
    assert!(!ui.shortcut(key, Some("search")));
}

#[test]
fn focus_candidates_resolve_after_layout_and_yield_to_explicit_focus() {
    struct Targets(bool);
    impl App for Targets {
        type Action = bool;
        fn view(&self) -> View<bool> {
            let mut controls = vec![
                button("start", "Start", false),
                button("disabled", "Unavailable", false).enabled(false),
                button("hidden", "Hidden", false).height(0),
            ];
            if self.0 {
                controls.push(button("new", "New", true));
            }
            column(controls)
        }
        fn update(&mut self, explicit: bool, cx: &mut Context<bool>) {
            self.0 = true;
            cx.focus_first_available(vec!["gone", "disabled", "hidden", "new", "start"]);
            if explicit {
                cx.focus("start");
            }
        }
    }
    let mut ui = Session::new(Targets(false), 300., 200.);
    assert!(ui.input("start", Input::Activate));
    assert_eq!(ui.take_focus(), Some("new"));
    assert!(ui.input("new", Input::Activate));
    assert_eq!(ui.take_focus(), Some("start"));
}

#[test]
fn dispatch_punctuation_and_dialog_shortcuts_require_opt_in_and_respect_fields() {
    #[derive(Default)]
    struct Demo {
        enabled: bool,
        open: bool,
        hits: usize,
    }
    impl App for Demo {
        type Action = u8;
        fn view(&self) -> View<u8> {
            column([
                input("text", "Field", "", |_| 7),
                button("start", "Open", 1),
            ])
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<u8>> {
            self.open.then(|| Dialog {
                bounds,
                body: button("close", "Close", 0),
                dismiss: 0,
            })
        }
        fn page_punctuation(&self) -> bool {
            self.enabled
        }
        fn page_key(&self, ch: char, _: Option<Key>) -> Option<u8> {
            (ch == '/').then_some(2)
        }
        fn shortcut(&self, key: Shortcut, _: Option<Key>) -> Option<u8> {
            (key == Shortcut::character('k', false, false)).then_some(2)
        }
        fn page_only(&self, action: &u8) -> bool {
            *action == 2
        }
        fn dismiss_shortcut(&self, key: Shortcut, _: Option<ShortcutFocus>) -> bool {
            self.enabled && key == Shortcut::character('r', false, false)
        }
        fn update(&mut self, id: u8, _: &mut Context<u8>) {
            match id {
                0 => self.open = false,
                1 => self.open = true,
                2 => self.hits += 1,
                _ => {}
            }
        }
    }
    let dismiss = Shortcut::character('r', false, false);
    for enabled in [false, true] {
        let mut ui = Session::new(
            Demo {
                enabled,
                ..Default::default()
            },
            400.,
            500.,
        );
        assert!(!ui.character('/', Some("text")));
        assert!(!ui.character('/', Some("stale")));
        assert_eq!(ui.character('/', Some("start")), enabled);
        assert!(!ui.shortcut(dismiss, Some("start")));
        assert!(ui.input("start", Input::Activate));
        assert!(!ui.shortcut(Shortcut::character('k', false, false), Some("close")));
        assert_eq!(ui.shortcut(dismiss, Some("close")), enabled);
        assert_eq!(ui.model().hits, usize::from(enabled));
        assert_eq!(ui.model().open, !enabled);
    }
}

#[test]
fn field_shortcuts_are_local_to_an_enabled_input_and_leave_reverse_tab_alone() {
    struct Paths(Vec<Key>);
    const TAB: Shortcut = Shortcut {
        key: ShortcutKey::Tab,
        primary: false,
        shift: false,
        alt: false,
    };
    impl App for Paths {
        type Action = Key;
        fn view(&self) -> View<Key> {
            column([
                input("path", "Folder", "", |_| "edit").field_shortcut(TAB, "complete"),
                input("plain", "Search", "", |_| "edit"),
                input("locked", "Locked", "", |_| "edit")
                    .field_shortcut(TAB, "locked")
                    .enabled(false),
            ])
        }
        fn update(&mut self, action: Key, _: &mut Context<Key>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Paths(Vec::new()), 400., 260.);
    for key in [Some("plain"), Some("locked"), Some("gone"), None] {
        assert!(!ui.shortcut(TAB, key));
    }
    assert!(!ui.shortcut(Shortcut { shift: true, ..TAB }, Some("path")));
    assert!(!ui.shortcut(Shortcut { alt: true, ..TAB }, Some("path")));
    assert!(ui.shortcut(TAB, Some("path")));
    assert_eq!(ui.model().0, ["complete"]);
}
