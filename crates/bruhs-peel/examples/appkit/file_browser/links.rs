use super::{control, enter, find_control, press, send_key, Mod, NSTableView, Tree};
use bruhs_models::whiteboard::{
    BoardDocument, BoardLink, BoardSummary, PortableBoard, Rect, Shape, ShapeKind,
};
use bruhs_peel::chat::{BoardStorage, OpenedBoard};
use objc2_app_kit::NSWindow;
use std::sync::Arc;

const ID: &str = "00000000-0000-4000-8000-000000000003";

fn data(project: &str) -> BoardDocument {
    let mut board = BoardDocument::empty(ID.into(), project.into(), "Source links".into(), 1);
    let mut shape = Shape::node(
        "code".into(),
        ShapeKind::Rectangle,
        Rect::new(0., 0., 160., 90.),
        0,
        "Open guide".into(),
    );
    shape.links.push(BoardLink::File {
        path: "src/guide.rs".into(),
        start_line: 88,
        end_line: 89,
    });
    board.shapes.insert("code".into(), shape);
    board.validate().expect("reader board");
    board
}

impl BoardStorage for Tree {
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        Ok(vec![data(project).summary()])
    }
    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String> {
        assert_eq!(id, ID);
        Ok(OpenedBoard {
            data: Arc::new(PortableBoard {
                board: data(project),
                payloads: Default::default(),
            }),
            writer: None,
        })
    }
    fn create(&self, _: &str, _: PortableBoard) -> Result<OpenedBoard, String> {
        unreachable!()
    }
}

pub(super) fn launch(w: &NSWindow) {
    press(w, "apps");
    let apps = control(w, "apps-list")
        .downcast::<NSTableView>()
        .expect("apps");
    let row = (0..apps.numberOfRows())
        .find(|i| crate::creation::row_name(&apps, *i).contains("Whiteboard"))
        .expect("Whiteboard");
    for _ in 0..apps.numberOfRows() {
        if apps.selectedRow() == row {
            break;
        }
        send_key(w, "\u{f701}", 125, Mod::Function);
    }
    assert_eq!(apps.selectedRow(), row);
    enter(w);
}

pub(super) fn follow(w: &NSWindow) {
    let surface = control(w, "board-surface");
    assert!(w.makeFirstResponder(Some(&surface)));
    send_key(w, "a", 0, Mod::Command);
    assert!(
        find_control(w, "board-links").is_some(),
        "The shape exposes its file link"
    );
    press(w, "board-links");
    let links = control(w, "board-link-list")
        .downcast::<NSTableView>()
        .expect("links");
    assert_eq!(links.numberOfRows(), 1);
    assert!(w.makeFirstResponder(Some(&links)));
    send_key(w, "\u{f729}", 115, Mod::Function);
    assert_eq!(links.selectedRow(), 0);
    enter(w);
}
