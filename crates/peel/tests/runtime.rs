use peel::*;

mod runtime {
    mod keys;
    mod layout;
    mod local;
    mod moves;
    mod paste;
    mod reveal;
    mod rows;
    mod viewport;
}

struct Model(Vec<u8>);
impl App for Model {
    type Action = u8;
    fn view(&self) -> View<u8> {
        button("go", "Start", 1)
    }
    fn update(&mut self, n: u8, cx: &mut Context<u8>) {
        self.0.push(n);
        if n == 1 {
            cx.emit(2);
            cx.emit(3);
        }
        if n == 2 {
            cx.emit(4);
        }
    }
}

#[test]
fn nested_actions_drain_in_order_in_a_single_commit() {
    let mut ui = Session::new(Model(vec![]), 200., 100.);
    let before = ui.revision();
    ui.input("go", Input::Activate);
    assert_eq!(ui.model().0, [1, 2, 3, 4]);
    assert_eq!(ui.revision(), before + 1);
}

#[test]
fn canvas_updates_are_isolated_and_preserve_paint_order() {
    let mut scene = Scene::new(Rgb(0, 0, 0));
    scene.fill(-0.1, 0., 0.6, 0.5, Rgb(255, 0, 0));
    let first = scene.clone();
    assert!(scene.same_snapshot(&first));
    scene.fill(0.25, 0.25, 0.5, 0.5, Rgb(0, 0, 255));
    scene.fill(0., 0., f32::NAN, 1., Rgb(255, 255, 255));
    assert_eq!(scene.instances().len(), 2);
    assert!(!scene.same_snapshot(&first));
    assert_eq!(first.sample(0.25, 0.25), Some([1., 0., 0., 1.]));
    assert_eq!(scene.sample(0.25, 0.25), Some([0., 0., 1., 1.]));
    assert_eq!(scene.sample(0.75, 0.5), Some([0., 0., 0., 1.]));
    assert_eq!(scene.sample(1., 1.), None);
}

#[test]
fn streamed_snapshots_freeze_prefix_and_detect_replacements() {
    let mut buffer = TextBuffer::default();
    buffer.push("hello 🍊");
    let start = buffer.snapshot();
    buffer.push("再见");
    let end = buffer.snapshot();
    assert_eq!(start.text(), "hello 🍊");
    assert_eq!(end.appended_since(&start), Some("hello 🍊".len()));
    assert_eq!(end.text(), "hello 🍊再见");
    assert_eq!(start.appended_since(&end), None);
    assert_eq!(end.appended_since(&TextBuffer::default().snapshot()), None);
}

#[test]
fn styled_stream_freezes_runs_and_maps_utf8_to_utf16() {
    let mut buffer = TextBuffer::default();
    let strong = TextStyle {
        font: Font::Bold,
        ..TextStyle::default()
    };
    buffer.push("🍊");
    buffer.push_styled("", strong);
    buffer.push_styled("café", strong);
    let before = buffer.snapshot();
    buffer.push("\n");
    buffer.push_styled("👩🏽‍💻", TextStyle::default());
    let after = buffer.snapshot();
    assert_eq!(before.text(), "🍊café");
    assert_eq!(before.runs().len(), 1);
    assert_eq!(before.runs()[0].bytes, 4..9);
    assert_eq!(before.runs()[0].utf16, 2..6);
    assert!(before.runs()[0].style == strong);
    assert_eq!(after.appended_since(&before), Some(9));
    assert_eq!(after.runs()[1].utf16, 7..14);
    assert_eq!(&after.text()[after.runs()[1].bytes.clone()], "👩🏽‍💻");
    assert_eq!(after.utf16_len(), 14);
}

