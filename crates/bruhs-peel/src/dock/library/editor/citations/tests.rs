use super::*;
use peel::{App, Control, Input, Session};

struct Picker(Panel);

impl App for Picker {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(260., 185.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::Citations(field)))) = action else {
            panic!("unexpected picker action")
        };
        self.0.update(field, cx);
    }
}

fn citation(id: &str) -> KnowledgeCitation {
    KnowledgeCitation {
        clip_id: id.into(),
        locator: format!("{id}, p. 18"),
        note: format!("A note on {id}"),
    }
}

fn picker(saved: &[&str], cited: &[&str]) -> Session<Picker> {
    let mut doc = KnowledgeDocument::new("Research", "", 1);
    doc.citations = cited.iter().map(|id| citation(id)).collect();
    let sources = saved
        .iter()
        .map(|&name| {
            let mut source = SourceClip::new(name, "https://example.invalid", "", 2);
            source.id = name.into();
            source
        })
        .collect::<Vec<_>>();
    let data = Content::Knowledge(Documents {
        source_index: Index::sources(&sources),
        sources,
        documents: Vec::new(),
        document_index: Index::default(),
    });
    Session::new(
        Picker(Panel::new(Arc::new(doc), Arc::new(data))),
        260.,
        185.,
    )
}

fn rows(ui: &Session<Picker>, key: Key) -> &Rows {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!("missing citation rows");
    };
    rows
}

#[test]
fn search_and_keyboard_add_once_and_leave_cited_rows_alone_while_filtering() {
    let mut ui = picker(&["Other", "Été A", "Été B", "Été B"], &["Other"]);
    let cited = rows(&ui, CITED).clone();
    assert_eq!(rows(&ui, SOURCES).items().len(), 2);
    assert!(ui.input(FIRST, Input::Edit(" été ".into())));
    assert!(cited.same_snapshot(rows(&ui, CITED)));
    assert!(!ui.model().0.dirty());
    let second = rows(&ui, SOURCES).items()[1].id;
    assert!(ui.input(FIRST, Input::Down));
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(!ui.input(SOURCES, Input::Open(second)));
    ui.dispatch(field(Field::Add(second)));
    assert_eq!(
        ui.model().0.citations(),
        &[
            citation("Other"),
            KnowledgeCitation {
                clip_id: "Été B".into(),
                note: String::new(),
                locator: String::new(),
            }
        ]
    );
    assert!(ui.input(FIRST, Input::Edit("nothing matches".into())));
    assert!(ui.node(SOURCES).is_none());
    assert!(!ui.input(FIRST, Input::Activate));
    assert!(ui.input(FIRST, Input::Cancel));
    assert!(ui.node(SOURCES).is_some());
    assert!(ui.node("citation-clear").is_none());
}

#[test]
fn removal_and_restore_preserve_metadata_original_order_and_missing_references() {
    let mut ui = picker(&["B", "A", "New"], &["A", "Old", "B"]);
    let original = ui.model().0.original().clone();
    assert!(ui.input(FIRST, Input::Activate));
    let added = ui.model().0.citations()[3].clone();
    assert_eq!(added.clip_id, "New");
    let first = rows(&ui, CITED).items()[0].id;
    let missing = rows(&ui, CITED).items()[1].id;
    assert!(ui.input(CITED, Input::Open(first)));
    assert_eq!(ui.take_focus(), Some(CITED));
    assert_eq!(
        ui.model().0.citations(),
        &[citation("Old"), citation("B"), added.clone()]
    );
    assert!(ui.input(CITED, Input::Open(missing)));
    assert!(ui.input(SOURCES, Input::Open(missing)));
    assert!(ui.input(SOURCES, Input::Open(first)));
    assert_eq!(
        &ui.model().0.citations()[..3],
        original.citations.as_slice()
    );
    assert_eq!(ui.model().0.citations()[3], added);
    assert!(ui.model().0.dirty());
    let last = rows(&ui, CITED).items()[3].id;
    assert!(ui.input(CITED, Input::Open(last)));
    assert!(!ui.model().0.dirty());
    assert!(Arc::ptr_eq(ui.model().0.original(), &original));
}

