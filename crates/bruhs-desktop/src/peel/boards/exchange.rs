use super::{BoardDocument, BoardStore, Storage, StoreError};
use bruhs_models::whiteboard::{Rect, ShapeKind};
use bruhs_os::temp::tempdir;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use peel::{App, Control, DrawEvent, DrawItem, Input, Request, Session};
use std::path::Path;

const CANVAS: &str = "board-surface";

fn desktop(project: &Path, directory: &Path) -> Session<impl App> {
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files).with_boards(Storage(directory.to_owned()));
    let model = desktop_with_files(
        None,
        Some(project),
        "codex/fixture".into(),
        |_| panic!("unexpected provider query"),
        None,
        services,
        |_| panic!("unexpected send"),
    )
    .unwrap();
    let mut ui = Session::new(model, 1200., 780.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(8)));
    finish(&mut ui);
    ui
}

fn next<M: App>(ui: &mut Session<M>) -> Request<M::Action> {
    let mut requests = ui
        .take_requests()
        .into_iter()
        .filter(|job| job.delay().is_none());
    let request = requests.next().expect("expected a board operation");
    assert!(
        requests.next().is_none(),
        "multiple simultaneous board operations"
    );
    request
}

fn finish(ui: &mut Session<impl App>) {
    let result = next(ui).run().expect("board operation cancelled");
    assert!(ui.complete(result));
}

fn idle(ui: &mut Session<impl App>) {
    assert!(
        ui.take_requests().iter().all(|job| job.delay().is_some()),
        "unexpected board operation"
    );
}

fn items(ui: &Session<impl App>) -> &[DrawItem] {
    let Control::Canvas {
        drawing: Some(layer),
        ..
    } = &ui.node(CANVAS).unwrap().control
    else {
        panic!("missing interactive canvas")
    };
    &layer.drawing.items
}

fn open_only_board(ui: &mut Session<impl App>) {
    let Control::List { rows, .. } = &ui.node("board-list").unwrap().control else {
        panic!("expected a board catalog")
    };
    let [board] = rows.items() else {
        panic!("expected one project board")
    };
    let id = board.id;
    assert!(ui.input("board-list", Input::Open(id)));
    finish(ui);
    assert_eq!(ui.take_focus(), Some(CANVAS));
}

fn rectangle(ui: &mut Session<impl App>) {
    assert!(ui.input("board-rectangle", Input::Activate));
    assert!(ui.draw_input(
        CANVAS,
        DrawEvent::Press {
            x: 24.,
            y: 32.,
            shift: false,
            pan: false,
            clicks: 1
        }
    ));
    assert!(ui.draw_input(CANVAS, DrawEvent::Drag { x: 184., y: 112. }));
    let DrawItem::Path {
        points,
        closed: true,
        ..
    } = &items(ui)[0]
    else {
        panic!("expected a rectangle preview")
    };
    assert_eq!(
        points,
        &[(24., 32.), (184., 32.), (184., 112.), (24., 112.)]
    );
    idle(ui);
}

