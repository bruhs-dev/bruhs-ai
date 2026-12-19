use peel::*;
use std::ops::Range;

struct Draft(Vec<Range<usize>>);

impl App for Draft {
    type Action = Range<usize>;
    fn view(&self) -> View<Self::Action> {
        editor("draft", "Draft", 1, "hello", |_| 0..0)
    }
    fn shortcut_press(
        &self,
        key: Shortcut,
        focus: Option<ShortcutFocus>,
        selection: &dyn Fn(Key) -> Option<Range<usize>>,
    ) -> Option<ShortcutPress<Self::Action>> {
        let paste = Shortcut::character('v', false, false);
        (key == paste && focus.is_some_and(|f| f.key == "draft"))
            .then(|| selection("draft"))
            .flatten()
            .map(ShortcutPress::Action)
    }
    fn update(&mut self, range: Self::Action, _: &mut Context<Self::Action>) {
        self.0.push(range);
    }
}

#[test]
fn menu_paste_reaches_the_app_as_the_primary_v_chord_with_the_native_selection() {
    let mut ui = Session::new(Draft(Vec::new()), 320., 100.);
    let native = |_| Some(("hello".to_owned(), 1..3));
    assert!(ui.paste_command(Some("draft"), native));
    assert_eq!(ui.model().0, vec![1..3usize; 1]);
}

#[test]
fn menu_paste_falls_back_to_native_paste_without_focus_or_with_a_stale_selection() {
    let mut ui = Session::new(Draft(Vec::new()), 320., 100.);
    assert!(!ui.paste_command(None, |_| Some(("hello".to_owned(), 0..0))));
    assert!(!ui.paste_command(Some("draft"), |_| Some(("stale".to_owned(), 0..0))));
    assert!(!ui.paste_command(Some("draft"), |_| Some(("hello".to_owned(), 0..9))));
    assert!(ui.model().0.is_empty());
}
