use super::*;
use peel::{button, column, input, list_box, App, Context, Item, Rows, View};

pub(crate) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--field-refresh")
}

pub(crate) fn run() -> std::io::Result<()> {
    peel::run("Peel checks", 390, 844, Demo::default())
}

#[derive(Default)]
struct Demo {
    query: String,
    moved: bool,
}

#[derive(Clone)]
enum Action {
    Edit(String),
    Change,
    Updated,
}

impl App for Demo {
    type Action = Action;
    fn view(&self) -> View<Action> {
        let mut items = (0..40)
            .map(|i| Item::new(i, format!("Result {i}")))
            .collect::<Vec<_>>();
        if self.moved {
            items.rotate_left(1);
        }
        let rows = Rows::new(items).expect("unique rows");
        column([
            input("query", "Query", &self.query, Action::Edit).navigates("matches"),
            button("update", "Refresh", Action::Change),
            list_box("matches", "Matches", rows.clone(), |_| unreachable!())
                .active_row(0)
                .height(88),
            list_box("other", "Other", rows, |_| unreachable!())
                .active_row(0)
                .height(88),
        ])
    }
    fn update(&mut self, event: Action, cx: &mut Context<Action>) {
        match event {
            Action::Edit(value) => self.query = value,
            Action::Change => cx.latest("swap", || Action::Updated),
            Action::Updated => {
                self.moved = !self.moved;
                cx.keep_selection("matches");
                cx.keep_selection("other");
            }
        }
    }
}

pub(crate) fn check(root: &UIView) -> Option<&'static str> {
    thread_local! {static STEP:Cell<u8>=const {Cell::new(0)};}
    let field = control(root, "query")?.downcast::<UITextField>().ok()?;
    let table = |key| {
        control(root, key)
            .expect("mounted list")
            .downcast::<UITableView>()
            .expect("table")
    };
    let results = table("matches");
    let other = table("other");
    results.layoutIfNeeded();
    other.layoutIfNeeded();
    let step = STEP.get();
    let path = results.indexPathForSelectedRow()?;
    let expected = if step < 2 || step == 3 { 0 } else { 39 };
    if path.row() != expected {
        return None;
    }
    assert_eq!(other.indexPathForSelectedRow()?.row(), expected);
    assert!(other.contentOffset().y.abs() < 1.);
    if step > 0 {
        assert!(field.isFirstResponder());
    }
    let scroll = |y| {
        let mut offset = results.contentOffset();
        offset.y = y;
        results.setContentOffset(offset);
        results.layoutIfNeeded();
    };
    match step {
        0 => assert!(field.becomeFirstResponder()),
        1 => {
            let text = NSString::from_str("かな");
            field.setMarkedText_selectedRange(Some(&text), NSRange::new(text.length(), 0));
            assert!(field.markedTextRange().is_some());
            press(root, "update");
        }
        2 => {
            assert!(field.markedTextRange().is_some());
            assert!(
                results.contentOffset().y.abs() < 1.,
                "moved during composition"
            );
            field.unmarkText();
            scroll(176.);
            press(root, "update");
        }
        3 => {
            assert!(
                (results.contentOffset().y - 176.).abs() < 1.,
                "lost manual offset"
            );
            scroll(0.);
            press(root, "update");
        }
        _ => {
            let frame = results.rectForRowAtIndexPath(&path);
            let bottom = frame.origin.y + frame.size.height - results.bounds().origin.y;
            assert!(
                bottom > 0. && bottom <= results.bounds().size.height + 1.,
                "moved selection is offscreen"
            );
            println!("FIELD_REFRESH selected=39 composition=true manual_offset=176 other_offset=0");
            return Some("field-refresh");
        }
    }
    STEP.set(step + 1);
    None
}
