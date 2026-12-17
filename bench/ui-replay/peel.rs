mod trace;

use peel::edit::{EditCore, EditKind};
use peel::{
    button, column, document, input, App, Context, Control, Input, Role, Session, TextBuffer, View,
};
use std::time::Duration;
use trace::{Field, Step};

#[derive(Default)]
struct Form {
    query: String,
    draft: String,
}

#[derive(Clone)]
enum Edit {
    Query(String),
    Draft(String),
    Open,
}

impl App for Form {
    type Action = Edit;
    fn view(&self) -> View<Edit> {
        column([
            input("query", "Conversation", &self.query, Edit::Query).on_submit(Edit::Open),
            input("draft", "Draft", &self.draft, Edit::Draft),
        ])
    }

    fn update(&mut self, action: Edit, cx: &mut Context<Edit>) {
        match action {
            Edit::Query(value) => self.query = value,
            Edit::Draft(value) => self.draft = value,
            Edit::Open => cx.focus("draft"),
        }
    }
}

#[test]
fn interaction_replay() {
    let mut ui = Session::new(Form::default(), 420., 220.);
    let mut focus = "query";
    let mut editors = [
        ("query", EditCore::default()),
        ("draft", EditCore::default()),
    ];
    trace::replay(|step| {
        let (_, editor) = editors.iter_mut().find(|(key, _)| *key == focus).unwrap();
        match step {
            Step::Start => (),
            Step::Type(text) => {
                editor.replace(editor.selection.range(), text, EditKind::Other);
                assert!(ui.input(focus, Input::Edit(editor.text.clone())));
            }
            Step::ShiftLeft => {
                editor.selection.head = editor.prev_char(editor.selection.head);
            }
            Step::Enter => assert!(ui.input(focus, Input::Activate)),
        }
        if let Some(key) = ui.take_focus() {
            focus = key;
        }
        editors.each_ref().map(|(key, editor)| {
            let control = &ui.node(key).unwrap().control;
            assert_eq!(control.role(), Role::Field);
            let Control::Field { value, .. } = control else {
                unreachable!()
            };
            Field {
                name: control.name().into(),
                value: value.clone(),
                selection: editor.selection.range(),
                focused: focus == *key,
            }
        })
    });
}

#[derive(Default)]
struct Reply {
    text: TextBuffer,
    offset: i32,
    reads: usize,
}

#[derive(Clone)]
enum Action {
    Start,
    Stop,
    Read,
    Chunk(String),
    Scroll(i32),
}

const INTERVAL: Duration = Duration::from_millis(20);

impl App for Reply {
    type Action = Action;
    fn view(&self) -> View<Action> {
        column([
            document("reply", "Reply", self.text.snapshot()).on_document_scroll(16, Action::Scroll),
            button("start", "Stream", Action::Start),
            button("stop", "Stop", Action::Stop),
        ])
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Start => cx.after("stream", INTERVAL, Action::Read),
            Action::Stop => cx.cancel("stream"),
            Action::Read => {
                self.reads += 1;
                let sequence = self.reads;
                cx.latest("stream", move || {
                    Action::Chunk(format!("line {sequence}\n"))
                });
            }
            Action::Chunk(chunk) => {
                self.text.push(&chunk);
                cx.after("stream", INTERVAL, Action::Read);
            }
            Action::Scroll(lines) => self.offset += lines,
        }
    }
}

struct Clock<A> {
    now: Duration,
    timers: Vec<(Duration, peel::Request<A>)>,
}

impl<A> Clock<A> {
    fn advance<M: App<Action = A>>(&mut self, ui: &mut Session<M>, elapsed: Duration) {
        for request in ui.take_requests() {
            let deadline = self.now + request.delay().expect("finish the worker before advancing");
            self.timers.push((deadline, request));
        }
        self.now += elapsed;
        self.timers.sort_by_key(|(deadline, _)| *deadline);
        let ready = self
            .timers
            .partition_point(|(deadline, _)| *deadline <= self.now);
        for (_, timer) in self.timers.drain(..ready) {
            if let Some(result) = timer.run() {
                assert!(ui.complete(result));
            }
        }
    }
}

fn finish(ui: &mut Session<Reply>) -> peel::Completion<Action> {
    let [worker] = ui
        .take_requests()
        .try_into()
        .unwrap_or_else(|_| panic!("expected one worker"));
    assert_eq!(worker.delay(), None);
    worker.run().expect("live background read")
}

fn snapshot(ui: &Session<Reply>) -> (String, i32) {
    let node = ui
        .find(Role::Document, "Reply")
        .expect("accessible Reply document");
    let Control::Document { text, .. } = &node.control else {
        unreachable!()
    };
    (text.text(), ui.model().offset)
}

#[test]
fn interaction_replay_stream() {
    let mut ui = Session::new(Reply::default(), 420., 220.);
    let mut clock = Clock {
        now: Duration::ZERO,
        timers: Vec::new(),
    };
    assert!(ui.input("start", Input::Activate));
    clock.advance(&mut ui, Duration::from_millis(19));
    assert!(ui.take_requests().is_empty());
    clock.advance(&mut ui, Duration::from_millis(1));
    let first = finish(&mut ui);
    assert_eq!(
        snapshot(&ui),
        (String::new(), 0),
        "worker finished before delivery"
    );
    assert!(ui.complete(first));
    assert!(ui.scroll_document("reply", 8., true));
    assert_eq!(snapshot(&ui), ("line 1\n".into(), 0), "half a line");
    clock.advance(&mut ui, INTERVAL);
    let next = finish(&mut ui);
    assert!(ui.complete(next));
    assert!(ui.scroll_document("reply", 8., true));
    assert_eq!(
        snapshot(&ui),
        ("line 1\nline 2\n".into(), 1),
        "scroll remainder across append"
    );
    clock.advance(&mut ui, INTERVAL);
    let stale = finish(&mut ui);
    assert!(ui.input("stop", Input::Activate));
    assert!(ui.input("start", Input::Activate));
    clock.advance(&mut ui, INTERVAL);
    let live = finish(&mut ui);
    let before = snapshot(&ui);
    assert!(
        !ui.complete(stale),
        "cancelled read reached the restarted stream"
    );
    assert_eq!(snapshot(&ui), before, "late chunk changed the reply");
    assert!(ui.complete(live));
    assert_eq!(
        snapshot(&ui),
        ("line 1\nline 2\nline 4\n".into(), 1),
        "restarted stream"
    );
    clock.advance(&mut ui, Duration::from_millis(1));
    assert!(ui.input("stop", Input::Activate));
    clock.advance(&mut ui, INTERVAL);
    assert!(
        ui.take_requests().is_empty(),
        "cancelled timer started a worker"
    );
}
