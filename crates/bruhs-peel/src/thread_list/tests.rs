use crate::{snapshot, Action, Sidebar};
use bruhs_models::EpochMs;
use peel::{RowPointer, RowSpot, Session};

fn sidebar(working_section: bool) -> Session<Sidebar> {
    let thread = |id: &str, at: u64, extra: serde_json::Value| {
        let mut thread = serde_json::json!({
            "id": id, "title": id, "project_name": "", "updated_at_ms": at,
            "messages": [],
        });
        thread
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        thread
    };
    let snapshot = serde_json::json!({
        "sidebar_working_section": working_section,
        "threads": [
            thread("p1", 4_102_444_800_000, serde_json::json!({"pinned": true, "pin_rank": 0})),
            thread("p2", 4_102_444_700_000, serde_json::json!({"pinned": true, "pin_rank": 1})),
            thread("a", 4_102_444_600_000, serde_json::json!({})),
            thread("b", 4_102_444_500_000, serde_json::json!({})),
            thread("c", 4_102_444_400_000, serde_json::json!({})),
            thread("z", 4_102_444_300_000, serde_json::json!({"snoozed_until_ms": 4_200_000_000_000_u64})),
            thread("s", 4_102_444_200_000, serde_json::json!({"settled": true})),
        ],
        "active_thread_id": "a",
    });
    let model = snapshot::decode(&serde_json::to_vec(&snapshot).unwrap(), EpochMs::now()).unwrap();
    Session::new(model, 1280., 640.)
}

fn key(ui: &Session<Sidebar>, id: &str) -> u64 {
    ui.model().threads[id].key
}

fn spot(ui: &Session<Sidebar>, id: &str, after: bool) -> RowSpot {
    RowSpot {
        id: key(ui, id),
        after,
    }
}

fn drop_on(ui: &mut Session<Sidebar>, id: &str, spot: RowSpot) -> Option<&'static str> {
    let accepted = ui.model().thread_move(key(ui, id), spot)?;
    let badge = accepted.badge;
    ui.dispatch(accepted.action);
    Some(badge.unwrap_or("Move"))
}

fn order(ui: &Session<Sidebar>) -> (Vec<String>, Vec<String>) {
    let groups = &ui.model().groups;
    (groups.pinned.clone(), groups.active.clone())
}

#[test]
fn dragging_a_card_reorders_its_shelf_and_saves_ranks_like_gpui() {
    let mut ui = sidebar(false);
    let to = spot(&ui, "a", false);
    assert_eq!(drop_on(&mut ui, "c", to), Some("Move"));
    assert_eq!(order(&ui).1, ["c", "a", "b"]);
    let ranks: Vec<_> = ["c", "a", "b"]
        .map(|id| ui.model().threads[id].shelf.active_rank)
        .into();
    assert_eq!(ranks, [Some(0), Some(1), Some(2)]);
    let below_last = spot(&ui, "p2", true);
    assert_eq!(drop_on(&mut ui, "b", below_last), Some("Pin"));
    assert_eq!(
        order(&ui),
        (
            vec!["p1".into(), "p2".into(), "b".into()],
            vec!["c".into(), "a".into()]
        )
    );
    assert!(ui.model().threads["b"].shelf.pinned);
    let top = spot(&ui, "c", false);
    assert_eq!(drop_on(&mut ui, "p1", top), Some("Unpin"));
    assert!(!ui.model().threads["p1"].shelf.pinned);
    assert_eq!(order(&ui).1, ["p1", "c", "a"]);
    assert_eq!(
        ui.model().undo_shelf.as_ref().map(|undo| undo.message),
        Some("Thread unpinned")
    );
    ui.dispatch(Action::UndoShelf);
    assert!(
        ui.model().threads["p1"].shelf.pinned,
        "unpinning by drag undoes"
    );
}

#[test]
fn drops_follow_gpui_shelf_rules() {
    let mut ui = sidebar(true);
    let to = spot(&ui, "a", false);
    assert!(
        ui.model().thread_move(key(&ui, "c"), to).is_none(),
        "the Working section turns active reordering off"
    );
    let snoozed = spot(&ui, "z", false);
    assert!(
        ui.model().thread_move(key(&ui, "a"), snoozed).is_none(),
        "nothing is snoozed by hand"
    );
    let header = RowSpot {
        id: crate::folds::SNOOZED,
        after: false,
    };
    assert!(ui.model().thread_move(key(&ui, "a"), header).is_none());
    assert_eq!(drop_on(&mut ui, "z", to), Some("Wake"));
    assert_eq!(ui.model().threads["z"].shelf.snoozed_until_ms, None);
    let settled = RowSpot {
        id: crate::folds::SETTLED,
        after: false,
    };
    assert_eq!(drop_on(&mut ui, "b", settled), Some("Settle"));
    assert!(ui.model().groups.settled.iter().any(|id| id == "b"));
    let into_active = spot(&ui, "a", true);
    assert_eq!(drop_on(&mut ui, "s", into_active), Some("Un-settle"));
    assert!(!ui.model().threads["s"].shelf.settled);
    let pinned = spot(&ui, "p1", false);
    assert_eq!(drop_on(&mut ui, "b", pinned), Some("Pin"));
    assert_eq!(order(&ui).0[0], "b");
    ui.dispatch(Action::Search("p".into()));
    assert!(
        ui.model().thread_move(key(&ui, "a"), pinned).is_none(),
        "a filtered list can't be arranged"
    );
}

