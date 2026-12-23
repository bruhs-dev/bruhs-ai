use super::super::tests::{finish, history, open, threads, Fake};
use super::*;
use crate::chat::devices::Remote;
use bruhs_models::{
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::*,
};
use peel::{Control, Input, Session};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    Mutex,
};

#[derive(Default)]
struct Shared {
    inner: Fake,
    changed: AtomicBool,
    denied: AtomicBool,
    read_only: AtomicBool,
    busy: AtomicBool,
    unconfirmed: AtomicBool,
    reconnects: AtomicUsize,
    sent: Mutex<Vec<Reply>>,
}

impl Host for Shared {
    fn linked_sources(&self) -> Arc<[Source]> {
        let mut host = self.inner.linked_sources()[0].clone();
        host.address = if self.changed.load(Relaxed) {
            "SSH · another.invalid:22"
        } else {
            "SSH · orchard.invalid:22"
        }
        .into();
        Arc::from([host])
    }
    fn can_reconnect(&self, id: Uuid) -> bool {
        id == Uuid::from_u128(1)
    }
    fn reconnect_link(&self, id: Uuid, pending: Weak<()>) -> Result<(), String> {
        assert!(self.can_reconnect(id) && pending.upgrade().is_some());
        self.reconnects.fetch_add(1, Relaxed);
        Ok(())
    }
    fn read_link(&self, id: Uuid, request: Request) -> Result<Content, String> {
        if self.denied.load(Relaxed) {
            return Err("Access unavailable".into());
        }
        let mut content = self.inner.read_link(id, request)?;
        if let Content::Project(thread) = &mut content {
            if !self.busy.load(Relaxed) {
                thread.state = TaskState::Completed
            }
        }
        if self.read_only.load(Relaxed) || matches!(content, Content::Inventory(_)) {
            Ok(content)
        } else {
            Ok(Content::WithReply(Box::new(content)))
        }
    }
    fn reply_link(&self, id: Uuid, reply: Reply, pending: Weak<()>) -> Result<Uuid, String> {
        assert_eq!(id, Uuid::from_u128(1));
        assert!(pending.upgrade().is_some());
        let receipt = reply.payload.request_id;
        self.sent.lock().expect("fixture").push(reply);
        Ok(if self.unconfirmed.load(Relaxed) {
            Uuid::nil()
        } else {
            receipt
        })
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        Ok(LocalToolsSnapshot::default())
    }
    fn set_grant(&self, _: GrantRequest, _: Option<&str>) -> Result<(), String> {
        unreachable!()
    }
    fn inventory(&self, _: &str) -> Result<DeviceInventory, String> {
        unreachable!()
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        unreachable!()
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        Ok(SimlockPoolSnapshot::default())
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}

fn fixture() -> (Session<Sidebar>, Arc<Shared>) {
    let host = Arc::new(Shared::default());
    let mut model = crate::chat::build(
        "Local".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.dock.devices = Some(host.clone());
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    (ui, host)
}
fn begin() -> (Session<Sidebar>, Arc<Shared>) {
    let (mut ui, host) = fixture();
    ui.dispatch(Action::Projects);
    assert!(ui.input("linked-projects", Input::Activate));
    (ui, host)
}
fn read(ui: &mut Session<Sidebar>, index: usize) {
    threads(ui);
    open(ui, index);
    finish(ui);
}
fn value(ui: &Session<Sidebar>) -> String {
    let Control::Editor { value, .. } = &ui.node(FIELD).expect("editor").control else {
        panic!("editor")
    };
    value.clone()
}
fn send(ui: &mut Session<Sidebar>) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(WRITE))
        .expect("write");
    assert!(ui.complete(job.run().expect("reply")));
    finish(ui)
}

