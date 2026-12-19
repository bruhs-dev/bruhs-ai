use super::super::*;

struct Shelves {
    moves: Vec<(u64, RowSpot)>,
    rows: Rows,
}

impl App for Shelves {
    type Action = (u64, RowSpot);
    fn view(&self) -> View<Self::Action> {
        column([list_box("threads", "Threads", self.rows.clone(), |id| {
            (id, RowSpot { id, after: false })
        })
        .movable_rows()])
    }
    fn move_row(&self, list: Key, id: u64, spot: RowSpot) -> Option<RowMove<Self::Action>> {
        (list == "threads" && spot.id != id && spot.id != 3).then_some(RowMove {
            action: (id, spot),
            badge: (spot.id == 9).then_some("Settle"),
        })
    }
    fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
        self.moves.push(action);
    }
}

fn session() -> Session<Shelves> {
    let rows = Rows::new([
        Item::new(1, "First"),
        Item::new(2, "Second"),
        Item::new(3, "Locked"),
        Item::new(9, "Settled (1)").disclosure(false),
    ])
    .expect("unique rows");
    Session::new(
        Shelves {
            moves: Vec::new(),
            rows,
        },
        300.,
        300.,
    )
}

#[test]
fn a_movable_list_takes_its_own_rows_at_the_spot_the_app_accepts() {
    use RowPointer::*;
    let mut ui = session();
    let below_second = RowSpot { id: 2, after: true };
    assert!(ui.row_pointer(Press("threads", 1, 20., 10.)));
    assert!(!ui.row_pointer(MoveOver(21., 11., Some(below_second))));
    assert_eq!(ui.row_move_spot(), None, "a short wiggle is still a click");
    assert!(ui.row_pointer(MoveOver(20., 60., Some(below_second))));
    assert_eq!(ui.row_move_spot(), Some(("threads", below_second)));
    assert_eq!(ui.row_drop_target(), None, "no other list is involved");
    assert_eq!(ui.row_preview().unwrap().badge, None);
    let locked = RowSpot {
        id: 3,
        after: false,
    };
    assert!(ui.row_pointer(MoveOver(20., 80., Some(locked))));
    assert_eq!(ui.row_move_spot(), None, "the app refused that spot");
    let header = RowSpot {
        id: 9,
        after: false,
    };
    assert!(ui.row_pointer(MoveOver(20., 100., Some(header))));
    assert_eq!(ui.row_preview().unwrap().badge, Some("Settle"));
    assert!(ui.row_pointer(ReleaseOver(20., 100., Some(header))));
    assert_eq!(ui.model().moves, [(1, header)]);
    assert_eq!(ui.row_move_spot(), None);
    assert!(ui.row_preview().is_none());
}

#[test]
fn a_refused_cancelled_or_plain_release_moves_nothing() {
    use RowPointer::*;
    let mut ui = session();
    let spot = RowSpot {
        id: 2,
        after: false,
    };
    assert!(ui.row_pointer(Press("threads", 1, 20., 10.)));
    assert!(ui.row_pointer(MoveOver(20., 60., Some(spot))));
    assert!(ui.row_pointer(Cancel));
    assert_eq!(ui.row_move_spot(), None);
    assert!(ui.row_pointer(ReleaseOver(20., 60., Some(spot))));
    assert!(ui.row_pointer(Press("threads", 1, 20., 10.)));
    assert!(ui.row_pointer(Move(20., 60.)));
    assert!(ui.row_pointer(Release(20., 60.)));
    assert!(ui.row_pointer(Press("threads", 1, 20., 10.)));
    assert!(ui.row_pointer(MoveOver(20., 60., Some(RowSpot { id: 1, after: true }))));
    assert!(ui.row_pointer(ReleaseOver(20., 60., Some(RowSpot { id: 1, after: true }))));
    assert!(ui.model().moves.is_empty());
}

#[test]
fn home_and_end_skip_section_headers() {
    let mut ui = session();
    assert!(ui.input("threads", Input::End));
    assert_eq!(ui.node("threads").unwrap().selected, Some(3));
    assert!(ui.input("threads", Input::Home));
    assert_eq!(ui.node("threads").unwrap().selected, Some(1));
    assert!(ui.model().moves.is_empty(), "Home and End only select");
}