#[test]
fn the_thread_list_moves_rows_through_the_framework_drag() {
    let mut ui = sidebar(false);
    let bounds = ui.node("threads").unwrap().bounds;
    let (x, y) = (bounds.x + 40., bounds.y + 20.);
    let to = spot(&ui, "a", false);
    assert!(ui.row_pointer(RowPointer::Press("threads", key(&ui, "c"), x, y)));
    assert!(ui.row_pointer(RowPointer::MoveOver(x, y + 60., Some(to))));
    assert_eq!(ui.row_move_spot(), Some(("threads", to)));
    assert!(ui.row_pointer(RowPointer::ReleaseOver(x, y + 60., Some(to))));
    assert_eq!(order(&ui).1, ["c", "a", "b"]);
}

#[test]
fn home_and_end_reach_the_first_and_last_thread_past_fold_headers() {
    let mut ui = sidebar(false);
    assert!(ui.input("threads", peel::Input::End));
    assert_eq!(
        ui.node("threads").unwrap().selected,
        Some(key(&ui, "c")),
        "closed folds hide their threads"
    );
    if !ui.model().folds.settled {
        ui.dispatch(Action::Open(crate::folds::SETTLED));
    }
    assert!(ui.input("threads", peel::Input::End));
    assert_eq!(ui.node("threads").unwrap().selected, Some(key(&ui, "s")));
    assert!(ui.input("threads", peel::Input::Home));
    assert_eq!(ui.node("threads").unwrap().selected, Some(key(&ui, "p1")));
}

#[test]
fn the_header_title_renames_on_a_double_click_or_the_pen_like_gpui() {
    use peel::Input;
    let mut ui = sidebar(false);
    let open = ui.model().current.clone();
    let title = ui.node("title").unwrap().bounds;
    let (x, y) = (title.x + 4., title.y + title.height / 2.);
    assert!(
        !ui.revealed("rename-title"),
        "the pen waits for the pointer"
    );
    assert!(ui.hover_at(Some((x, y))));
    assert!(ui.revealed("rename-title"));
    let details = ui.node("details-toggle").unwrap().bounds;
    ui.hover_at(Some((details.x + 4., details.y + 4.)));
    assert!(ui.revealed("rename-title"), "anywhere along the header");
    assert!(ui.hover_at(None));
    ui.set_focus(Some("rename-title"));
    assert!(ui.revealed("rename-title"), "keyboard focus shows the pen");
    ui.set_focus(None);
    ui.take_focus();
    assert!(ui.double_click_at(x, y));
    assert!(ui.node("title").is_none());
    assert_eq!(ui.take_focus(), Some("title-rename"));
    assert_eq!(
        ui.node("title-rename").unwrap().control.name(),
        "Thread title"
    );
    assert!(ui.node("rename").is_none(), "the sidebar keeps its cards");
    assert!(ui.input("title-rename", Input::Edit("Typed".into())));
    assert!(ui.input("title-rename", Input::Cancel));
    assert_eq!(
        ui.take_focus(),
        Some("draft"),
        "Escape returns to the composer"
    );
    assert_eq!(ui.model().threads[&open].title, open);
    assert_eq!(ui.node("title").unwrap().control.name(), open);
    assert!(ui.input("rename-title", Input::Activate));
    assert!(ui.input("title-rename", Input::Edit("Renamed".into())));
    assert!(ui.input("title-rename", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&open].title, "Renamed");
    assert_eq!(ui.node("title").unwrap().control.name(), "Renamed");
}

#[test]
fn renaming_from_the_sidebar_stays_in_the_sidebar() {
    use peel::Input;
    let mut ui = sidebar(false);
    assert!(ui.input("threads", Input::ContextMenu(key(&ui, "a"), "rename")));
    assert!(ui.node("rename").is_some());
    assert!(ui.node("title-rename").is_none());
    assert!(ui.node("title").is_some());
    let title = ui.node("title").unwrap().bounds;
    assert!(
        !ui.double_click_at(title.x + 4., title.y + title.height / 2.),
        "one rename at a time"
    );
}