fn rename(ui: &mut Session<impl App>, title: &str) {
    assert!(ui.input("board-tools", Input::Activate));
    assert_eq!(ui.take_focus(), Some("board-command-search"));
    assert!(ui.input("board-command-search", Input::Edit("rename".into())));
    assert!(ui.input("board-command-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("board-dialog-field"));
    assert!(ui.input("board-dialog-field", Input::Edit(title.into())));
    assert!(ui.input("board-dialog-apply", Input::Activate));
    finish(ui);
    assert_eq!(ui.node("board-title").unwrap().control.name(), title);
}

#[test]
fn desktop_previews_stay_transient_and_inflight_history_coalesces_before_reopen() {
    let project = tempdir().unwrap();
    let data = tempdir().unwrap();
    let directory = data.path().join("whiteboards");
    let core = BoardStore::open(directory.clone()).unwrap();
    let mut ui = desktop(project.path(), &directory);
    assert!(ui.input("board-new", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(CANVAS));
    assert!(items(&ui).is_empty());
    let canonical = project.path().canonicalize().unwrap();
    let catalog = core.list(canonical.to_str().unwrap()).unwrap();
    let [summary] = catalog.as_slice() else {
        panic!("created board missing")
    };
    let id = &summary.id;
    let initial = core.load(id).unwrap();
    assert!(initial.shapes.is_empty());
    assert!(matches!(core.lease(id), Err(StoreError::Busy)));

    rectangle(&mut ui);
    assert!(ui.draw_input(CANVAS, DrawEvent::Cancel));
    assert!(items(&ui).is_empty());
    idle(&mut ui);
    assert_eq!(core.load(id).unwrap(), initial);

    rectangle(&mut ui);
    assert_eq!(core.load(id).unwrap(), initial);
    assert!(ui.draw_input(CANVAS, DrawEvent::Release { x: 184., y: 112. }));
    let first = next(&mut ui);
    assert!(!ui.input("board-back", Input::Activate));
    assert!(ui.input("board-undo", Input::Activate));
    assert!(items(&ui).is_empty());
    assert!(ui.input("board-redo", Input::Activate));
    assert!(!items(&ui).is_empty());
    idle(&mut ui);
    assert_eq!(core.load(id).unwrap(), initial);
    let result = first.run().unwrap();
    let drawn = core.load(id).unwrap();
    assert_eq!(drawn.revision, initial.revision + 1);
    assert_eq!(drawn.shapes.len(), 1);
    let shape = drawn.shapes.values().next().unwrap();
    assert!(matches!(shape.kind, ShapeKind::Rectangle));
    assert_eq!(shape.rect, Rect::new(24., 32., 160., 80.));
    assert!(ui.complete(result));
    assert!(!ui.input("board-back", Input::Activate));
    finish(&mut ui);
    idle(&mut ui);
    let latest = core.load(id).unwrap();
    assert_eq!(latest.revision, drawn.revision + 2);
    assert_eq!(latest.shapes, drawn.shapes);
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Saved");

    let name = "Orchard 🍊";
    rename(&mut ui, name);
    let renamed = core.load(id).unwrap();
    assert_eq!(renamed.title, name);
    assert_eq!(renamed.shapes, latest.shapes);
    assert!(ui.input("board-back", Input::Activate));
    finish(&mut ui);
    open_only_board(&mut ui);
    assert_eq!(ui.node("board-title").unwrap().control.name(), name);
    assert!(!items(&ui).is_empty());
    assert_eq!(core.load(id).unwrap(), renamed);
    drop(ui);
    assert!(core.lease(id).is_ok());
}

#[test]
fn external_writer_limits_desktop_to_read_only_and_refresh_sees_core_edits() {
    let project = tempdir().unwrap();
    let data = tempdir().unwrap();
    let directory = data.path().join("whiteboards");
    let core = BoardStore::open(directory.clone()).unwrap();
    let mut doc = BoardDocument::empty(
        bruhs_models::Uuid::new_v4().to_string(),
        project
            .path()
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
            .into(),
        "From Core".into(),
        1,
    );
    let lease = core.lease(&doc.id).unwrap();
    let version = lease.save(&doc, None).unwrap();
    let mut ui = desktop(project.path(), &directory);
    open_only_board(&mut ui);
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Read only");
    assert!(!ui.input("board-rectangle", Input::Activate));
    assert!(ui.draw_input(
        CANVAS,
        DrawEvent::Key {
            key: "x".into(),
            primary: false,
            shift: false
        }
    ));
    assert!(items(&ui).is_empty());
    idle(&mut ui);
    assert_eq!(core.load(&doc.id).unwrap(), doc);

    assert!(ui.input("board-back", Input::Activate));
    finish(&mut ui);
    doc.revision += 1;
    doc.updated_at_ms += 1;
    doc.title = "Updated in Core".into();
    lease.save(&doc, Some(version)).unwrap();
    drop(lease);
    assert!(ui.input("board-refresh", Input::Activate));
    finish(&mut ui);
    open_only_board(&mut ui);
    assert_eq!(ui.node("board-title").unwrap().control.name(), doc.title);
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Saved");
    rename(&mut ui, "Updated in Peel");
    let saved = core.load(&doc.id).unwrap();
    assert_eq!(saved.title, "Updated in Peel");
    assert_eq!(saved.revision, doc.revision + 1);
}

#[cfg(target_os = "macos")]
#[test]
fn board_files_export_every_format_and_preserve_existing_paths() {
    let project = tempdir().unwrap();
    let data = tempdir().unwrap();
    let directory = data.path().join("whiteboards");
    let core = BoardStore::open(directory.clone()).unwrap();
    let mut ui = desktop(project.path(), &directory);
    assert!(ui.input("board-new", Input::Activate));
    finish(&mut ui);
    rectangle(&mut ui);
    assert!(ui.draw_input(CANVAS, DrawEvent::Release { x: 184., y: 112. }));
    finish(&mut ui);
    let folder = project.path().canonicalize().unwrap();
    let initial = core.list(folder.to_str().unwrap()).unwrap();
    let saved = core.load(&initial[0].id).unwrap();
    assert_eq!(saved.shapes.len(), 1);
    for (command, name, signature) in [
        ("Export portable JSON", "whiteboard.bruhs-board.json", "{"),
        ("Export SVG", "whiteboard.svg", "<svg"),
        ("Export Mermaid", "whiteboard.mmd", "flowchart LR"),
        ("Export PNG", "whiteboard.png", ""),
    ] {
        let path = data.path().join(name);
        for stage in 0..3 {
            assert!(ui.input("board-file", Input::Activate));
            assert!(ui.input("board-command-search", Input::Edit(command.into())));
            assert!(ui.input("board-command-search", Input::Activate));
            let chooser = ui.take_file_prompt().expect("local export destination");
            assert_eq!(chooser.suggested_name.as_deref(), Some(name));
            if stage == 0 {
                assert!(ui.complete(chooser.finish(Ok(Vec::new())).unwrap()));
                idle(&mut ui);
                assert!(!path.exists());
                assert_eq!(ui.take_focus(), Some(CANVAS));
                continue;
            }
            if stage == 2 {
                std::fs::write(&path, b"previous export").unwrap();
            }
            assert!(ui.complete(chooser.finish(Ok(vec![path.clone()])).unwrap()));
            finish(&mut ui);
            let bytes = std::fs::read(&path).unwrap();
            let notice = ui.node("board-notice").unwrap().control.name();
            if stage == 2 {
                assert_eq!(bytes.as_slice(), b"previous export");
                assert_ne!(notice, "Board exported.");
            } else {
                assert_eq!(notice, "Board exported.");
                if name.ends_with(".png") {
                    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                } else {
                    assert!(bytes.starts_with(signature.as_bytes()));
                }
                if name.ends_with(".json") {
                    let copy: super::PortableBoard = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(copy.board, saved);
                }
            }
            assert_eq!(ui.take_focus(), Some(CANVAS));
        }
    }
    assert_eq!(core.load(&saved.id).unwrap(), saved);
    assert_eq!(core.list(folder.to_str().unwrap()).unwrap().len(), 1);
}