#[test]
fn compact_and_wide_lists_retain_rows_and_focus_when_last_citation_is_removed() {
    let mut ui = picker(&["Source", "Second"], &["Source"]);
    let sources = rows(&ui, SOURCES).clone();
    let cited = rows(&ui, CITED).clone();
    for (w, h) in [(260., 185.), (680., 420.)] {
        ui.resize(w, h);
        for key in [SOURCES, CITED] {
            let bounds = ui.node(key).unwrap().bounds;
            assert!(bounds.width >= 240. && bounds.height >= 48.);
            assert!(bounds.x + bounds.width <= w && bounds.y + bounds.height <= h);
        }
        assert!(sources.same_snapshot(rows(&ui, SOURCES)));
        assert!(cited.same_snapshot(rows(&ui, CITED)));
    }
    assert!(ui.input(CITED, Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(ui.node(CITED).is_none());
    assert!(ui.model().0.citations().is_empty());
    assert_eq!(rows(&ui, SOURCES).items().len(), 2);
}

#[test]
fn missing_sources_can_be_restored_even_when_the_library_has_no_clips() {
    let mut ui = picker(&[], &["Lost", "Other", "Lost"]);
    assert!(ui.node(SOURCES).is_none());
    assert!(!ui.model().0.dirty());
    assert_eq!(rows(&ui, CITED).items().len(), 2);
    assert!(ui.input(CITED, Input::Activate));
    assert_eq!(ui.model().0.citations(), &[citation("Other")]);
    let item = &rows(&ui, SOURCES).items()[0];
    assert_eq!(item.trailing.as_deref(), Some("Restore"));
    assert!(ui.input(FIRST, Input::Activate));
    assert!(!ui.model().0.dirty());
    assert_eq!(
        ui.model().0.citations(),
        &[citation("Lost"), citation("Other"), citation("Lost")]
    );
}

fn link(kind: KnowledgeLinkKind, id: &str, label: &str) -> KnowledgeLink {
    KnowledgeLink {
        kind,
        target_id: id.into(),
        label: label.into(),
    }
}

fn links(saved: Vec<KnowledgeLink>, connected: Vec<KnowledgeLink>) -> Session<Picker> {
    let mut document = KnowledgeDocument::new("Research", "", 1);
    document.id = "current".into();
    document.links = connected;
    document.citations.push(citation("Unrelated"));
    Session::new(
        Picker(Panel::for_links(Arc::new(document), saved)),
        260.,
        185.,
    )
}

#[test]
fn link_choices_distinguish_kinds_and_filter_by_group_or_title() {
    use KnowledgeLinkKind::{Document, Project, Task};
    let project = link(Project, "current", "Orchard");
    let task = link(Task, "current", "Plant seeds");
    let mut ui = links(
        vec![
            link(Document, "current", "Research"),
            task.clone(),
            link(Task, "current", "Duplicate"),
            project.clone(),
        ],
        vec![],
    );
    assert_eq!(ui.node(FIRST).unwrap().control.name(), "Search records");
    assert_eq!(ui.node(SOURCES).unwrap().control.name(), "Connect a record");
    assert_eq!(rows(&ui, SOURCES).items().len(), 2);
    assert!(ui.input(FIRST, Input::Edit(" pROJect ".into())));
    assert_eq!(rows(&ui, SOURCES).items().len(), 1);
    assert_eq!(
        rows(&ui, SOURCES).items()[0].detail.as_deref(),
        Some("Project")
    );
    assert!(!ui.model().0.dirty());
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(ui.input(FIRST, Input::Edit("seeds".into())));
    assert!(ui.input(FIRST, Input::Activate));
    assert!(ui.input(FIRST, Input::Cancel));
    assert!(ui.node(SOURCES).is_none());
    assert_eq!(ui.model().0.links().unwrap(), &[project, task]);
    assert_eq!(ui.node(CITED).unwrap().control.name(), "Remove a link");
    assert_eq!(ui.model().0.original().citations, [citation("Unrelated")]);
    assert!(ui.model().0.dirty());
}

#[test]
fn link_restoration_preserves_snapshot_labels_and_missing_records_in_order() {
    use KnowledgeLinkKind::{Document, Meeting, Person};
    let prior = vec![
        link(Person, "id", "Original name"),
        link(Meeting, "gone", "Kickoff"),
    ];
    let mut ui = links(
        vec![
            link(Person, "id", "New name"),
            link(Document, "other", "Notes"),
        ],
        prior.clone(),
    );
    assert!(!ui.model().0.dirty());
    let first = rows(&ui, CITED).items()[0].id;
    let missing = rows(&ui, CITED).items()[1].id;
    assert!(ui.input(CITED, Input::Open(first)));
    assert!(ui.input(CITED, Input::Open(missing)));
    assert!(ui.model().0.links().unwrap().is_empty());
    assert!(ui.input(SOURCES, Input::Open(missing)));
    ui.dispatch(field(Field::Add(missing)));
    assert!(ui.input(SOURCES, Input::Open(first)));
    assert!(!ui.model().0.dirty());
    assert_eq!(ui.model().0.links().unwrap(), prior.as_slice());
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.model().0.links().unwrap().len(), 3);
    assert_eq!(&ui.model().0.links().unwrap()[..2], prior.as_slice());
    assert!(picker(&["Source"], &[]).model().0.links().is_none());
}