#[test]
fn a_list_that_cannot_be_arranged_starts_no_drag_like_gpui() {
    let mut ui = sidebar(false);
    ui.dispatch(Action::Search("p".into()));
    let bounds = ui.node("threads").unwrap().bounds;
    let (x, y) = (bounds.x + 40., bounds.y + 20.);
    assert!(
        !ui.row_pointer(RowPointer::Press("threads", key(&ui, "p1"), x, y)),
        "a filtered list shows no drag preview"
    );
    assert!(ui.row_preview().is_none());
    ui.dispatch(Action::Search(String::new()));
    assert!(ui.row_pointer(RowPointer::Press("threads", key(&ui, "p1"), x, y)));
}

#[test]
fn a_drag_drops_an_older_undo_for_the_same_thread() {
    let mut ui = sidebar(false);
    ui.dispatch(Action::Shelf(key(&ui, "a"), crate::shelf::Change::Settle));
    assert_eq!(
        ui.model().undo_shelf.as_ref().map(|undo| undo.message),
        Some("Thread settled")
    );
    let pinned = spot(&ui, "p1", false);
    assert_eq!(drop_on(&mut ui, "a", pinned), Some("Pin"));
    assert!(ui.model().undo_shelf.is_none(), "the settle undo is stale");
    ui.dispatch(Action::UndoShelf);
    assert!(ui.model().threads["a"].shelf.pinned);
    assert_eq!(order(&ui).0[0], "a");
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_thread_title_retains_its_full_name_and_rename_hint() {
    use peel::{Control, Input};
    let mut ui = sidebar(false);
    let name = "Review the fruit counter · 東京 orchard and warehouse records";
    assert!(ui.input("rename-title", Input::Activate));
    assert!(ui.input("title-rename", Input::Edit(name.into())));
    assert!(ui.input("title-rename", Input::Activate));
    for width in [680., 1280.] {
        ui.resize(width, 720.);
        let title = ui.node("title").unwrap();
        assert!(
            matches!(&title.control, Control::Label {style: Some(style), ..} if style.truncate_tail && !style.wrap_label),
            "Narrow thread titles clip without indicating hidden text"
        );
        let hint = title.control.accessibility_label().unwrap();
        assert!(hint.contains(name) && hint.contains("Double click to rename"));
        assert_eq!(title.control.name(), name);
        let r = title.bounds;
        assert!(ui.double_click_at(r.x + 3., r.y + r.height / 2.));
        assert!(ui.input("title-rename", Input::Cancel));
        assert_eq!(ui.node("title").unwrap().control.name(), name);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn header_title_is_brighter_than_its_icons_and_project() {
    let mut ui = sidebar(false);
    let text = crate::appearance::prose().palette.text;
    for width in [1280., 680.] {
        ui.resize(width, 720.);
        for (key, tone) in [("title", 0), ("toggle", 3), ("project-crumb", 3)] {
            let control = &ui.node(key).unwrap().control;
            let (peel::Control::Label {
                style: Some(style), ..
            }
            | peel::Control::Button {
                style: Some(style), ..
            }) = control
            else {
                panic!("unstyled {key}")
            };
            assert_eq!(
                style.text.foreground,
                Some(peel::Rgb::from_hex(text[tone])),
                "{key} at {width}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn icon_only_project_picker_gives_the_title_space_without_shrinking_the_buttons() {
    let mut ui = sidebar(false);
    let name = "Review the fruit counter.";
    assert!(ui.input("rename-title", peel::Input::Activate));
    assert!(ui.input("title-rename", peel::Input::Edit(name.into())));
    assert!(ui.input("title-rename", peel::Input::Activate));
    for width in [680., 710., 720.] {
        ui.resize(width, 720.);
        let toggle = ui.node("toggle").unwrap().bounds;
        let folder = ui.node("project-crumb").unwrap().bounds;
        let title = ui.node("title").unwrap();
        assert!(toggle.width >= 32. && folder.width >= 32.);
        assert!(toggle.x + toggle.width <= folder.x);
        assert!(folder.x + folder.width <= title.bounds.x);
        assert!(
            title.bounds.x - toggle.x <= 82.,
            "Folder and slash crowd the title at {width}: {:?}",
            title.bounds
        );
        assert_eq!(title.control.name(), name);
        let pen = ui.node("rename-title").unwrap().bounds;
        assert!(title.bounds.x + title.bounds.width <= pen.x);
        assert!(pen.x + pen.width <= ui.node("details-toggle").unwrap().bounds.x);
    }
}

#[test]
fn thread_titles_use_the_medium_face_like_gpui() {
    let ui = sidebar(true);
    assert_eq!(
        ui.model().rows.title_font(),
        Some(crate::appearance::medium()),
        "thread titles use the body face"
    );
}
