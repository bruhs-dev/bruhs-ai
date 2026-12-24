use super::super::tests::{finish, open, threads, Fake};
use super::*;
use crate::chat::devices::Remote;
use bruhs_models::{
    agent::AgentProvider,
    delivery::writer_catalog::WriterCliModel,
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    local_tools::*,
};
use peel::{Control, Input, Session};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    Mutex,
};

#[derive(Default)]
struct Hosted {
    fixture: Fake,
    sent: Mutex<Vec<Reply>>,
    actions: Mutex<Vec<Decision>>,
    uploads: AtomicUsize,
    changed: AtomicBool,
    receipts: AtomicBool,
    running: AtomicBool,
    renamed: AtomicBool,
    allow: AtomicBool,
}
impl Host for Hosted {
    fn linked_sources(&self) -> Arc<[Source]> {
        let mut sources = self.fixture.linked_sources();
        if self.changed.load(Relaxed) {
            Arc::make_mut(&mut sources)[0].address = "https://other.invalid".into()
        }
        sources
    }
    fn read_link(&self, id: Uuid, request: Request) -> Result<Content, String> {
        let mut result = self.fixture.read_link(id, request)?;
        if let Content::Project(thread) = &mut result {
            if self.renamed.load(Relaxed) {
                thread.title = "Simulator review · 東京".into();
            }
            thread.state = if self.running.load(Relaxed) {
                TaskState::WaitingApproval
            } else {
                TaskState::Completed
            };
            if thread.state == TaskState::WaitingApproval {
                thread.approvals.push(PendingApproval {
                    id: "build-review".into(),
                    tool: "Build".into(),
                    input: serde_json::json!({"target":"Simulator"}),
                });
            }
        }
        if self.allow.load(Relaxed) {
            Ok(Content::WithReply(Box::new(result)))
        } else {
            Ok(result)
        }
    }
    fn reply_link(&self, _: Uuid, reply: Reply, token: Weak<()>) -> Result<Uuid, String> {
        assert!(token.upgrade().is_some());
        let id = reply.payload.request_id;
        self.sent.lock().expect("fixture").push(reply);
        Ok(if self.receipts.load(Relaxed) {
            id
        } else {
            Uuid::nil()
        })
    }
    fn project_link(
        &self,
        id: Uuid,
        operation: Operation,
        token: Weak<()>,
    ) -> Result<Update, String> {
        assert_eq!(id, Uuid::from_u128(1));
        assert!(token.upgrade().is_some());
        match operation {
            Operation::Checkout(path) => {
                assert_eq!(path, "/remote");
                Ok(Update::Checkout(CheckoutContext {
                    path,
                    model: "fixture".into(),
                    branch: Some("review".into()),
                }))
            }
            Operation::Models(target) => {
                assert_eq!(target.thread.checkout.path, "/remote");
                Ok(Update::Models(WriterCatalog {
                    models: [("gpt-5.4", "Codex"), ("starred", "Later")]
                        .map(|(id, label)| WriterCliModel {
                            id: id.into(),
                            label: label.into(),
                            provider: AgentProvider::Codex,
                            options: vec![],
                            is_legacy: false,
                        })
                        .into(),
                }))
            }
            Operation::Upload {
                target,
                path,
                prior,
            } => {
                assert!(prior.is_empty());
                assert_eq!(target.thread.checkout.path, "/remote");
                assert_eq!(path.to_str(), Some("/synthetic/report.txt"));
                self.uploads.fetch_add(1, Relaxed);
                Ok(Update::Uploaded(LinkedAttachment {
                    id: "fixture".into(),
                    name: "report.txt".into(),
                    bytes: 32,
                }))
            }
            Operation::Act(target, decision) => {
                assert!(!target.fresh);
                self.actions.lock().expect("fixture").push(decision);
                Ok(Update::Acted(target.thread.id))
            }
        }
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        unreachable!()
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
        unreachable!()
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        unreachable!()
    }
}
fn begin(allow: bool) -> (Session<Sidebar>, Arc<Hosted>) {
    begin_with(allow, |_| {})
}
fn begin_with(allow: bool, edit: impl FnOnce(&mut Sidebar)) -> (Session<Sidebar>, Arc<Hosted>) {
    let host = Arc::new(Hosted::default());
    host.allow.store(allow, Relaxed);
    let mut model = crate::chat::build(
        "Local".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.dock.devices = Some(host.clone());
    edit(&mut model);
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    ui.dispatch(Action::Projects);
    press(&mut ui, "linked-projects");
    threads(&mut ui);
    (ui, host)
}
fn press(ui: &mut Session<Sidebar>, key: &'static str) {
    assert!(ui.input(key, Input::Activate), "{key}")
}
fn run(ui: &mut Session<Sidebar>, key: &str) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(key))
        .unwrap_or_else(|| panic!("job {key}"));
    assert!(ui.complete(job.run().expect("worker")));
}
fn choose(ui: &mut Session<Sidebar>, index: usize) {
    let Control::List { rows, .. } = &ui.node(CHOICES).expect("choices").control else {
        panic!("list")
    };
    let id = rows.items()[index].id;
    assert!(ui.input(CHOICES, Input::Open(id)))
}
fn select_file(ui: &mut Session<Sidebar>) {
    press(ui, "linked-files");
    press(ui, "linked-select-files");
    let picker = ui.take_file_prompt().expect("file picker");
    assert!(ui.complete(
        picker
            .finish(Ok(vec!["/synthetic/report.txt".into()]))
            .expect("selection")
    ));
    assert!(ui.node("linked-file-review").is_some());
}

