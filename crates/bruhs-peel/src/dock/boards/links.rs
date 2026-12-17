use super::board::{BoardError, BoardInput, BoardLink, BoardResult};
use peel::{Item, Rows};

pub(super) fn selected(input: &BoardInput) -> Vec<BoardLink> {
    let shapes = &input.editor.document().shapes;
    input
        .editor
        .selection
        .iter()
        .filter_map(|id| shapes.get(id))
        .flat_map(|shape| shape.links.iter().cloned())
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File = 1,
    Thread,
    Task,
    PullRequest,
    Meeting,
    Person,
    Document,
}

impl Kind {
    const ALL: [Self; 7] = [
        Self::File,
        Self::Thread,
        Self::Task,
        Self::PullRequest,
        Self::Meeting,
        Self::Person,
        Self::Document,
    ];

    pub(super) fn from_id(id: u64) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u64 == id)
    }

    pub(super) fn rows(self) -> Rows {
        Rows::new(
            Self::ALL
                .into_iter()
                .map(|kind| Item::new(kind as u64, kind.labels().0).checked(self == kind)),
        )
        .expect("unique link types")
    }

    pub(super) fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::File => ("File", "Project path, e.g. src/main.rs:10-24"),
            Self::Thread => ("Thread", "Thread ID"),
            Self::Task => ("Task", "Task ID"),
            Self::PullRequest => ("Pull request", "HTTPS pull request URL"),
            Self::Meeting => ("Meeting", "Meeting ID"),
            Self::Person => ("Person", "Person ID"),
            Self::Document => ("Document", "Document ID"),
        }
    }

    pub(super) fn parse(self, value: &str) -> BoardResult<BoardLink> {
        let id = value.trim();
        let link = match self {
            Self::File => {
                let (path, lines) = id.rsplit_once(':').unwrap_or((id, "1"));
                let (start, end) = lines.split_once('-').unwrap_or((lines, lines));
                let line = |n: &str| {
                    n.parse::<u32>()
                        .map_err(|_| BoardError::Invalid("Use path:10-24 for a file link.".into()))
                };
                BoardLink::File {
                    path: path.into(),
                    start_line: line(start)?,
                    end_line: line(end)?,
                }
            }
            Self::Thread => BoardLink::Thread { id: id.into() },
            Self::Task => BoardLink::Task { id: id.into() },
            Self::PullRequest => BoardLink::PullRequest { url: id.into() },
            Self::Meeting => BoardLink::Meeting { id: id.into() },
            Self::Person => BoardLink::Person { id: id.into() },
            Self::Document => BoardLink::Document { id: id.into() },
        };
        link.validate()?;
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::super::board::{BoardDocument, BoardEditor, Point, ShapeKind};
    use super::*;

    #[test]
    fn file_links_accept_project_paths_and_optional_ordered_line_ranges() {
        for (text, start_line, end_line) in [
            (" src/main.rs ", 1, 1),
            ("src/main.rs:8", 8, 8),
            ("src/main.rs:10-24", 10, 24),
        ] {
            assert_eq!(
                Kind::File.parse(text).unwrap(),
                BoardLink::File {
                    path: "src/main.rs".into(),
                    start_line,
                    end_line
                }
            );
        }
        for text in [
            "",
            "/abs",
            "../outside",
            "lib.rs:0",
            "file:9-5",
            "file:4-",
            "file:4294967296",
            "file:x",
        ] {
            assert!(Kind::File.parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn routing_tracks_selection_and_link_order_without_including_unselected_shapes() {
        let board = BoardDocument::empty(
            bruhs_models::Uuid::new_v4().to_string(),
            "/fixture".into(),
            "Links".into(),
            1,
        );
        let mut input = BoardInput::new(BoardEditor::new(board).unwrap());
        let first = input
            .editor
            .add_node(ShapeKind::Note, Point::new(8., 8.), String::new(), 2)
            .unwrap();
        let task = Kind::Task.parse("1").unwrap();
        let file = Kind::File.parse("src/main.rs").unwrap();
        input.editor.link(task.clone(), 3).unwrap();
        input.editor.link(file.clone(), 4).unwrap();
        input
            .editor
            .add_node(ShapeKind::Note, Point::new(328., 8.), String::new(), 5)
            .unwrap();
        assert!(selected(&input).is_empty());
        input.editor.selection.insert(first);
        assert_eq!(selected(&input), [task, file]);
        input.editor.selection.clear();
        assert!(selected(&input).is_empty());
    }
}
