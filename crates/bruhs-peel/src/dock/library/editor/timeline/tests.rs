use super::*;
use bruhs_models::RELATIONSHIP_DUE_TOMORROW_MS;
use peel::{App, Control, Input, Session};

struct Timeline(Panel);

impl App for Timeline {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(650., 440.)
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::Timeline(field)))) = action else {
            panic!("a timeline control must only stage changes")
        };
        self.0.update(field, cx);
    }
}

fn session(profile: Option<Arc<RelationshipProfile>>) -> Session<Timeline> {
    Session::new(Timeline(Panel::new("p".into(), profile, 123)), 260., 185.)
}

fn pending(ui: &Session<Timeline>, now: i64) -> Box<RelationshipProfile> {
    let Change::Relationship { next, .. } = ui.model().0.change(now).unwrap() else {
        panic!("expected a relationship revision");
    };
    next
}

fn row_id(ui: &Session<Timeline>, index: usize) -> u64 {
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected a timeline");
    };
    rows.items()[index].id
}

fn existing() -> Arc<RelationshipProfile> {
    let mut profile = RelationshipProfile::new("p", 1);
    profile.company = "Studio".into();
    profile.notes = "Private notes".into();
    profile.last_contacted_at_ms = Some(3);
    let mut item = RelationshipItem::new(RelationshipItemKind::Reminder, "Call", 2);
    item.due_at_ms = Some(100);
    item.source_record_id = Some("meeting".into());
    profile.add_item(item, 2);
    Arc::new(profile)
}

