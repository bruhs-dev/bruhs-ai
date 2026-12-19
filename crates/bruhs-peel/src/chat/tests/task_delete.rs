use super::*;
use crate::chat::TaskThreadHost;
use std::collections::BTreeSet;

struct Deletes;

impl TaskThreadHost for Deletes {
    fn delete(&self, _: &str, _: &BTreeSet<String>) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_thread_that_starts_a_turn_while_its_tasks_are_deleted_stays_linked_and_says_so() {
    let (mut model, log) = test_model(None);
    let id = model.current.clone();
    model.task_linked.insert(id.clone());
    model.task_threads.host = Some(std::sync::Arc::new(Deletes));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "first");
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    let key = ui.model().threads[&id].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    send(&mut ui, "second");
    assert_eq!(log.borrow().len(), 2);
    for request in ui.take_requests() {
        if request.key() == Some("task-thread-delete") {
            let done = request.run().expect("deleted");
            ui.complete(done);
        }
    }
    assert!(ui.model().threads.contains_key(&id));
    assert!(
        ui.model().task_linked.contains(&id),
        "Delete stays available once the turn ends"
    );
    assert_eq!(
        ui.node("task-thread-failed-reason")
            .map(|node| node.control.name().to_owned())
            .as_deref(),
        Some(
            "The conversation is still running, so it was kept. Delete it again when it finishes."
        )
    );
    assert_eq!(ui.take_focus(), Some("task-thread-failed-ok"));
}