#[test]
fn new_project_binds_checkout_model_options_files_and_retries_the_same_start() {
    let (mut ui, host) = begin(true);
    press(&mut ui, "linked-new-thread");
    run(&mut ui, WORK);
    assert_eq!(ui.take_focus(), Some(FIELD));
    press(&mut ui, "linked-model-picker");
    run(&mut ui, WORK);
    choose(&mut ui, 0);
    press(&mut ui, "linked-model-options");
    choose(&mut ui, 1);
    select_file(&mut ui);
    assert_eq!(host.uploads.load(Relaxed), 0);
    press(&mut ui, "linked-upload");
    run(&mut ui, WORK);
    assert!(ui.input(FIELD, Input::Edit("Review the build".into())));
    press(&mut ui, "linked-send");
    run(&mut ui, "linked-reply-write");
    assert!(!ui.input("linked-files", Input::Activate));
    assert!(ui.input(FIELD, Input::Edit("Different task".into())));
    assert!(!ui.input("linked-send", Input::Activate));
    assert!(ui.input(FIELD, Input::Edit("Review the build".into())));
    host.receipts.store(true, Relaxed);
    press(&mut ui, "linked-send");
    run(&mut ui, "linked-reply-write");
    finish(&mut ui);
    assert!(ui.node("linked-history").is_some());
    let sent = std::mem::take(&mut *host.sent.lock().expect("fixture"));
    assert_eq!(sent.len(), 2);
    assert!(sent[1].retry && sent[0].thread.matches(&sent[1].thread));
    assert_eq!(sent[0].attachments, sent[1].attachments);
    assert_eq!(sent[1].attachments[0].name, "report.txt");
    let Thread::Project(t) = &sent[1].thread else {
        panic!("project")
    };
    assert_eq!(t.checkout.model, "gpt-5.4");
    assert_eq!(t.checkout.branch.as_deref(), Some("review"));
    assert_eq!(
        sent[1]
            .start
            .as_ref()
            .expect("options")
            .configured(OptionKind::Effort),
        Some("medium")
    );
    assert!(ui.dismiss_dialog());
    open(&mut ui, 2);
    finish(&mut ui);
    assert!(ui.node("linked-history").is_some());
}

