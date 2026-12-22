use crate::panel::file::tests::{model, Host};
use crate::panel::{Action, Event, OpenFile, Page, Tool};
use peel::Session;
use std::sync::Arc;

#[test]
fn file_tab_drops_its_position_after_removal_invalidation_and_non_text_loads() {
    let mut app = model(&Arc::new(Host::default()));
    app.panel.root = app.threads[&app.current].project;
    app.panel.checkout = app.threads[&app.current].reply.project_path().into();
    app.panel
        .select_file(Some(OpenFile::Project("src/guide.rs".into(), None)));
    let mut ui = Session::new(app, 1280., 740.);
    let loaded = |page| Action::Panel(Event::Loaded(Arc::new(page)));
    let text = || {
        loaded(Ok(Page::Source {
            body: "🍊\nline".into(),
            note: String::new(),
        }))
    };
    ui.dispatch(Action::Panel(Event::Open(Tool::File)));
    ui.dispatch(text());
    let contents = ui.model().panel.document.clone().unwrap();
    let location = contents.reading_position().unwrap();
    location.record(&contents, 3, 2., -5.);
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    assert!(ui.model().panel.document.is_none());
    ui.dispatch(Action::Panel(Event::Open(Tool::File)));
    ui.dispatch(text());
    let current = ui.model().panel.document.as_ref().unwrap();
    assert_eq!(
        current.reading_position().unwrap().resolve(current),
        Some((3, 2., -5.))
    );
    ui.dispatch(Action::Panel(Event::Reload));
    ui.dispatch(loaded(Err("The file moved.".into())));
    assert!(ui.model().panel.reading.is_none());
    assert!(ui.node("panel-content").is_none());
    ui.dispatch(Action::Panel(Event::Reload));
    ui.dispatch(text());
    assert!(ui
        .model()
        .panel
        .reading
        .as_ref()
        .unwrap()
        .resolve(&contents)
        .is_none());
    ui.dispatch(Action::Panel(Event::Reload));
    ui.dispatch(loaded(Ok(Page::FilePath("/fixture/guide.rs".into()))));
    assert!(ui.model().panel.reading.is_none());
    assert!(ui.model().panel.path_only);
    let node = ui.node("panel-content").unwrap();
    assert!(node.control.name().contains("File path"));
    ui.dispatch(Action::Panel(Event::Reload));
    ui.dispatch(text());
    assert!(!ui.model().panel.path_only);
    assert!(ui.model().panel.reading.is_some());
    ui.dispatch(Action::Panel(Event::Remove(Tool::File)));
    assert!(ui.model().panel.reading.is_none());
    assert!(ui.model().panel.document.is_none());
    assert!(ui.model().panel.file.is_none());
}
