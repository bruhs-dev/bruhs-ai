use super::*;
use bruhs_models::{KnowledgeCitation, KnowledgeLink, KnowledgeLinkKind};
use peel::{App, Control, Input, Session};

struct Versions(Panel);

impl App for Versions {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(660., 460.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::History(field)))) = action else {
            panic!("selecting a version must not submit a save");
        };
        self.0.update(field, cx);
    }
}

fn list(ui: &Session<Versions>) -> &Rows {
    let Control::List { rows, .. } = &ui.node(FIRST).unwrap().control else {
        panic!("expected version list");
    };
    rows
}

fn text(ui: &Session<Versions>) -> &TextSnapshot {
    let Control::Document { text, actions, .. } = &ui.node(PREVIEW).unwrap().control else {
        panic!("expected selectable preview");
    };
    assert!(actions.is_empty());
    text
}

fn history(count: i64) -> KnowledgeDocument {
    let mut note = KnowledgeDocument::new("Initial", "First", 1);
    for i in 1..=count {
        note.revise(format!("Draft {i}"), format!("Text {i}"), vec![], i + 1);
    }
    note
}

#[test]
fn keyboard_preview_is_explicit_local_and_stable_on_resize() {
    let body = "# Résumé\n\n```rust\nlet next = 42;\n```\n\n🍊";
    let mut note = KnowledgeDocument::new("Early", body, 1_750_000_000_000);
    note.tags = vec!["Plan".into()];
    note.links.push(KnowledgeLink {
        kind: KnowledgeLinkKind::Task,
        target_id: "t".into(),
        label: "Follow up".into(),
    });
    note.citations.push(KnowledgeCitation {
        clip_id: "clip".into(),
        locator: "p. 3".into(),
        note: "Evidence".into(),
    });
    note.revise("Middle", "Later", vec![], 1_750_000_001_000);
    note.revise("Current", "Latest", vec![], 1_750_000_002_000);
    let original = Arc::new(note);
    let mut ui = Session::new(Versions(Panel::new(original.clone())), 260., 185.);
    let rows = list(&ui).clone();
    assert_eq!(rows.items()[0].label.as_ref(), "Middle");
    assert_eq!(rows.items()[1].label.as_ref(), "Early");
    assert!(rows.items()[0].detail.as_deref().unwrap().contains(','));
    assert!(ui.node(PREVIEW).is_none());
    assert_eq!(ui.model().0.selected(), None);
    assert!(ui.input(FIRST, Input::Down));
    assert_eq!(ui.model().0.selected(), None);
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(
        ui.model().0.selected(),
        Some(original.versions[1].id.as_str())
    );
    assert_eq!(ui.take_focus(), Some(FIRST));
    let snapshot = text(&ui).clone();
    assert!(snapshot.starts_at_top());
    let content = snapshot.text();
    for expected in [
        "Early",
        "Version 1",
        "#Plan",
        body,
        "Follow up",
        "p. 3",
        "Evidence",
    ] {
        assert!(content.contains(expected));
    }
    for (width, height) in [(260., 185.), (690., 460.), (320., 500.), (600., 185.)] {
        ui.resize(width, height);
        for key in [FIRST, PREVIEW] {
            let bounds = ui.node(key).unwrap().bounds;
            assert!(bounds.height >= 75. && bounds.width >= 170.);
            assert!(bounds.x >= 0. && bounds.x + bounds.width <= width);
            assert!(bounds.y >= 0. && bounds.y + bounds.height <= height);
        }
        assert_eq!(ui.node(FIRST).unwrap().selected, Some(2));
        assert!(text(&ui).same_document(&snapshot));
        assert!(list(&ui).same_snapshot(&rows));
    }
    assert!(ui.input(FIRST, Input::Up));
    assert_eq!(
        ui.model().0.selected(),
        Some(original.versions[1].id.as_str())
    );
    assert!(text(&ui).same_document(&snapshot));
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(
        ui.model().0.selected(),
        Some(original.versions[0].id.as_str())
    );
    assert!(text(&ui).text().contains("Later"));
    assert!(Arc::ptr_eq(ui.model().0.original(), &original));
    assert_eq!(original.title, "Current");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn duplicate_or_invalid_version_ids_can_be_read_but_never_restored() {
    let mut note = history(6);
    let valid = note.versions[0].id.clone();
    for (version, id) in
        note.versions[1..]
            .iter_mut()
            .zip(["duplicate", "", "  ", "a\nb", "duplicate"])
    {
        version.id = id.into();
    }
    let mut ui = Session::new(Versions(Panel::new(Arc::new(note))), 640., 360.);
    for id in 2..=6 {
        assert!(ui.input(FIRST, Input::Open(1)));
        assert_eq!(ui.model().0.selected(), Some(valid.as_str()));
        assert!(ui.input(FIRST, Input::Open(id)));
        assert_eq!(ui.model().0.selected(), None);
        assert!(text(&ui).text().contains("Cannot restore"));
    }
    assert!(!ui.input(FIRST, Input::Open(u64::MAX)));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn empty_history_is_safe_and_older_versions_are_reachable() {
    let mut empty = Session::new(Versions(Panel::new(Arc::new(history(0)))), 260., 185.);
    assert_eq!(empty.model().0.selected(), None);
    assert!(!empty.input(FIRST, Input::Activate));
    let note = Arc::new(history(50));
    let mut ui = Session::new(Versions(Panel::new(note.clone())), 260., 185.);
    assert_eq!(list(&ui).items().len(), 50);
    assert!(ui.input(FIRST, Input::Open(50)));
    assert_eq!(ui.model().0.selected(), Some(note.versions[49].id.as_str()));
    assert!(text(&ui).text().contains("First"));
    let prior = text(&ui).clone();
    assert!(ui.input(FIRST, Input::Activate));
    assert!(text(&ui).same_document(&prior));
}