#[test]
fn editor_rejects_invalid_native_ranges_and_bad_replacements() {
    use edit::{resolve_command, Command, TextEdit};
    let source = "🍊";
    let invalid: edit::CommandHandler = |_, _, _| Some(TextEdit::insert(1..4, String::new(), 0));
    assert!(resolve_command(invalid, source, 0..4, Command::Tab).is_none());
    let split_caret: edit::CommandHandler = |_, _, _| Some(TextEdit::insert(0..0, "é".into(), 1));
    assert!(resolve_command(split_caret, source, 0..0, Command::Tab).is_none());
    assert!(resolve_command(
        |_, _, _| panic!("must validate platform selection before invoking app code"),
        source,
        2..4,
        Command::Enter
    )
    .is_none());
}

#[test]
fn submission_is_exclusive_until_delivered_and_independent_of_reads() {
    #[derive(Default)]
    struct Form {
        accepted: usize,
        completed: usize,
    }
    impl App for Form {
        type Action = bool;
        fn view(&self) -> View<bool> {
            button("send", "Send", true)
        }
        fn update(&mut self, send: bool, cx: &mut Context<bool>) {
            if send {
                self.accepted += usize::from(cx.submit("form", || false));
                cx.latest("form", || panic!("cancelled read ran"));
                cx.cancel("form");
            } else {
                self.completed += 1;
            }
        }
    }
    let mut ui = Session::new(Form::default(), 100., 50.);
    let mut other = Session::new(Form::default(), 100., 50.);
    for app in [&mut ui, &mut other] {
        assert!(app.input("send", Input::Activate));
        assert!(app.input("send", Input::Activate));
        assert_eq!(app.model().accepted, 1);
    }
    let mut work = ui.take_requests();
    assert_eq!(work.len(), 1);
    let done = work.pop().unwrap().run().unwrap();
    assert!(ui.input("send", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(!ui.complete(other.take_requests().pop().unwrap().run().unwrap()));
    assert!(ui.complete(done));
    assert_eq!(ui.model().completed, 1);
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.model().accepted, 2);
}

#[test]
fn startup_dispatches_before_the_first_view_and_never_on_relayout() {
    struct Startup(u8);
    impl App for Startup {
        type Action = u8;
        fn start(&mut self, cx: &mut Context<u8>) {
            assert_eq!(self.0, 0);
            cx.emit(1);
            cx.latest("startup", || 4);
        }
        fn update(&mut self, action: u8, cx: &mut Context<u8>) {
            self.0 += action;
            if action == 1 {
                cx.emit(2);
            }
        }
        fn view(&self) -> View<u8> {
            assert!(self.0 >= 3);
            label("status", self.0.to_string())
        }
    }
    let mut ui = Session::new(Startup(0), 300., 200.);
    assert_eq!(ui.node("status").unwrap().control.name(), "3");
    ui.resize(200., 300.);
    ui.set_system_dark(true);
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
    assert_eq!(ui.node("status").unwrap().control.name(), "7");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn delayed_actions_are_one_shot_and_cancelled_with_their_read_slot() {
    use std::time::Duration;
    struct Countdown(bool);
    impl App for Countdown {
        type Action = u8;
        fn update(&mut self, event: u8, cx: &mut Context<u8>) {
            match event {
                0 => cx.after("timer", Duration::from_secs(3), 1),
                1 => self.0 = true,
                _ => cx.cancel("timer"),
            }
        }
        fn view(&self) -> View<u8> {
            label("result", if self.0 { "Done" } else { "Waiting" })
        }
    }
    let mut ui = Session::new(Countdown(false), 100., 60.);
    ui.dispatch(0);
    let stale = ui.take_requests().pop().unwrap();
    ui.dispatch(0);
    assert!(stale.run().is_none());
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.dispatch(2);
    assert!(!ui.complete(late));
    assert!(!ui.model().0);
    ui.dispatch(0);
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_secs(3)));
    assert!(ui.complete(timer.run().unwrap()));
    assert!(ui.model().0);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn paragraph_layout_stays_with_its_original_utf16_run() {
    let mut text = TextBuffer::default();
    let user = Paragraph {
        right_aligned: true,
        inset: 44,
        line_height: 24,
        ..Default::default()
    };
    text.set_paragraph(Some(user));
    text.push_styled("🍋\n", TextStyle::default());
    let first = text.snapshot();
    text.set_paragraph(None);
    text.push_styled("Reply", TextStyle::default());
    let second = text.snapshot();
    assert_eq!(first.runs().len(), 1);
    assert_eq!(second.appended_since(&first), Some(5));
    let runs = second.runs();
    assert_eq!(runs[0].utf16, 0..3);
    assert!(runs[0].paragraph == Some(user));
    assert_eq!(runs[1].utf16, 3..8);
    assert!(runs[1].paragraph.is_none());
}

#[test]
fn text_actions_only_dispatch_from_the_current_document() {
    struct Document(u8);
    impl App for Document {
        type Action = u8;
        fn view(&self) -> View<u8> {
            let mut text = TextBuffer::default();
            text.push("abc🍊");
            document("text", "Document", text.snapshot())
                .text_actions([TextAction::new(3..5, "Orange", self.0 + 1)].into())
        }
        fn update(&mut self, event: u8, _: &mut Context<u8>) {
            self.0 = event;
        }
    }
    let mut ui = Session::new(Document(0), 100., 100.);
    let Control::Document { actions, .. } = &ui.node("text").unwrap().control else {
        panic!("missing document")
    };
    let first = actions[0].id();
    assert!(!ui.input("text", Input::Activate));
    assert!(ui.input("text", Input::Open(first)));
    assert!(!ui.input("text", Input::Open(first)));
    assert_eq!(ui.model().0, 1);
}

#[test]
fn captions_preserve_unicode_and_move_long_owned_text() {
    assert!(std::mem::size_of::<Caption>() <= 4 * std::mem::size_of::<usize>());
    for len in 0..=32 {
        let value = format!("{}🍊", "a".repeat(len));
        let borrowed = Caption::from(value.as_str());
        let owned = Caption::from(value.clone());
        assert_eq!(borrowed, owned);
        assert_eq!(borrowed, value.as_str());
        assert_eq!(&owned, value.as_str());
    }
    let mut long = "報告".repeat(32);
    long.reserve(512);
    let ptr = long.as_ptr();
    let caption = Caption::from(long);
    assert_eq!(caption.as_ptr(), ptr);
    assert_eq!(caption.as_str(), "報告".repeat(32));
}

#[test]
fn terminal_wheel_remainder_is_scoped_to_the_document_and_normal_text_keeps_native_scrolling() {
    struct Reader {
        page: TextSnapshot,
        lines: i32,
    }
    impl App for Reader {
        type Action = i32;
        fn view(&self) -> View<i32> {
            column([
                document("article", "Article", TextBuffer::default().snapshot()),
                document("terminal", "Terminal", self.page.clone()).on_document_scroll(17, |n| n),
                button("switch", "Switch", 0),
            ])
        }
        fn update(&mut self, n: i32, _: &mut Context<i32>) {
            if n == 0 {
                self.page = TextBuffer::default().snapshot();
            }
            self.lines += n;
        }
    }
    let mut ui = Session::new(
        Reader {
            page: TextBuffer::default().snapshot(),
            lines: 0,
        },
        500.,
        300.,
    );
    assert!(!ui.scroll_document("article", 1., false));
    assert!(!ui.scroll_document("terminal", f64::NAN, true));
    let revision = ui.revision();
    assert!(ui.scroll_document("terminal", 16., true));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input("switch", Input::Activate));
    assert!(ui.scroll_document("terminal", 1., true));
    assert_eq!(ui.model().lines, 0);
    assert!(ui.scroll_document("terminal", 16., true));
    assert_eq!(ui.model().lines, 1);
    assert!(ui.scroll_document("terminal", -3., false));
    assert_eq!(ui.model().lines, -2);
}

