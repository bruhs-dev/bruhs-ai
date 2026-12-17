use super::*;
use bruhs_models::{RelationshipItem, RelationshipItemKind};
use peel::{App, Control, Input, Session};

struct Contact(Panel);

impl App for Contact {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(260., 185.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::Contact(field)))) = action else {
            panic!("editing contact fields must not dispatch a write");
        };
        self.0.update(field, cx);
    }
}

fn open(before: Option<Arc<RelationshipProfile>>) -> Session<Contact> {
    Session::new(Contact(Panel::new("person".into(), before, 73)), 260., 185.)
}

#[test]
fn contact_return_advances_through_details_and_preserves_multiline_notes_on_resize() {
    let mut ui = open(None);
    assert!(!ui.model().0.dirty());
    for (key, value, next) in [
        (FIRST, "  Orchard  ", ROLE),
        (ROLE, "  Researcher ", EMAIL),
        (EMAIL, " a@example.invalid ", PHONE),
        (PHONE, " +1 555 0100 ", LOCATION),
        (LOCATION, "  京都 ", NOTES),
    ] {
        assert!(ui.input(key, Input::Edit(value.into())));
        assert!(ui.input(key, Input::Activate));
        assert_eq!(ui.take_focus(), Some(next));
    }
    let notes = "  Visit 🍊\n  Bring notes\n";
    assert!(ui.input(NOTES, Input::Edit(notes.into())));
    assert!(!ui.input(NOTES, Input::Activate));
    assert!(ui.model().0.dirty());
    for (w, h) in [(260., 185.), (680., 420.), (320., 460.), (490., 300.)] {
        ui.resize(w, h);
        for (key, name) in [
            (FIRST, "Company"),
            (ROLE, "Role"),
            (EMAIL, "Email"),
            (PHONE, "Phone"),
            (LOCATION, "Location"),
            (NOTES, "Notes"),
        ] {
            let node = ui.node(key).unwrap();
            let b = node.bounds;
            assert_eq!(node.control.name(), name);
            assert!(b.width >= 120. && b.height >= 30.);
            assert!(b.x >= 0. && b.y >= 0. && b.x + b.width <= w && b.y + b.height <= h);
        }
        let editor = ui.node(NOTES).unwrap();
        assert!(editor.bounds.height >= 64.);
        assert!(
            matches!(&editor.control, Control::Editor { value, document_id:73, submit:None, .. } if value == notes)
        );
    }
    let Change::Relationship { before, next } = ui.model().0.change(88).unwrap() else {
        panic!("expected relationship details")
    };
    assert!(before.is_none());
    assert_eq!(next.person_id, "person");
    assert_eq!(next.updated_at_ms, 88);
    assert_eq!(
        profile_fields(&next),
        [
            "Orchard",
            "Researcher",
            "a@example.invalid",
            "+1 555 0100",
            "京都",
            "Visit 🍊\n  Bring notes"
        ]
    );
    assert!(ui.take_requests().is_empty());
}

#[test]
fn contact_edits_preserve_untouched_values_and_timeline_and_allow_clearing() {
    let mut profile = RelationshipProfile::new("person", 10);
    profile.company = "  Orchard ".into();
    profile.notes = "Weekly\nCheck in".into();
    profile.last_contacted_at_ms = Some(11);
    profile.add_item(
        RelationshipItem::new(RelationshipItemKind::Reminder, "Call", 12),
        12,
    );
    let profile = Arc::new(profile);
    let mut ui = open(Some(profile.clone()));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(FIRST, Input::Edit("Orchard".into())));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(NOTES, Input::Edit("Draft".into())));
    assert!(ui.model().0.dirty());
    assert!(ui.input(NOTES, Input::Edit("Weekly\nCheck in".into())));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(NOTES, Input::Edit(String::new())));
    let Change::Relationship { before, next } = ui.model().0.change(50).unwrap() else {
        panic!("expected relationship details")
    };
    assert!(Arc::ptr_eq(&before.unwrap(), &profile));
    let mut expected = (*profile).clone();
    expected.notes.clear();
    expected.updated_at_ms = 50;
    assert_eq!(*next, expected);
}

#[test]
fn contact_rejects_a_different_person_without_showing_their_private_fields() {
    let mut other = RelationshipProfile::new("other", 11);
    other.notes = "Private note".into();
    let mut ui = open(Some(Arc::new(other)));
    assert!(
        matches!(&ui.node(NOTES).unwrap().control, Control::Editor {value,..} if value.is_empty())
    );
    assert!(ui.input(FIRST, Input::Edit("Orchard".into())));
    assert!(matches!(ui.model().0.change(30), Err((FIRST, _))));
}