#[test]
fn new_thread_requires_authorized_inventory_and_discard_removes_the_unsent_row() {
    let (ui, _) = begin(false);
    assert!(ui.node("linked-new-thread").is_none());
    let (mut ui, host) = begin(true);
    press(&mut ui, "linked-new-thread");
    run(&mut ui, WORK);
    assert!(ui.input(FIELD, Input::Edit("Prompt".into())));
    assert!(ui.dismiss_dialog());
    press(&mut ui, "linked-discard");
    let Control::List { rows, .. } = &ui.node(LIST).expect("threads").control else {
        panic!("list")
    };
    assert_eq!(rows.items().len(), 2);
    assert!(host.sent.lock().expect("fixture").is_empty());
}
#[test]
fn linked_project_shows_the_pending_request_and_revalidates_each_inline_decision() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    let key = "linked-decision-input";
    let Some(Control::Document { text, .. }) = ui.node(key).map(|n| &n.control) else {
        panic!("The project hid the pending request behind Review")
    };
    assert!(text.text().contains("Simulator"));
    let btn = "linked-decision-allow";
    let Control::Button { action, .. } = &ui.node(btn).unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.node("linked-history").unwrap().bounds.height > 250.);
    assert!(ui.node(key).unwrap().bounds.y < ui.node(btn).unwrap().bounds.y);
    assert!(ui.node(btn).unwrap().bounds.y < ui.node(FIELD).unwrap().bounds.y);
    ui.resize(395., 460.);
    assert!(ui.node(btn).is_none());
    assert!(ui.node("linked-review").is_some());
    press(&mut ui, "linked-review");
    ui.dispatch(stale.clone());
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|r| r.key() != Some(WORK)));
    assert!(ui.dismiss_dialog());
    ui.resize(1250., 810.);
    ui.dispatch(stale);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|r| r.key() != Some(WORK)));
    press(&mut ui, "linked-decision-deny");
    run(&mut ui, WORK);
    finish(&mut ui);
    let actions = host.actions.lock().unwrap();
    assert!(
        matches!(&actions[..],[Decision::Approval{expected,allow:false}]if expected.id=="build-review" && expected.input["target"]=="Simulator")
    );
    drop(actions);
    assert!(host.sent.lock().unwrap().is_empty());
}

#[test]
fn reviewed_actions_reject_old_confirmations_and_changed_hosts() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    press(&mut ui, "linked-review");
    assert!(ui.node("linked-review-input").is_some());
    let Control::Button { action, .. } = &ui.node("linked-approval-allow").expect("allow").control
    else {
        panic!("button")
    };
    let stale = action.clone();
    assert!(ui.dismiss_dialog());
    press(&mut ui, "linked-review");
    ui.dispatch(stale);
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.key() != Some(WORK)));
    press(&mut ui, "linked-approval-deny");
    run(&mut ui, WORK);
    finish(&mut ui);
    let actions = std::mem::take(&mut *host.actions.lock().expect("actions"));
    assert!(
        matches!(&actions[..],[Decision::Approval{expected,allow:false}]if expected.id=="build-review")
    );
    press(&mut ui, "linked-stop");
    assert!(ui.dismiss_dialog());
    press(&mut ui, "linked-stop");
    press(&mut ui, "linked-stop-confirm");
    host.changed.store(true, Relaxed);
    run(&mut ui, WORK);
    finish(&mut ui);
    assert!(host.actions.lock().expect("fixture").is_empty());
    assert!(ui.node("linked-history").is_none());
}
#[test]
fn existing_file_only_reply_waits_for_review_and_allows_removal() {
    let (mut ui, host) = begin(true);
    open(&mut ui, 0);
    finish(&mut ui);
    select_file(&mut ui);
    assert!(ui.dismiss_dialog());
    assert_eq!(host.uploads.load(Relaxed), 0);
    select_file(&mut ui);
    press(&mut ui, "linked-upload");
    run(&mut ui, WORK);
    press(&mut ui, "linked-files");
    choose(&mut ui, 0);
    assert!(ui.dismiss_dialog());
    assert!(!ui.input("linked-send", Input::Activate));
    select_file(&mut ui);
    press(&mut ui, "linked-upload");
    run(&mut ui, WORK);
    host.receipts.store(true, Relaxed);
    press(&mut ui, "linked-send");
    run(&mut ui, "linked-reply-write");
    finish(&mut ui);
    let sent = std::mem::take(&mut *host.sent.lock().expect("sent"));
    assert_eq!(sent.len(), 1);
    assert!(sent[0].payload.message.is_empty() && sent[0].start.is_none());
    assert_eq!(sent[0].attachments.len(), 1);
}

