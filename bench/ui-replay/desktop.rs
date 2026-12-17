mod trace;

use super::{frame, Input};
use crate::input::{Enter, InputState};
use gpui::prelude::*;
use gpui::{
    accesskit::Node, div, px, size, App, Context, Element, Entity, Focusable, Role, TestAppContext,
    Window,
};
use trace::{Field, Step};

struct Form([Entity<InputState>; 2]);

impl Form {
    fn fields(&self) -> [Input; 2] {
        [
            Input::new(&self.0[0]).aria_label("Conversation"),
            Input::new(&self.0[1]).aria_label("Draft"),
        ]
    }

    fn snapshot(&self, window: &mut Window, cx: &mut App) -> [Field; 2] {
        self.fields().map(|field| {
            let element = frame("field".into(), &field.state, &field.chrome, window, cx);
            assert_eq!(element.a11y_role(), Some(Role::TextInput));
            let mut node = Node::new(Role::TextInput);
            element.write_a11y_info(&mut node);
            let state = field.state.read(cx);
            Field {
                name: node.label().unwrap_or_default().into(),
                value: node.value().unwrap_or_default().into(),
                selection: state.selected_range(),
                focused: state.focus_handle(cx).is_focused(window),
            }
        })
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .on_action(cx.listener(|form, _: &Enter, window, cx| {
                form.0[1].update(cx, |field, cx| field.focus(window, cx));
            }))
            .children(self.fields())
    }
}

#[gpui::test]
fn interaction_replay(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (form, cx) = cx.add_window_view(|window, cx| {
        let query = cx.new(|cx| InputState::new(window, cx));
        let draft = cx.new(|cx| InputState::new(window, cx));
        Form([query, draft])
    });
    cx.simulate_resize(size(px(420.), px(220.)));
    trace::replay(|step| {
        match step {
            Step::Start => cx.update(|window, cx| {
                let query = form.read(cx).0[0].clone();
                query.update(cx, |field, cx| field.focus(window, cx));
            }),
            Step::Type(text) => cx.simulate_input(text),
            Step::ShiftLeft => cx.simulate_keystrokes("shift-left"),
            Step::Enter => cx.simulate_keystrokes("enter"),
        }
        cx.run_until_parked();
        cx.update(|window, cx| form.update(cx, |form, cx| form.snapshot(window, cx)))
    });
}