#[test]
fn scheduled_reply_wrong_receipt_reuses_request_id_and_keeps_edits_during_retry() {
    let (mut ui, host) = begin();
    read(&mut ui, 1);
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert!(!ui.input(SEND, Input::Activate));
    assert!(ui.input(FIELD, Input::Edit("  Review logs  ".into())));
    host.unconfirmed.store(true, Relaxed);
    assert!(ui.input(SEND, Input::Activate));
    assert!(!ui.input(SEND, Input::Activate));
    assert!(!ui.input("linked-refresh", Input::Activate));
    assert!(ui.dismiss_dialog());
    send(&mut ui);
    assert_eq!(value(&ui), "  Review logs  ");
    host.unconfirmed.store(false, Relaxed);
    assert!(ui.input(SEND, Input::Activate));
    assert!(ui.input(FIELD, Input::Edit("Additional detail".into())));
    send(&mut ui);
    assert_eq!(value(&ui), "Additional detail");
    let sent = std::mem::take(&mut *host.sent.lock().expect("fixture"));
    assert_eq!(sent.len(), 2);
    assert!(!sent[0].retry && sent[1].retry);
    assert_eq!(sent[0].path, "/remote");
    assert!(matches!(&sent[0].thread,Thread::Scheduled{task,..}if task=="nightly"));
    assert!(sent[0].thread.matches(&sent[1].thread));
    assert_eq!(sent[0].payload.message, "Review logs");
    assert_eq!(sent[0].payload.request_id, sent[1].payload.request_id);
    assert!(!sent[0].payload.request_id.is_nil());
}

#[test]
fn linked_project_reply_waits_for_idle_and_stale_send_cannot_target_a_new_thread() {
    let (mut ui, host) = begin();
    host.busy.store(true, Relaxed);
    read(&mut ui, 0);
    assert!(ui.input(FIELD, Input::Edit("Follow up".into())));
    assert!(!ui.input(SEND, Input::Activate));
    host.busy.store(false, Relaxed);
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(&mut ui);
    let Control::Editor {
        submit: Some(action),
        ..
    } = &ui.node(FIELD).expect("fixture").control
    else {
        panic!("submit")
    };
    let stale = action.clone();
    ui.dispatch(stale.clone());
    send(&mut ui);
    assert!(value(&ui).is_empty());
    assert!(ui.dismiss_dialog());
    open(&mut ui, 1);
    finish(&mut ui);
    let requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].key(), Some("linked-follow"));
    assert_eq!(requests[0].delay(), Some(std::time::Duration::from_secs(5)));
    assert!(ui.input(FIELD, Input::Edit("Next conversation".into())));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    let sent = std::mem::take(&mut *host.sent.lock().expect("fixture"));
    assert_eq!(sent.len(), 1);
    assert!(matches!(sent[0].thread, Thread::Project(_)));
}

