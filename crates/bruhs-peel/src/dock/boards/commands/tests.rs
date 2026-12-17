use super::*;
use bruhs_models::whiteboard::{BoardDocument, BoardEditor, Camera, Rect};

fn board() -> BoardInput {
    let doc = BoardDocument::empty(
        bruhs_models::Uuid::new_v4().to_string(),
        "/fixture".into(),
        "Test".into(),
        1,
    );
    BoardInput::new(BoardEditor::new(doc).unwrap())
}

fn send(input: &mut BoardInput, event: DrawEvent) -> Effect {
    handle(input, event, 640., 400., 42).unwrap()
}

fn key(input: &mut BoardInput, key: &str, primary: bool, shift: bool) -> Effect {
    send(
        input,
        DrawEvent::Key {
            key: key.into(),
            primary,
            shift,
        },
    )
}

fn press(x: f64, y: f64, shift: bool) -> DrawEvent {
    DrawEvent::Press {
        x,
        y,
        shift,
        pan: false,
        clicks: 1,
    }
}

#[test]
fn draw_and_move_only_commit_at_release_and_escape_discards_the_preview() {
    let mut input = board();
    key(&mut input, "r", false, false);
    send(&mut input, press(40., 40., false));
    send(&mut input, DrawEvent::Drag { x: 114., y: 123. });
    assert_eq!(input.editor.document().revision, 0);
    assert!(input.editor.draft.is_some());
    send(&mut input, DrawEvent::Release { x: 119., y: 121. });
    let id = input.editor.selection.first().unwrap().clone();
    let doc = input.editor.document();
    assert_eq!(doc.revision, 1);
    assert_eq!(doc.updated_at_ms, 42);
    assert_eq!(doc.shapes[&id].rect, Rect::new(40., 40., 80., 80.));
    key(&mut input, "v", false, false);
    send(&mut input, press(60., 60., false));
    send(&mut input, DrawEvent::Drag { x: 79., y: 60. });
    assert!(input.editor.movement.is_some());
    key(&mut input, "escape", false, false);
    send(&mut input, DrawEvent::Release { x: 79., y: 60. });
    assert!(input.editor.movement.is_none());
    assert_eq!(input.editor.document().revision, 1);
    send(&mut input, press(60., 60., false));
    send(&mut input, DrawEvent::Release { x: 79., y: 60. });
    assert_eq!(
        input.editor.document().shapes[&id].rect,
        Rect::new(56., 40., 80., 80.)
    );
    assert_eq!(input.editor.document().revision, 2);
}

#[test]
fn an_invalid_release_cannot_commit_a_later_unrelated_pointer_event() {
    let mut input = board();
    key(&mut input, "r", false, false);
    send(&mut input, press(10., 10., false));
    let invalid = DrawEvent::Release {
        x: f64::NAN,
        y: 30.,
    };
    assert!(handle(&mut input, invalid, 640., 400., 2).is_err());
    send(&mut input, DrawEvent::Release { x: 70., y: 80. });
    assert!(input.editor.draft.is_none());
    assert!(input.editor.document().shapes.is_empty());
}

#[test]
fn shift_selection_tab_and_arrow_keys_preserve_the_intended_target() {
    let mut input = board();
    key(&mut input, "n", false, false);
    for x in [40., 320.] {
        send(&mut input, press(x, 40., false));
        send(&mut input, DrawEvent::Release { x, y: 40. });
    }
    let second = input.editor.selection.first().unwrap().clone();
    key(&mut input, "v", false, false);
    for count in [2, 1] {
        send(&mut input, press(50., 50., true));
        send(&mut input, DrawEvent::Release { x: 50., y: 50. });
        assert_eq!(input.editor.selection.len(), count);
    }
    key(&mut input, "tab", false, false);
    assert!(!input.editor.selection.contains(&second));
    key(&mut input, "tab", false, true);
    assert!(input.editor.selection.contains(&second));
    key(&mut input, "left", false, true);
    key(&mut input, "down", false, false);
    let rect = input.editor.document().shapes[&second].rect;
    assert_eq!(rect, Rect::new(310., 41., 180., 80.));
}