#[test]
fn timeline_pending_reminders_can_be_saved_without_pressing_add() {
    let mut ui = session(None);
    assert!(!ui.model().0.dirty());
    assert!(ui.node(DUE).is_none());
    assert!(ui.input("timeline-reminder", Input::Activate));
    assert!(ui.input(DUE, Input::Activate));
    assert!(ui.input(FIRST, Input::Edit("  Schedule review 🍊  ".into())));
    assert!(ui.model().0.dirty());
    let next = pending(&ui, 30);
    assert_eq!(next.person_id, "p");
    assert_eq!(next.updated_at_ms, 30);
    assert_eq!(next.items[0].id, pending(&ui, 35).items[0].id);
    assert_eq!(next.items.len(), 1);
    let item = &next.items[0];
    assert_eq!(item.kind, RelationshipItemKind::Reminder);
    assert_eq!(item.text, "Schedule review 🍊");
    assert_eq!(item.due_at_ms, Some(30 + RELATIONSHIP_DUE_TOMORROW_MS));
    assert!(ui.input("timeline-note", Input::Activate));
    assert!(ui.node(DUE).is_none());
    assert!(pending(&ui, 40).items[0].due_at_ms.is_none());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn timeline_edit_keeps_the_unsubmitted_new_item_and_preserves_existing_metadata() {
    let before = existing();
    let mut ui = session(Some(before.clone()));
    let id = row_id(&ui, 0);
    assert!(ui.input(FIRST, Input::Edit("Other draft".into())));
    assert!(ui.input(LIST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(ui.node("timeline-pending").is_some());
    assert!(ui.input(FIRST, Input::Edit("   ".into())));
    assert!(matches!(ui.model().0.change(10), Err((FIRST, _))));
    assert!(ui.input(FIRST, Input::Edit("  Follow up  ".into())));
    assert!(ui.input("timeline-commitment", Input::Activate));
    let next = pending(&ui, 20);
    assert_eq!(next.company, before.company);
    assert_eq!(next.last_contacted_at_ms, before.last_contacted_at_ms);
    assert_eq!(next.notes, before.notes);
    assert_eq!(next.items[0].text, "Other draft");
    let item = &next.items[1];
    assert_eq!(item.id, before.items[0].id);
    assert_eq!(item.source_record_id, before.items[0].source_record_id);
    assert_eq!(item.created_at_ms, 2);
    assert_eq!(item.due_at_ms, Some(100));
    assert_eq!(item.text, "Follow up");
    assert!(ui.input(DUE, Input::Activate));
    assert!(ui.input(FIRST, Input::Activate));
    assert!(pending(&ui, 23).items[1].due_at_ms.is_none());
    assert_eq!(row_id(&ui, 0), id);
    assert!(
        matches!(&ui.node(FIRST).unwrap().control,Control::Editor{value,..} if value=="Other draft")
    );
    assert_eq!(before.items[0].text, "Call");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn timeline_stages_add_complete_reopen_and_remove_without_reusing_row_ids() {
    let mut ui = session(Some(existing()));
    let key = row_id(&ui, 0);
    assert!(ui.input(FIRST, Input::Edit("Other".into())));
    assert!(ui.input(FIRST, Input::Activate));
    let added = row_id(&ui, 0);
    assert_ne!(added, key);
    assert_eq!(row_id(&ui, 1), key);
    assert!(ui.input(LIST, Input::Check(key, true)));
    assert!(pending(&ui, 20).items[1].completed_at_ms.is_some());
    assert!(ui.input(LIST, Input::Open(key)));
    assert!(ui.input(TOGGLE, Input::Activate));
    assert!(pending(&ui, 21).items[1].completed_at_ms.is_none());
    assert!(ui.input(CANCEL_EDIT, Input::Activate));
    assert!(pending(&ui, 22).items[1].completed_at_ms.is_some());
    assert!(ui.input(LIST, Input::Check(key, false)));
    assert!(ui.input(LIST, Input::Open(added)));
    assert!(ui.input(DELETE, Input::Activate));
    assert!(!ui.input(LIST, Input::Open(added)));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(LIST, Input::Open(key)));
    assert!(ui.input(DELETE, Input::Activate));
    assert!(ui.model().0.dirty());
    assert!(pending(&ui, 22).items.is_empty());
}

#[test]
fn timeline_fits_narrow_dialog_and_rejects_ambiguous_or_wrong_profiles() {
    let mut ui = session(Some(existing()));
    for editing in [false, true] {
        if editing {
            assert!(ui.input(LIST, Input::Activate));
        }
        assert!(ui.input("timeline-reminder", Input::Activate));
        for (width, height) in [(260., 185.), (650., 400.), (300., 210.)] {
            ui.resize(width, height);
            for key in [
                FIRST,
                DUE,
                "timeline-commitment",
                if editing { DELETE } else { LIST },
            ] {
                let b = ui.node(key).unwrap().bounds;
                assert!(b.x >= 0. && b.y >= 0. && b.width >= 65. && b.height >= 26.);
                assert!(b.x + b.width <= width && b.y + b.height <= height);
            }
        }
    }
    let mut wrong = existing().as_ref().clone();
    wrong.person_id = "other".into();
    let mut duplicate = existing().as_ref().clone();
    duplicate.items.push(duplicate.items[0].clone());
    for invalid in [wrong, duplicate] {
        let ui = session(Some(Arc::new(invalid)));
        assert!(ui.model().0.change(50).is_err());
        assert!(!ui.model().0.dirty());
    }
}

#[test]
fn timeline_choices_report_the_selected_kind_and_due_date() {
    let mut ui = session(None);
    let kinds = ["timeline-commitment", "timeline-reminder", "timeline-note"];
    for key in kinds {
        assert!(ui.input(key, Input::Activate));
        let on: Vec<_> = kinds
            .into_iter()
            .filter(|key| ui.node(key).unwrap().control.toggled() == Some(true))
            .collect();
        assert_eq!(on, [key], "selected timeline kind");
    }
    assert!(ui.input("timeline-reminder", Input::Activate));
    for due in [false, true, false] {
        assert_eq!(ui.node(DUE).unwrap().control.toggled(), Some(due));
        assert!(ui.input(DUE, Input::Activate));
    }
}