#[test]
fn linked_draft_survives_access_loss_and_reconnect_until_discarded_explicitly() {
    let (mut ui, host) = begin();
    read(&mut ui, 1);
    assert!(ui.input(FIELD, Input::Edit("Keep this".into())));
    host.denied.store(true, Relaxed);
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert_eq!(value(&ui), "Keep this");
    assert!(!ui.input(SEND, Input::Activate));
    assert_eq!(host.reconnects.load(Relaxed), 0);
    host.denied.store(false, Relaxed);
    host.read_only.store(true, Relaxed);
    assert!(ui.input("linked-reconnect", Input::Activate));
    finish(&mut ui);
    assert_eq!(host.reconnects.load(Relaxed), 1);
    assert!(history(&ui).contains("Builds passed"));
    assert_eq!(value(&ui), "Keep this");
    assert!(!ui.input(SEND, Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("linked-keep", Input::Activate));
    assert_eq!(value(&ui), "Keep this");
    assert!(ui.dismiss_dialog());
    assert!(ui.input("linked-discard", Input::Activate));
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(ui.node(FIELD).is_none());
    assert!(host.sent.lock().expect("fixture").is_empty());
}

#[test]
fn linked_host_replaced_before_dispatch_neither_sends_nor_reconnects() {
    let (mut ui, host) = begin();
    read(&mut ui, 1);
    assert!(ui.input(FIELD, Input::Edit("Private".into())));
    assert!(ui.input(SEND, Input::Activate));
    host.changed.store(true, Relaxed);
    send(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert_eq!(value(&ui), "Private");
    assert!(ui.input("linked-reconnect", Input::Activate));
    finish(&mut ui);
    assert_eq!(host.reconnects.load(Relaxed), 0);
    assert!(host.sent.lock().expect("fixture").is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.input("linked-discard", Input::Activate));
    assert!(ui.node(FIELD).is_none());
    assert!(ui.node("linked-history").is_none());
}

#[test]
fn settings_navigation_cannot_silently_drop_a_linked_reply() {
    let (mut ui, host) = fixture();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-devices", Input::Activate));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("settings-device-read"))
        .expect("fixture");
    assert!(ui.complete(job.run().expect("fixture")));
    assert!(ui.input("linked-projects", Input::Activate));
    read(&mut ui, 1);
    assert!(ui.input(FIELD, Input::Edit("Still drafting".into())));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(
        ui.node("linked-discard-prompt").is_some(),
        "switching settings silently dropped the unsent reply"
    );
    assert!(ui.input("linked-keep", Input::Activate));
    assert_eq!(value(&ui), "Still drafting");
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input("linked-discard", Input::Activate));
    assert!(ui.node("width-heading").is_some());
    assert!(host.sent.lock().expect("fixture").is_empty());
}

#[test]
fn running_linked_project_can_be_stopped_only_with_the_hosts_thread_grant() {
    let (mut ui, host) = begin();
    host.busy.store(true, Relaxed);
    read(&mut ui, 0);
    assert!(
        ui.node("linked-stop").is_some(),
        "active shared project has no Stop action"
    );
    assert!(!ui.input(SEND, Input::Activate));
    host.read_only.store(true, Relaxed);
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("linked-stop").is_none());
    assert!(ui.node(FIELD).is_none());
    assert!(host.sent.lock().expect("fixture").is_empty());
}