#[test]
fn active_project_refresh_keeps_unsent_text_and_stops_when_idle_or_closed() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(ui.input(FIELD, Input::Edit("Unsent follow-up".into())));
    run(&mut ui, "linked-follow");
    host.running.store(false, Relaxed);
    run(&mut ui, "linked-follow");
    assert!(ui.node("linked-stop").is_none());
    assert!(
        matches!(&ui.node(FIELD).expect("reply").control,Control::Editor{value,..}if value=="Unsent follow-up")
    );
    assert!(ui.take_requests().is_empty());
    host.running.store(true, Relaxed);
    press(&mut ui, "linked-refresh");
    finish(&mut ui);
    run(&mut ui, "linked-follow");
    let read = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("linked-follow"))
        .expect("read");
    assert!(ui.dismiss_dialog());
    press(&mut ui, "linked-discard");
    assert!(read.run().is_none());
    assert!(ui.node("linked-history").is_none());
}

#[test]
fn invalidated_empty_creation_returns_to_the_host_picker_and_allows_another_refresh() {
    let (mut ui, host) = begin(true);
    press(&mut ui, "linked-new-thread");
    run(&mut ui, WORK);
    host.changed.store(true, Relaxed);
    press(&mut ui, "linked-refresh");
    run(&mut ui, WORK);
    assert!(ui.node("linked-error").is_some());
    assert!(ui.dismiss_dialog());
    host.changed.store(false, Relaxed);
    press(&mut ui, "linked-refresh");
    finish(&mut ui);
    assert!(ui.node(LIST).is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_reader_retains_selection_across_refresh_and_completion() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    let history = |ui: &Session<Sidebar>| {
        let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
            panic!()
        };
        text.clone()
    };
    let before = history(&ui);
    run(&mut ui, "linked-follow");
    run(&mut ui, "linked-follow");
    let unchanged = history(&ui);
    assert_eq!(unchanged.text(), before.text());
    assert_eq!(
        unchanged.appended_since(&before),
        Some(before.byte_len()),
        "Unchanged shared project history must retain its native document"
    );
    host.running.store(false, Relaxed);
    run(&mut ui, "linked-follow");
    run(&mut ui, "linked-follow");
    let updated = history(&ui);
    assert_ne!(updated.text(), before.text());
    assert!(updated.same_document(&before));
    assert!(ui.node("linked-stop").is_none());
    press(&mut ui, "linked-back");
    open(&mut ui, 0);
    finish(&mut ui);
    let reopened = history(&ui);
    assert_eq!(reopened.text(), updated.text());
    assert!(!reopened.same_document(&updated));
}

