use super::*;
use peel::{App, Control, Input, Session};

struct ClipEditor(Form);

impl App for ClipEditor {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(260., 185.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::Clip(field)))) = action else {
            panic!("unexpected clip action");
        };
        self.0.update(field, cx);
    }
}

#[test]
fn required_fields_stay_visible_and_validation_targets_first_missing_value() {
    let mut ui = Session::new(ClipEditor(Form::new(None, 2)), 260., 185.);
    assert!(ui.input(METADATA, Input::Activate));
    assert!(!ui.model().0.dirty());
    assert_eq!(ui.model().0.change(9).err(), Some((FIRST, REQUIRED)));
    assert!(ui.input(FIRST, Input::Edit("  Reference ".into())));
    assert!(ui.input(URL, Input::Edit("  ".into())));
    assert_eq!(ui.model().0.change(9).err(), Some((URL, REQUIRED)));
    assert!(ui.model().0.dirty());
    assert!(ui.input(FIRST, Input::Edit(String::new())));
    assert!(ui.input(URL, Input::Edit(String::new())));
    assert!(!ui.model().0.dirty());
}

#[test]
fn compact_fields_and_full_editor_share_one_draft_including_multiline_excerpt() {
    let mut ui = Session::new(ClipEditor(Form::new(None, 7)), 260., 185.);
    let excerpt = "  第一行\n  second line\n";
    assert!(ui.input(FIRST, Input::Edit("  Study  ".into())));
    assert!(ui.input(URL, Input::Edit("  https://example.invalid/  ".into())));
    assert!(ui.input(EXCERPT, Input::Edit(excerpt.into())));
    assert!(ui.input(METADATA, Input::Activate));
    assert_eq!(ui.take_focus(), Some(SOURCE));
    assert!(ui.node(EXCERPT).is_none());
    for (key, text) in [
        (SOURCE, "  Journal  "),
        (AUTHOR, "  Ana  "),
        (PUBLISHED, " 2024-09-01 "),
        (TAGS, " #Study, study, ,#RUST  "),
    ] {
        let b = ui.node(key).unwrap().bounds;
        assert!(b.width > 120. && b.height >= 30.);
        assert!(b.x >= 0. && b.y >= 0. && b.x + b.width <= 260. && b.y + b.height <= 185.);
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    assert!(ui.input(METADATA, Input::Activate));
    assert_eq!(ui.take_focus(), Some(EXCERPT));
    for (width, height) in [(260., 185.), (680., 420.), (310., 500.)] {
        ui.resize(width, height);
        let node = ui.node(EXCERPT).unwrap();
        assert!(node.bounds.height >= 60.);
        let Control::Editor {
            document_id, value, ..
        } = &node.control
        else {
            panic!("expected a native multiline editor");
        };
        assert_eq!(*document_id, 7);
        assert_eq!(value, excerpt);
        if height >= 420. {
            assert!(ui.node(METADATA).is_none());
            assert!(ui.node(TAGS).is_some());
        }
    }
    assert!(ui.input(AUTHOR, Input::Edit("  Ana".into())));
    ui.resize(260., 185.);
    assert!(ui.node(AUTHOR).is_some());
    ui.resize(520., 400.);
    assert!(ui.input(EXCERPT, Input::Edit("updated".into())));
    ui.resize(260., 185.);
    assert!(ui.input(EXCERPT, Input::Edit(excerpt.into())));
    let Change::Source { original, next } = ui.model().0.change(42).unwrap() else {
        panic!("expected new source");
    };
    assert!(original.is_none());
    assert!(!next.id.is_empty());
    assert_eq!(next.title, "Study");
    assert_eq!(next.source_url, "https://example.invalid/");
    assert_eq!(next.source_name, "Journal");
    assert_eq!(next.author, "Ana");
    assert_eq!(next.published_on.as_deref(), Some("2024-09-01"));
    assert_eq!(next.tags, ["study", "rust"]);
    assert_eq!(next.excerpt, excerpt);
    assert_eq!((next.captured_at_ms, next.updated_at_ms), (42, 42));
}

#[test]
fn editing_keeps_the_original_and_capture_time_and_can_clear_optional_fields() {
    let mut clip = SourceClip::new("Title", "https://example.invalid", "line\n", 5);
    clip.source_name = "Journal".into();
    clip.author = "Kai".into();
    clip.published_on = Some("2024".into());
    clip.tags = vec!["study".into(), "local".into()];
    let clip = Arc::new(clip);
    let mut ui = Session::new(ClipEditor(Form::new(Some(clip.clone()), 8)), 620., 400.);
    assert!(!ui.model().0.dirty());
    let Control::Field { value, .. } = &ui.node(TAGS).unwrap().control else {
        panic!("missing tags");
    };
    assert_eq!(value, "study, local");
    assert!(ui.input(AUTHOR, Input::Edit("Jules".into())));
    assert!(ui.model().0.dirty());
    assert!(ui.input(AUTHOR, Input::Edit("Kai".into())));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(PUBLISHED, Input::Edit(" ".into())));
    assert!(ui.input(TAGS, Input::Edit(String::new())));
    let Change::Source { original, next } = ui.model().0.change(90).unwrap() else {
        panic!("expected edited source");
    };
    assert!(Arc::ptr_eq(&original.unwrap(), &clip));
    let mut expected = (*clip).clone();
    expected.tags.clear();
    expected.published_on = None;
    expected.updated_at_ms = 90;
    assert_eq!(next, expected);
}