#[test]
fn linked_schedule_receives_updates_automatically_and_checks_access_before_displaying_them() {
    let (mut ui, host) = begin();
    read(&mut ui, 1);
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert!(ui.input(FIELD, Input::Edit("Keep my next reply".into())));
    let next = |ui: &mut Session<Sidebar>| {
        ui.take_requests()
            .into_iter()
            .find(|r| r.key() == Some("linked-follow"))
            .expect("A visible shared schedule must follow its conversation")
    };
    for allowed in [false, true] {
        let timer = next(&mut ui);
        assert!(ui.complete(timer.run().unwrap()));
        host.read_only.store(!allowed, Relaxed);
        let update = next(&mut ui).run().unwrap();
        assert!(ui.complete(update));
        assert_eq!(value(&ui), "Keep my next reply");
        assert_eq!(ui.take_focus(), None);
        assert!(history(&ui).contains("Check builds"));
        assert_eq!(
            ui.node(SEND).is_some_and(|n| n.control.is_enabled()),
            allowed
        );
    }
    let timer = next(&mut ui);
    assert!(ui.complete(timer.run().unwrap()));
    let reply = next(&mut ui).run().unwrap();
    host.changed.store(true, Relaxed);
    assert!(ui.complete(reply));
    assert!(ui.node("linked-history").is_none());
    assert_eq!(value(&ui), "Keep my next reply");
    assert!(!ui.input(SEND, Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(host.sent.lock().unwrap().is_empty());
}

#[test]
fn linked_schedule_reconnect_and_dismissal_invalidate_in_flight_history() {
    let (mut ui, host) = begin();
    host.read_only.store(true, Relaxed);
    read(&mut ui, 1);
    let pending = |ui: &mut Session<Sidebar>| {
        let timer = ui
            .take_requests()
            .into_iter()
            .find(|r| r.key() == Some("linked-follow"))
            .expect("read-only schedule timer");
        assert!(ui.complete(timer.run().unwrap()));
        ui.take_requests()
            .into_iter()
            .find(|r| r.key() == Some("linked-follow"))
            .expect("background read")
    };
    let late = pending(&mut ui).run().unwrap();
    host.read_only.store(false, Relaxed);
    assert!(ui.input("linked-reconnect", Input::Activate));
    finish(&mut ui);
    assert!(!ui.complete(late));
    assert!(ui.node(FIELD).is_some());
    let request = pending(&mut ui);
    assert!(ui.dismiss_dialog());
    assert!(request.run().is_none());
    assert!(ui.node("linked-history").is_none());
    assert!(ui.take_requests().is_empty());
    assert_eq!(host.reconnects.load(Relaxed), 1);
}

#[test]
fn linked_task_reader_uses_available_height_and_keeps_the_reply_visible_when_resized() {
    let (mut ui, _host) = fixture();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-devices", Input::Activate));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("settings-device-read"))
        .unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert!(ui.input("linked-projects", Input::Activate));
    read(&mut ui, 1);
    assert!(ui.input(FIELD, Input::Edit("Which build number?".into())));
    let tall = ui.node("linked-history").unwrap().bounds.height;
    assert!(
        tall >= 420.,
        "Shared task messages must fill the available Settings height, got {tall}"
    );
    ui.resize(660., 480.);
    let access = ui.node("linked-permission").unwrap();
    assert_eq!(access.control.name(), "Replies enabled");
    assert!(access.bounds.width >= 120.);
    let compact = ui.node("linked-history").unwrap().bounds;
    let reply = ui.node(FIELD).unwrap().bounds;
    assert!(compact.height >= 120. && compact.height < tall);
    assert!(compact.y + compact.height <= reply.y);
    assert!(
        reply.height >= 58. && reply.y + reply.height <= 480.,
        "{reply:?}"
    );
    assert_eq!(value(&ui), "Which build number?");
    ui.resize(1250., 810.);
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("linked-history").unwrap().bounds.height >= tall + 40.);
}

#[cfg(target_os = "macos")]
#[test]
fn linked_scheduled_workspace_shows_the_thread_title_and_full_width_reply_above_send() {
    let (mut ui, host) = begin();
    read(&mut ui, 1);
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert!(ui.input(FIELD, Input::Edit("Keep this draft".into())));
    for (width, height) in [(1280., 820.), (660., 480.)] {
        ui.resize(width, height);
        let history = ui.node("linked-history").unwrap().bounds;
        let editor = ui.node(FIELD).unwrap().bounds;
        let send = ui.node(SEND).unwrap();
        assert!(
            editor.y + editor.height <= send.bounds.y,
            "A scheduled reply needs a full-width editor with Send reply below"
        );
        assert_eq!(send.control.name(), "Send reply");
        assert!((history.width - editor.width).abs() <= 2.);
        assert!(editor.height >= 68. && history.height >= 120.);
        assert!(send.bounds.y + send.bounds.height <= height);
        assert_eq!(ui.node("linked-title").unwrap().control.name(), "Updates");
        assert_eq!(ui.node("linked-host").unwrap().control.name(), "Lab");
        assert_eq!(value(&ui), "Keep this draft");
        assert!(ui.node("linked-refresh").is_some());
        assert!(ui.node("linked-reconnect").is_some());
    }
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    assert_eq!(value(&ui), "Keep this draft");
    assert!(history(&ui).contains("Check builds"));
    assert!(ui.input("linked-back", Input::Activate));
    assert!(ui.input("linked-keep", Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert_eq!(value(&ui), "Keep this draft");
    assert!(host.sent.lock().unwrap().is_empty());
}