#[test]
fn pan_and_scroll_are_transient_and_zoom_anchors_world_at_pointer() {
    let mut input = board();
    input.editor.camera.zoom = 2.;
    send(
        &mut input,
        DrawEvent::Press {
            x: 60.,
            y: 40.,
            shift: false,
            pan: true,
            clicks: 1,
        },
    );
    send(&mut input, DrawEvent::Release { x: 40., y: 60. });
    let wheel = |dx, dy, zoom| DrawEvent::Scroll {
        x: 40.,
        y: 80.,
        dx,
        dy,
        zoom,
    };
    send(&mut input, wheel(12., -20., false));
    assert_eq!(
        input.editor.camera,
        Camera {
            x: 4.,
            y: 0.,
            zoom: 2.
        }
    );
    let cursor = Point::new(40., 80.);
    let anchor = input.editor.camera.world(cursor);
    for (dy, limit) in [(-10000., 8.), (10000., 0.05)] {
        send(&mut input, wheel(0., dy, true));
        assert!((input.editor.camera.zoom - limit).abs() < 1e-9);
        assert!(input.editor.camera.world(cursor).distance(anchor) < 1e-9);
    }
    let before = input.editor.camera;
    assert!(handle(&mut input, wheel(f64::NAN, 0., false), 640., 400., 43).is_err());
    assert_eq!(input.editor.camera, before);
    assert_eq!(input.editor.document().revision, 0);
}

#[test]
fn enter_creates_in_world_space_and_non_tool_letters_seed_a_text_edit() {
    let mut input = board();
    input.editor.camera = Camera {
        x: 12.,
        y: 8.,
        zoom: 2.,
    };
    key(&mut input, "e", false, false);
    let edit = Effect::Action(BoardAction::EditText);
    assert_eq!(key(&mut input, "enter", false, false), edit);
    assert_eq!(input.tool, BoardTool::Select);
    let first = input.editor.ordered().next().unwrap();
    assert!(matches!(first.kind, ShapeKind::Ellipse));
    assert_eq!(first.rect, Rect::new(127., 88., 180., 80.));
    assert_eq!(key(&mut input, "enter", false, false), edit);
    assert_eq!(input.editor.document().revision, 1);
    assert_eq!(key(&mut input, "w", false, false), edit);
    let node = &input.editor.document().shapes[input.editor.selection.first().unwrap()];
    assert_eq!(node.text, "w");
    assert_eq!(node.rect, Rect::new(132., 88., 180., 28.));
}

#[test]
fn shortcuts_delegate_once_without_drawing_or_duplicating_the_edit() {
    use BoardAction::*;
    let mut input = board();
    for (letter, primary, shift, action) in [
        ("z", true, false, Undo),
        ("z", true, true, Redo),
        ("a", true, false, SelectAll),
        ("c", true, false, Copy),
        ("v", true, false, Paste),
        ("s", true, false, Save),
        ("g", true, false, Group),
        ("g", true, true, Ungroup),
        ("c", false, false, ConnectNext),
        ("delete", false, false, Delete),
        ("backspace", false, false, Delete),
    ] {
        assert_eq!(
            key(&mut input, letter, primary, shift),
            Effect::Action(action)
        );
    }
    assert_eq!(key(&mut input, "k", true, false), Effect::Commands);
    assert_eq!(key(&mut input, "i", false, false), Effect::Image);
    assert_eq!(key(&mut input, "r", true, false), Effect::None);
    assert_eq!(input.tool, BoardTool::Select);
    for tool in BoardTool::ALL
        .into_iter()
        .filter(|&tool| tool != BoardTool::Image)
    {
        key(&mut input, tool.key(), false, false);
        assert_eq!(input.tool, tool);
    }
    send(&mut input, press(30., 40., false));
    send(&mut input, DrawEvent::Cancel);
    send(&mut input, DrawEvent::Release { x: 80., y: 80. });
    assert!(input.editor.draft.is_none());
    assert_eq!(input.editor.document().revision, 0);
}