#[test]
fn commit_preserves_key_identity_across_reorder_replacement_and_dialogs() {
    const KEYS: [Key; 10] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
    struct Page(usize);
    impl App for Page {
        type Action = usize;
        fn view(&self) -> View<usize> {
            let mut order = KEYS;
            if self.0 > 0 {
                order.reverse();
            }
            if self.0 >= 2 {
                order[4] = "replacement";
            }
            let count = if self.0 == 4 { 3 } else { order.len() };
            column(order[..count].iter().map(|&k| button(k, k, self.0 + 1)))
        }
        fn update(&mut self, n: usize, _: &mut Context<usize>) {
            self.0 = n;
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<usize>> {
            (self.0 == 5).then(|| Dialog {
                bounds,
                body: button("j", "Close", 6),
                dismiss: 6,
            })
        }
    }
    let mut ui = Session::new(Page(0), 320., 320.);
    for step in 0..=6 {
        assert_eq!(ui.model().0, step);
        for n in ui.nodes() {
            assert!(std::ptr::eq(n, ui.node(n.key).expect("current control")));
        }
        assert!(ui.node("unknown").is_none());
        assert_eq!(ui.node("f").is_some(), step < 2);
        assert_eq!(ui.node("replacement").is_some(), matches!(step, 2 | 3 | 6));
        if step == 5 {
            assert_eq!(ui.node("j").unwrap().control.name(), "Close");
        }
        assert!(ui.input("j", Input::Activate));
    }
}

#[test]
#[should_panic(expected = "duplicate Peel control key: a")]
fn commit_rejects_a_duplicate_in_an_indexed_view() {
    struct Duplicate;
    impl App for Duplicate {
        type Action = ();
        fn view(&self) -> View<()> {
            column(["a", "b", "c", "d", "e", "f", "g", "h", "a"].map(|k| label(k, k)))
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    Session::new(Duplicate, 320., 320.);
}

#[test]
fn commit_tracks_presentation_independently_of_action_and_geometry() {
    struct State(u8);
    impl App for State {
        type Action = u8;
        fn view(&self) -> View<u8> {
            column([
                label("title", "Title"),
                button("go", "Go", self.0 + 1)
                    .enabled(self.0 != 4)
                    .control_style(ControlStyle {
                        accessibility_label: Some(
                            if self.0 < 2 { "Next" } else { "Continue" }.into(),
                        ),
                        centered: self.0 == 3,
                        ..Default::default()
                    }),
                editor("edit", "Edit", 1, "", |_| 0),
            ])
        }
        fn update(&mut self, step: u8, _: &mut Context<u8>) {
            self.0 = step;
        }
    }
    let mut ui = Session::new(State(0), 480., 320.);
    let version = |ui: &Session<State>, key| ui.node(key).unwrap().presentation_revision;
    let initial = ui.revision();
    assert_eq!(version(&ui, "go"), initial);
    assert!(ui.input("go", Input::Activate));
    assert_eq!(version(&ui, "go"), initial, "new action, same native title");
    assert!(ui.input("go", Input::Activate));
    assert_eq!(ui.model().0, 2);
    assert_eq!(version(&ui, "go"), ui.revision(), "accessibility changed");
    ui.dispatch(3);
    assert_eq!(version(&ui, "go"), ui.revision(), "style changed");
    ui.dispatch(4);
    assert_eq!(version(&ui, "go"), ui.revision(), "disabled");
    assert!(!ui.input("go", Input::Activate));
    ui.resize(640., 320.);
    assert_eq!(ui.node("go").unwrap().bounds.width, 640.);
    assert_eq!(version(&ui, "title"), initial);
    assert_eq!(
        version(&ui, "edit"),
        ui.revision(),
        "native editor still reconciles"
    );
}

#[test]
fn radio_group_arrows_select_and_wrap_without_visiting_disabled_or_hidden_buttons() {
    struct Choice(Key, usize);
    impl App for Choice {
        type Action = Key;
        fn view(&self) -> View<Key> {
            let item = |key| button(key, key, key).radio_group("mode", self.0 == key);
            row([
                item("list"),
                item("disabled").enabled(false),
                item("hidden").width(0),
                item("other").radio_group("side", false),
                item("board"),
                item("calendar"),
            ])
        }
        fn update(&mut self, key: Key, _: &mut Context<Key>) {
            self.0 = key;
            self.1 += 1;
        }
    }
    let mut ui = Session::new(Choice("list", 0), 500., 100.);
    for (from, input, to) in [
        ("list", Input::Right, "board"),
        ("board", Input::Home, "list"),
        ("list", Input::Left, "calendar"),
        ("calendar", Input::Right, "list"),
        ("list", Input::End, "calendar"),
        ("calendar", Input::Left, "board"),
        ("list", Input::Activate, "list"),
    ] {
        assert!(ui.input(from, input));
        assert_eq!(ui.take_focus(), Some(to));
        assert_eq!(ui.model().0, to);
    }
    assert!(!ui.input("disabled", Input::Left));
    assert!(!ui.input("board", Input::Up));
    assert!(ui.input("list", Input::Home));
    assert_eq!(ui.model().1, 7);
}

#[test]
fn editor_selection_validates_utf8_ranges_and_external_edits() {
    struct Model;
    impl App for Model {
        type Action = std::ops::Range<usize>;
        fn view(&self) -> View<Self::Action> {
            editor("text", "Input", 1, "🍊 Rust", |_| 0..0)
        }
        fn update(&mut self, range: Self::Action, cx: &mut Context<Self::Action>) {
            cx.focus_selection("text", range);
        }
    }
    let mut ui = Session::new(Model, 200., 80.);
    for range in [
        0..4,
        5..9,
        9..9,
        1..4,
        0..3,
        0..12,
        std::ops::Range { start: 5, end: 4 },
    ] {
        ui.dispatch(range.clone());
        let valid = "🍊 Rust".get(range.clone()).map(|_| range);
        assert_eq!(ui.take_editor_selection(), Some(("text", valid)));
        assert_eq!(ui.take_focus(), None);
    }
    let mut change = edit::TextEdit {
        range: 5..7,
        text: "Rust".into(),
        selection: 5..9,
    };
    assert!(change.transforms("🍊 rs", "🍊 Rust"));
    assert!(!change.transforms("🍊 rs!", "🍊 Rust"));
    assert!(!change.transforms("🍋 rs", "🍊 Rust"));
    assert!(!change.transforms("🍊 rs", "🍊 rust"));
    assert!(!change.transforms("🍊", "🍊 Rust"));
    change.selection = 1..3;
    assert!(!change.transforms("🍊 rs", "🍊 Rust"));
}

#[test]
fn input_style_is_shared_and_preserves_explicit_and_plain_fields() {
    struct Form(u8);

    impl App for Form {
        type Action = u8;
        fn view(&self) -> View<u8> {
            column([
                input("name", "Name", "", |_| 0),
                input("email", "Email", "", |_| 0),
                editor("note", "Notes", 1, "", |_| 0),
                column([input("panel", "Panel", "", |_| 0)]).background(Rgb(1, 2, 3)),
                input("query", "Search", "", |_| 0).plain_field(),
                input("forced", "Fixed", "", |_| 0).control_style(ControlStyle {
                    fill: Some(Rgb(2, 3, 4)),
                    ..Default::default()
                }),
            ])
        }
        fn input_style(&self, multiline: bool, background: Option<Rgb>) -> Option<ControlStyle> {
            Some(ControlStyle {
                fill: Some(background.unwrap_or(Rgb(self.0, u8::from(multiline), 0))),
                ..Default::default()
            })
        }
        fn update(&mut self, value: u8, _: &mut Context<u8>) {
            self.0 = value;
        }
    }

    let mut ui = Session::new(Form(42), 500., 400.);
    let style = |ui: &Session<Form>, key| match &ui.node(key).unwrap().control {
        Control::Field { style, .. } | Control::Editor { style, .. } => style.clone(),
        _ => unreachable!(),
    };
    let name = style(&ui, "name").unwrap();
    assert_eq!(name.fill, Some(Rgb(42, 0, 0)));
    assert!(std::rc::Rc::ptr_eq(&name, &style(&ui, "email").unwrap()));
    assert_eq!(style(&ui, "note").unwrap().fill, Some(Rgb(42, 1, 0)));
    assert_eq!(style(&ui, "panel").unwrap().fill, Some(Rgb(1, 2, 3)));
    ui.resize(550., 410.);
    assert!(std::rc::Rc::ptr_eq(&name, &style(&ui, "name").unwrap()));
    ui.dispatch(7);
    assert_eq!(style(&ui, "name").unwrap().fill, Some(Rgb(7, 0, 0)));
    assert_eq!(style(&ui, "note").unwrap().fill, Some(Rgb(7, 1, 0)));
    assert_eq!(style(&ui, "forced").unwrap().fill, Some(Rgb(2, 3, 4)));
    assert!(style(&ui, "query").is_none());
}

#[test]
fn a_named_input_keeps_the_shared_field_style() {
    struct Form;

    impl App for Form {
        type Action = ();
        fn view(&self) -> View<()> {
            input("amount", "42.00", "", |_| ()).control_style(ControlStyle {
                accessibility_label: Some("Spend amount".into()),
                tab_moves_focus: true,
                ..Default::default()
            })
        }
        fn input_style(&self, _: bool, _: Option<Rgb>) -> Option<ControlStyle> {
            Some(ControlStyle {
                radius: 7,
                fill: Some(Rgb(1, 2, 3)),
                ..Default::default()
            })
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }

    let ui = Session::new(Form, 500., 400.);
    let Control::Field {
        style: Some(style), ..
    } = &ui.node("amount").unwrap().control
    else {
        panic!("missing field style")
    };
    assert_eq!((style.radius, style.fill), (7, Some(Rgb(1, 2, 3))));
    assert_eq!(style.accessibility_label.as_deref(), Some("Spend amount"));
    assert!(style.tab_moves_focus);
}

#[test]
fn disclosure_headers_toggle_without_opening_and_never_match_search() {
    #[derive(Clone, Debug, PartialEq)]
    enum Action {
        Open(u64),
        Toggle(u64),
        Menu(u64),
        Check(u64),
    }
    struct Shelves {
        open: bool,
        log: Vec<Action>,
        active: u64,
    }
    impl Shelves {
        fn rows(&self) -> Rows {
            let menu = [RowCommand {
                key: "pin",
                label: "Pin".into(),
            }];
            let mut items = vec![
                Item::new(1, "First").context_menu(menu.clone()),
                Item::new(99, "Settled (1)")
                    .disclosure(self.open)
                    .context_menu(menu)
                    .checked(false),
            ];
            if self.open {
                items.push(Item::new(2, "Second"));
            }
            Rows::new(items).unwrap()
        }
    }
    impl App for Shelves {
        type Action = Action;
        fn view(&self) -> View<Action> {
            list_box("rows", "Threads", self.rows(), |id| {
                if id == 99 {
                    Action::Toggle(id)
                } else {
                    Action::Open(id)
                }
            })
            .on_context_menu(|id, _| Action::Menu(id))
            .on_check(|id, _| Action::Check(id))
            .active_row(self.active)
        }
        fn update(&mut self, action: Action, _: &mut Context<Action>) {
            if let Action::Toggle(_) = action {
                self.open = !self.open;
            }
            if let Action::Open(id) = action {
                self.active = id;
            }
            self.log.push(action);
        }
    }
    let rows = Shelves {
        open: false,
        log: Vec::new(),
        active: 1,
    }
    .rows();
    let header = &rows.items()[1];
    assert!(header.is_disclosure() && rows.has_disclosures());
    assert!(header.commands.is_none() && header.checked.is_none());
    assert_eq!(header.primary_text(), "Settled (1)  ▸");
    let mut search = rows.searchable(|t| t.to_lowercase(), |item| item.label.to_string());
    assert!(search.set_query("settled"));
    assert!(search.rows().items().is_empty());
    assert!(search.set_query("first"));
    assert_eq!(search.rows().items().len(), 1);

    let mut ui = Session::new(
        Shelves {
            open: false,
            log: Vec::new(),
            active: 1,
        },
        320.,
        200.,
    );
    let selected = |ui: &Session<Shelves>| ui.node("rows").unwrap().selected;
    assert_eq!(selected(&ui), Some(1));
    assert!(ui.input("rows", Input::Down));
    assert_eq!(selected(&ui), Some(1), "arrow keys skip headers");
    let list_rows = |ui: &Session<Shelves>| match &ui.node("rows").unwrap().control {
        peel::Control::List { rows, .. } => rows.clone(),
        _ => unreachable!("a list"),
    };
    assert_eq!(list_rows(&ui).next_header(Some(0), false), Some(99));
    assert_eq!(list_rows(&ui).next_header(Some(1), false), None);
    assert_eq!(list_rows(&ui).next_header(Some(0), true), None);
    assert!(
        ui.input("rows", Input::Select(99)),
        "Tab reaches the header"
    );
    assert_eq!(selected(&ui), Some(99));
    assert!(ui.input("rows", Input::Activate));
    assert!(ui.model().open);
    assert_eq!(selected(&ui), Some(99), "Return keeps the header");
    assert!(ui.input("rows", Input::Down));
    assert_eq!(selected(&ui), Some(2));
    assert!(ui.input("rows", Input::Up));
    assert_eq!(selected(&ui), Some(1), "Up skips the open header");
    assert!(ui.input("rows", Input::Up));
    assert_eq!(selected(&ui), Some(1));
    assert!(ui.input("rows", Input::Select(99)));
    assert!(ui.input("rows", Input::ToggleCheck));
    assert!(!ui.model().open);
    assert_eq!(selected(&ui), Some(99));
    assert!(!ui.input("rows", Input::ContextMenu(99, "pin")));
    assert!(!ui.input("rows", Input::Check(99, true)));
    assert!(!ui.input("rows", Input::DoubleClick(99)));
    assert!(!ui.input("rows", Input::EditRow));
    assert!(ui.input("rows", Input::Open(99)));
    assert!(ui.model().open);
    assert_eq!(selected(&ui), Some(1), "a click leaves the active row");
    assert_eq!(
        ui.model().log,
        [Action::Toggle(99), Action::Toggle(99), Action::Toggle(99)]
    );
    assert!(ui.input("rows", Input::Open(2)));
    assert_eq!(ui.model().log.last(), Some(&Action::Open(2)));
}

#[test]
fn editor_cursor_only_reads_opted_in_matching_snapshots() {
    #[derive(Default)]
    struct Cursor(Vec<usize>);
    impl App for Cursor {
        type Action = usize;
        fn view(&self) -> View<Self::Action> {
            column([
                editor("ordinary", "Input", 1, "🍊 Rust", |_| 0),
                editor("tracked", "Source", 2, "🍊 Rust", |_| 0).on_cursor(|start| start),
            ])
        }
        fn update(&mut self, start: usize, _: &mut Context<usize>) {
            self.0.push(start);
        }
    }
    let mut ui = Session::new(Cursor::default(), 240., 120.);
    assert!(
        !ui.input_with_selection("ordinary", Input::EditorCursor, |_| panic!(
            "ordinary editor cannot request a selection"
        ))
    );
    for invalid in [
        None,
        Some(("🍊 Rust".into(), 1..3)),
        Some(("🍋 Rust".into(), 4..4)),
    ] {
        assert!(!ui.input_with_selection("tracked", Input::EditorCursor, |_| invalid));
    }
    assert!(ui.model().0.is_empty());
    assert!(
        ui.input_with_selection("tracked", Input::EditorCursor, |key| {
            assert_eq!(key, "tracked");
            Some(("🍊 Rust".into(), 5..9))
        })
    );
    assert_eq!(ui.model().0, vec![5]);
}
