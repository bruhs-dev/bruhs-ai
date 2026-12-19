use super::*;

mod hints;
use crate::panel::{Backend, Entry, Page, Read, Snapshot};
use std::{future::Future, pin::Pin, sync::Arc};

struct Project;
impl Backend for Project {
    fn mentions(&self, root: &str, query: &str) -> Result<Vec<Entry>, String> {
        assert_eq!(root, "/repo");
        Ok(["src/", "src/café.rs", "src/main.rs"]
            .into_iter()
            .filter(|path| path.contains(query))
            .map(|path| Entry {
                name: path.into(),
                path: path.into(),
                directory: path.ends_with('/'),
            })
            .collect())
    }
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("mentions must not open files")
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn project() -> (Session<Sidebar>, Log) {
    let (mut app, log) = test_model(None);
    app.panel.service = Some(Arc::new(Project));
    app.projects[0].path = "/repo".into();
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .set_project_path(Some("/repo".into()));
    (Session::new(app, 1280., 740.), log)
}

fn request(ui: &mut Session<Sidebar>) -> peel::Request<Action> {
    let mut requests = crate::chat::work(ui);
    assert_eq!(requests.len(), 1);
    requests.pop().unwrap()
}

fn complete(ui: &mut Session<Sidebar>) {
    let work = request(ui).run().unwrap();
    assert!(ui.complete(work));
}

#[test]
fn sidebar_mention_inserts_at_unicode_caret_without_sending_or_losing_the_suffix() {
    let (mut ui, log) = project();
    let source = "🍊 review @src/ before lunch";
    let end = source.find(" before").unwrap();
    assert!(
        ui.input_with_selection("draft", Input::Edit(source.into()), |_| Some((
            source.to_owned(),
            end..end
        )))
    );
    assert!(ui.node("mention-status").is_some());
    assert!(ui.input("draft", Input::Activate));
    assert!(log.borrow().is_empty());
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.input("draft", Input::Down));
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(draft(&ui), "🍊 review @src/café.rs before lunch");
    assert_eq!(
        ui.take_editor_focus(),
        Some(("draft", Some("🍊 review @src/café.rs".len())))
    );
    assert!(ui.node("draft-mentions").is_none());
    assert!(log.borrow().is_empty());
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        "🍊 review File: src/café.rs before lunch"
    );
}

#[test]
fn sidebar_mention_suppresses_emails_and_composition_and_cancels_stale_queries() {
    let (mut ui, log) = project();
    for text in ["a@src", "mail a@src", "match @src then"] {
        assert!(ui.input("draft", Input::Edit(text.into())));
        assert!(ui.take_requests().is_empty());
    }
    assert!(ui.input_with_selection("draft", Input::Edit("@composing".into()), |_| None));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("draft", Input::Edit("@s".into())));
    let timer = request(&mut ui);
    assert_eq!(timer.delay(), Some(std::time::Duration::from_millis(40)));
    assert!(ui.input("draft", Input::Edit("@sr".into())));
    assert!(timer.run().is_none());
    complete(&mut ui);
    let obsolete = request(&mut ui).run().unwrap();
    assert!(ui.input("draft", Input::Edit("@main".into())));
    assert!(!ui.complete(obsolete));
    complete(&mut ui);
    let current = request(&mut ui).run().unwrap();
    assert!(ui.input("draft", Input::Cancel));
    assert!(!ui.complete(current));
    assert_eq!(draft(&ui), "@main");
    assert!(ui.input("draft", Input::Edit("@src".into())));
    complete(&mut ui);
    let previous = request(&mut ui).run().unwrap();
    assert!(ui.input("new", Input::Activate));
    assert!(!ui.complete(previous));
    assert_eq!(draft(&ui), "");
    assert!(log.borrow().is_empty());
}

#[test]
fn sidebar_mention_click_and_queue_preserve_file_context() {
    let (mut ui, log) = project();
    send(&mut ui, "First");
    assert!(ui.input("draft", Input::Edit("Read @main".into())));
    complete(&mut ui);
    complete(&mut ui);
    let id = ui.node("draft-mentions").unwrap().selected.unwrap();
    assert!(ui.input("draft-mentions", Input::Open(id)));
    assert_eq!(draft(&ui), "Read @src/main.rs ");
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(log.borrow().len(), 1);
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(
        log.borrow()[1].borrow().request.prompt,
        "Read File: src/main.rs"
    );
}

#[test]
fn sidebar_mention_other_chat_uses_its_identity_and_excludes_the_current_chat() {
    let (model, log) = test_model(None);
    let original = model.current.clone();
    let title = model.threads[&original].title.clone();
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("draft", Input::Edit("See @".into())));
    let Control::List { rows, .. } = &ui.node("draft-mentions").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(draft(&ui), format!("See @{title} "));
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        format!("See Thread \"{title}\" ({original})")
    );
}

#[test]
fn sidebar_mention_return_after_moving_the_caret_cannot_change_the_old_token() {
    let (mut ui, log) = project();
    let source = "Read @main";
    assert!(ui.input("draft", Input::Edit(source.into())));
    complete(&mut ui);
    complete(&mut ui);
    assert!(ui.input_with_selection("draft", Input::Activate, |_| Some((source.into(), 0..0))));
    assert_eq!(draft(&ui), source, "stale mention changed the draft");
    assert!(ui.node("draft-mentions").is_none());
    assert!(log.borrow().is_empty());
}