#[test]
fn linked_project_modifier_mode_preserves_multiline_return_and_binds_primary_send() {
    let host = Arc::new(Hosted::default());
    host.allow.store(true, Relaxed);
    host.receipts.store(true, Relaxed);
    let mut model = crate::chat::build(
        "Local".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.live.as_mut().unwrap().send_shortcut = bruhs_ui::input::SendShortcut::ModEnterMultiline;
    model.dock.devices = Some(host.clone());
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    ui.dispatch(Action::Projects);
    press(&mut ui, "linked-projects");
    threads(&mut ui);
    open(&mut ui, 0);
    finish(&mut ui);
    let value = "One\nTwo";
    assert!(ui.input(FIELD, Input::Edit(value.into())));
    let caret = ui.editor_command(FIELD, 7..7, peel::edit::Command::Enter);
    assert_eq!(
        caret,
        Some(8..8),
        "Plain Return submitted an unfinished shared project reply"
    );
    let Control::Editor { value, .. } = &ui.node(FIELD).unwrap().control else {
        panic!("linked reply")
    };
    assert_eq!(value, "One\nTwo\n");
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|r| r.key() != Some("linked-reply-write")));
    let shortcut = peel::Shortcut {
        key: peel::ShortcutKey::Enter,
        primary: true,
        alt: false,
        shift: false,
    };
    for key in [
        peel::Shortcut {
            shift: true,
            ..shortcut
        },
        peel::Shortcut {
            alt: true,
            ..shortcut
        },
    ] {
        assert!(!ui.shortcut(key, Some(FIELD)));
    }
    assert!(ui.shortcut(shortcut, Some(FIELD)));
    run(&mut ui, "linked-reply-write");
    let sent = host.sent.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].payload.message, "One\nTwo");
    assert!(matches!(sent[0].thread, Thread::Project(_)));
    drop(sent);
}

#[test]
fn linked_project_primary_return_submits_only_the_focused_ready_reply() {
    let (mut ui, host) = begin(true);
    host.receipts.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    let shortcut = peel::Shortcut {
        key: peel::ShortcutKey::Enter,
        primary: true,
        alt: false,
        shift: false,
    };
    assert!(ui.input(FIELD, Input::Edit("Check build".into())));
    assert!(!ui.shortcut(shortcut, Some("linked-history")));
    assert!(
        ui.shortcut(shortcut, Some(FIELD)),
        "Command Return never reached the linked project composer"
    );
    ui.shortcut(shortcut, Some(FIELD));
    let mut writes = ui
        .take_requests()
        .into_iter()
        .filter(|r| r.key() == Some("linked-reply-write"));
    let write = writes.next().expect("linked write");
    assert!(writes.next().is_none());
    assert!(ui.complete(write.run().unwrap()));
    assert_eq!(host.sent.lock().unwrap().len(), 1);
}

#[test]
fn linked_project_conversation_uses_the_workspace_and_reflows_the_composer() {
    let (mut ui, _) = begin(true);
    open(&mut ui, 0);
    finish(&mut ui);
    let history = ui.node("linked-history").unwrap().bounds;
    assert!(
        (history.width - f64::from(crate::tokens::TRANSCRIPT_MAX_WIDTH)).abs() < 1.
            && history.height > 560.,
        "Shared project history is still confined to the folder picker {history:?}"
    );
    assert!(ui.input(FIELD, Input::Edit("Keep this draft".into())));
    for (width, height) in [(395., 460.), (660., 480.), (1250., 810.)] {
        ui.resize(width, height);
        let history = ui.node("linked-history").unwrap().bounds;
        assert!(
            history.height > 100.
                && history.width
                    >= (width * 0.7_f64).min(f64::from(crate::tokens::TRANSCRIPT_MAX_WIDTH)),
            "{history:?}"
        );
        for key in [
            FIELD,
            "linked-send",
            "linked-model-picker",
            "linked-files",
            "linked-back",
            "linked-refresh",
        ] {
            let node = ui.node(key).unwrap_or_else(|| panic!("{key}")).bounds;
            assert!(
                node.x >= 0.
                    && node.width >= 44.
                    && node.x + node.width <= width + 0.5
                    && node.y + node.height <= height + 0.5,
                "{key} {node:?}"
            );
        }
        let Control::Editor { value, .. } = &ui.node(FIELD).unwrap().control else {
            panic!()
        };
        assert_eq!(value.as_str(), "Keep this draft");
        assert_eq!(ui.node("linked-workspace-threads").is_some(), width >= 768.);
        if width < 768. {
            let address = ui.node("linked-address").unwrap();
            assert!(
                address.bounds.height >= 40.,
                "Keep host access legible in compact widths"
            );
        }
    }
    assert!(ui.dismiss_dialog());
    press(&mut ui, "linked-keep");
    assert_eq!(ui.take_focus(), Some(FIELD));
}

#[test]
fn linked_project_sidebar_reviews_unsent_edits_before_changing_threads() {
    let (mut ui, host) = begin(true);
    open(&mut ui, 0);
    finish(&mut ui);
    let key = "linked-workspace-threads";
    let Some(Control::List { rows, .. }) = ui.node(key).map(|node| &node.control) else {
        panic!("The open project has no shared thread sidebar")
    };
    let first = rows.items()[0].id;
    let second = rows.items()[1].id;
    assert!(ui.input(FIELD, Input::Edit("Do not send".into())));
    assert!(ui.input(key, Input::Open(first)));
    assert!(ui.node("linked-discard").is_none());
    assert!(ui.input(key, Input::Open(second)));
    press(&mut ui, "linked-keep");
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert!(ui.input(key, Input::Open(second)));
    press(&mut ui, "linked-discard");
    finish(&mut ui);
    assert!(ui.node("linked-earlier").is_some());
    assert!(ui.node("linked-model-picker").is_none());
    assert!(host.sent.lock().unwrap().is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("linked-list").is_some());
}

#[test]
fn linked_project_background_rename_updates_the_sidebar_without_resetting_focus() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    let rows = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("linked-workspace-threads").unwrap().control
        else {
            panic!()
        };
        rows.items()
            .iter()
            .map(|i| (i.id, i.label.clone()))
            .collect::<Vec<_>>()
    };
    let before = rows(&ui);
    assert_eq!(before.len(), 2);
    assert!(ui.input(FIELD, Input::Edit("Unsent question".into())));
    ui.take_focus();
    host.renamed.store(true, Relaxed);
    run(&mut ui, "linked-follow");
    run(&mut ui, "linked-follow");
    let now = rows(&ui);
    assert_eq!(
        now[0].1.as_ref(),
        "Simulator review · 東京",
        "Background title changed only in the reader"
    );
    assert_eq!(now[0].0, before[0].0);
    assert_eq!(now[1], before[1]);
    assert_eq!(ui.take_focus(), None);
    assert!(
        matches!(&ui.node(FIELD).unwrap().control, Control::Editor{value,..} if value=="Unsent question")
    );
    assert!(host.sent.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_discard_retains_the_open_thread_and_blocks_underlying_commands() {
    let (mut ui, host) = begin(true);
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(ui.input(FIELD, Input::Edit("Keep the draft".into())));
    assert!(ui.dismiss_dialog());
    assert!(
        ui.node("linked-history").is_some(),
        "Discarding a draft lost the project context"
    );
    assert_eq!(ui.take_focus(), Some("linked-keep"));
    for (width, height) in [(1250., 810.), (395., 460.)] {
        ui.resize(width, height);
        let history = ui.node("linked-history").unwrap().bounds;
        let keep = ui.node("linked-keep").unwrap().bounds;
        assert!(history.height >= 90. && history.y + history.height <= keep.y);
        assert!(keep.y + keep.height <= height && keep.height >= 30.);
        assert!(ui.node(FIELD).is_none());
        assert!(!ui.input("linked-refresh", Input::Activate));
        assert!(ui.node("linked-workspace-threads").is_none());
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(FIELD));
    let Control::Editor { value, .. } = &ui.node(FIELD).unwrap().control else {
        panic!()
    };
    assert_eq!(value.as_str(), "Keep the draft");
    assert!(host.sent.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_approval_keeps_context_and_visible_decisions_at_small_sizes() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    press(&mut ui, "linked-review");
    assert!(
        ui.node("linked-history").is_some(),
        "Approval hid the shared project history"
    );
    assert_eq!(ui.take_focus(), Some("linked-review-cancel"));
    for (width, height) in [(1250., 810.), (395., 460.), (768., 480.)] {
        ui.resize(width, height);
        let history = ui.node("linked-history").unwrap().bounds;
        let request = ui.node("linked-review-input").unwrap().bounds;
        if width < 600. {
            assert!(ui.node("linked-review-host").unwrap().bounds.height >= 40.);
        }
        let deny = ui.node("linked-approval-deny").unwrap().bounds;
        let allow = ui.node("linked-approval-allow").unwrap().bounds;
        assert!(
            history.height >= 42. && history.y + history.height <= request.y,
            "{history:?} {request:?}"
        );
        assert!(
            request.height >= 64. && request.y + request.height <= deny.y,
            "{request:?} {deny:?}"
        );
        assert!(deny.x + deny.width <= allow.x && allow.x + allow.width <= width);
        assert!(
            allow.height >= 30. && allow.y + allow.height <= height,
            "{allow:?}"
        );
        assert!(ui.node(FIELD).is_none());
        assert!(!ui.input("linked-refresh", Input::Activate));
    }
    assert!(ui.dismiss_dialog());
    assert!(ui.node("linked-review").is_some());
    assert!(host.sent.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_uses_the_running_action_instead_of_disabled_send() {
    let (mut ui, host) = begin(true);
    host.running.store(true, Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(ui.input(FIELD, Input::Edit("My follow-up".into())));
    for (width, height) in [(1280., 820.), (790., 580.), (395., 460.)] {
        ui.resize(width, height);
        assert!(
            ui.node("linked-send").is_none(),
            "An active project still shows a disabled Send next to Stop"
        );
        let stop = ui.node("linked-stop").expect("interrupt");
        assert_eq!(stop.control.name(), "Interrupt");
        assert_eq!(stop.control.accessibility_label(), Some("Interrupt"));
        assert!(stop.control.is_enabled());
        assert!(
            stop.bounds.x + stop.bounds.width <= width
                && stop.bounds.y + stop.bounds.height <= height
        );
        assert!(stop.bounds.y >= ui.node(FIELD).unwrap().bounds.y);
        press(&mut ui, "linked-stop");
        assert!(ui.node("linked-stop-confirm").is_some());
        assert!(ui.dismiss_dialog());
    }
    host.running.store(false, Relaxed);
    press(&mut ui, "linked-refresh");
    finish(&mut ui);
    assert!(ui.node("linked-stop").is_none());
    assert!(ui.node("linked-send").unwrap().control.is_enabled());
    assert!(
        matches!(&ui.node(FIELD).unwrap().control,Control::Editor{value,..} if value == "My follow-up")
    );
    assert!(host.actions.lock().unwrap().is_empty() && host.sent.lock().unwrap().is_empty());
}

#[test]
fn starred_models_come_first_only_when_favorites_are_shared() {
    for shared in [false, true] {
        let (mut ui, _) = begin_with(true, |sidebar| {
            sidebar.models.favorites = [favorite_key("starred")].into();
            sidebar.dock.environments.saved.favorites = Some(shared);
        });
        press(&mut ui, "linked-new-thread");
        run(&mut ui, WORK);
        press(&mut ui, "linked-model-picker");
        run(&mut ui, WORK);
        let Control::List { rows, .. } = &ui.node(CHOICES).expect("choices").control else {
            panic!("list")
        };
        let names: Vec<_> = rows.items().iter().map(|i| i.label.to_string()).collect();
        let expected = if shared {
            ["Later ★", "Codex"]
        } else {
            ["Codex", "Later"]
        };
        assert_eq!(names, expected);
    }
}
