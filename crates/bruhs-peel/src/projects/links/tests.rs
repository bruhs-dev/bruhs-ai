use super::*;
use crate::chat::devices::{Host, Remote};
use bruhs_models::{
    coordination::{linked_thread::CheckoutContext, TaskState},
    environment_parity::{SimlockPoolSnapshot, SimlockProbeResult},
    ids::ThreadId,
    local_tools::*,
    EpochMs,
};
use peel::{Control, Input, Session};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct Fake {
    reads: AtomicUsize,
    wrong_path: AtomicBool,
    repeat: AtomicBool,
    revoked: AtomicBool,
    changed: AtomicBool,
    multiple: AtomicBool,
}
impl Host for Fake {
    fn linked_sources(&self) -> Arc<[Source]> {
        let mut hosts = vec![Source {
            id: Uuid::from_u128(1),
            title: "Lab".into(),
            address: if self.changed.load(Ordering::Relaxed) {
                "https://elsewhere.invalid"
            } else {
                "https://orchard.invalid"
            }
            .into(),
        }];
        if self.multiple.load(Ordering::Relaxed) {
            hosts.insert(
                0,
                Source {
                    id: Uuid::from_u128(2),
                    title: "Spare".into(),
                    address: "https://spare.invalid".into(),
                },
            );
        }
        hosts.into()
    }
    fn read_link(&self, id: Uuid, request: Request) -> Result<Content, String> {
        assert_eq!(id, Uuid::from_u128(1));
        self.reads.fetch_add(1, Ordering::Relaxed);
        if self.revoked.load(Ordering::Relaxed) {
            return Err("Access revoked".into());
        }
        match request {
            Request::Inventory | Request::ScheduledInventory => Ok(Content::Inventory(Inventory {
                projects: vec![Project {
                    title: "Orchard".into(),
                    path: "/remote".into(),
                    threads: vec![
                        Thread::Project(LinkedThreadSummary {
                            id: ThreadId::new_v4(),
                            title: "Review".into(),
                            updated_at: EpochMs::UNIX_EPOCH,
                            checkout: CheckoutContext {
                                path: "/remote".into(),
                                model: "fixture".into(),
                                branch: None,
                            },
                        }),
                        Thread::Scheduled {
                            task: "nightly".into(),
                            title: "Nightly".into(),
                            thread: ScheduledThreadLink {
                                id: ThreadId::new_v4(),
                                title: "Updates".into(),
                            },
                        },
                    ],
                }],
            })),
            Request::Open {
                path,
                thread,
                before,
            } => {
                assert_eq!(path, "/remote");
                match thread {
                    Thread::Project(mut t) => {
                        assert!(before.is_none());
                        if self.wrong_path.load(Ordering::Relaxed) {
                            t.checkout.path = "/different".into();
                        }
                        Ok(Content::Project(Box::new(LinkedThread {
                            id: t.id,
                            title: t.title,
                            checkout: t.checkout,
                            state: TaskState::Running,
                            messages: vec![],
                            live_output: "Reading the build logs".into(),
                            error: None,
                            approvals: vec![],
                            options: Default::default(),
                        })))
                    }
                    Thread::Scheduled { task, thread, .. } => {
                        assert_eq!(task, "nightly");
                        let older = before.is_some();
                        if older {
                            assert_eq!(before.as_deref(), Some("cursor"));
                        }
                        Ok(Content::Scheduled(LinkedThreadPage {
                            thread,
                            before: (!older || self.repeat.load(Ordering::Relaxed))
                                .then(|| "cursor".into()),
                            messages: vec![LinkedThreadMessage {
                                key: older.to_string(),
                                assistant: !older,
                                text: if older {
                                    "Check builds"
                                } else {
                                    "Builds passed"
                                }
                                .into(),
                            }],
                        }))
                    }
                }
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

fn picker(read_only: bool) -> (Session<Sidebar>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let mut model = crate::chat::build(
        "Local".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.dock.devices = Some(fake.clone());
    if read_only {
        model.dock.library.source = Some("readonly".into());
    }
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    ui.dispatch(Action::Projects);
    if !read_only {
        assert!(ui.input("linked-projects", Input::Activate));
    }
    (ui, fake)
}
pub(super) fn finish(ui: &mut Session<Sidebar>) {
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(READ))
        .expect("linked read");
    assert!(ui.complete(job.run().expect("worker")));
}
pub(super) fn open(ui: &mut Session<Sidebar>, index: usize) {
    let Control::List { rows, .. } = &ui.node(LIST).expect("linked list").control else {
        panic!("expected list")
    };
    let id = rows.items()[index].id;
    assert!(ui.input(LIST, Input::Open(id)));
}
pub(super) fn threads(ui: &mut Session<Sidebar>) {
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(ui);
    open(ui, 0);
}
pub(super) fn history(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, .. } =
        &ui.node("linked-history").expect("linked history").control
    else {
        panic!("expected document")
    };
    text.text()
}

#[test]
fn reads_both_kinds_of_threads_and_prepends_earlier_messages() {
    let (mut ui, host) = picker(false);
    threads(&mut ui);
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(history(&ui).contains("Reading the build logs"));
    assert!(ui.dismiss_dialog());
    open(&mut ui, 1);
    finish(&mut ui);
    assert!(!history(&ui).contains("Check builds"));
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    assert!(history(&ui).contains("Check builds\n\nAssistant\nBuilds passed"));
    assert!(ui.node("linked-earlier").is_none());
    assert_eq!(host.reads.load(Ordering::Relaxed), 4);
    host.revoked.store(true, Ordering::Relaxed);
    assert!(ui.input("linked-refresh", Input::Activate));
    assert!(ui.node("linked-history").is_none());
    finish(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert!(ui.node("linked-error").is_some());
}

#[test]
fn stale_checkout_or_repeating_cursor_clears_cached_content() {
    let (mut ui, host) = picker(false);
    threads(&mut ui);
    host.wrong_path.store(true, Ordering::Relaxed);
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert!(ui.node("linked-error").is_some());
    threads(&mut ui);
    open(&mut ui, 1);
    finish(&mut ui);
    host.repeat.store(true, Ordering::Relaxed);
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert!(ui.node("linked-error").is_some());
}

#[test]
fn cancelling_or_replacing_a_saved_host_before_dispatch_never_connects() {
    let (mut ui, host) = picker(false);
    assert!(ui.input("linked-refresh", Input::Activate));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(READ))
        .expect("linked read");
    assert!(ui.dismiss_dialog());
    if let Some(result) = job.run() {
        assert!(!ui.complete(result));
    }
    assert!(ui.input("linked-refresh", Input::Activate));
    host.changed.store(true, Ordering::Relaxed);
    finish(&mut ui);
    assert!(ui.node("linked-error").is_some());
    assert_eq!(host.reads.load(Ordering::Relaxed), 0);
}

#[test]
fn late_history_cannot_reopen_a_dismissed_picker() {
    let (mut ui, _) = picker(false);
    threads(&mut ui);
    open(&mut ui, 1);
    let result = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(READ))
        .expect("linked read")
        .run()
        .expect("worker");
    assert!(ui.dismiss_dialog());
    assert!(ui.dismiss_dialog());
    assert!(!ui.complete(result));
    assert!(ui.node("project-filter").is_some());
    assert!(ui.node("linked-history").is_none());
}

#[test]
fn recovery_is_unavailable_with_a_read_only_profile() {
    let (mut ui, host) = picker(true);
    assert!(ui.node("project-filter").is_some());
    assert!(ui.node("linked-projects").is_none());
    ui.dispatch(start());
    assert!(ui.node("linked-refresh").is_none());
    assert_eq!(host.reads.load(Ordering::Relaxed), 0);
}

#[test]
fn multiple_hosts_require_choosing_one_before_refresh_and_revalidate_when_the_job_returns() {
    let (mut ui, host) = picker(false);
    assert!(ui.dismiss_dialog());
    host.multiple.store(true, Ordering::Relaxed);
    assert!(ui.input("linked-projects", Input::Activate));
    assert!(
        !ui.input("linked-refresh", Input::Activate),
        "ambiguous host selection"
    );
    open(&mut ui, 1);
    assert_eq!(ui.take_focus(), Some("linked-refresh"));
    assert_eq!(host.reads.load(Ordering::Relaxed), 0);
    assert!(ui.input("linked-refresh", Input::Activate));
    let result = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(READ))
        .expect("read")
        .run()
        .expect("worker");
    host.changed.store(true, Ordering::Relaxed);
    assert!(ui.complete(result));
    assert!(ui.node("linked-error").is_some());
}

#[test]
fn linked_scheduled_refresh_keeps_earlier_messages_when_the_new_page_overlaps() {
    let (mut ui, host) = picker(false);
    threads(&mut ui);
    open(&mut ui, 1);
    finish(&mut ui);
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    let loaded = history(&ui);
    assert!(loaded.contains("Check builds"));
    assert!(ui.input("linked-refresh", Input::Activate));
    assert!(ui.node("linked-history").is_none());
    finish(&mut ui);
    assert_eq!(
        history(&ui),
        loaded,
        "refresh discarded already loaded messages before the overlap"
    );
    assert!(ui.node("linked-earlier").is_none());
    host.revoked.store(true, Ordering::Relaxed);
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("linked-history").is_none());
    assert!(ui.node("linked-error").is_some());
}

#[test]
fn linked_task_history_opens_at_the_latest_reply_and_prepend_reveals_earlier_rows() {
    let (mut ui, _) = picker(false);
    threads(&mut ui);
    open(&mut ui, 1);
    finish(&mut ui);
    let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
        panic!()
    };
    assert!(
        !text.starts_at_top(),
        "Opening a shared task must reveal its latest reply"
    );
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
        panic!()
    };
    assert!(text.starts_at_top());
    assert!(text.text().contains("Check builds"));
}

#[test]
fn linked_task_idle_update_reuses_selected_text_and_never_reflows_earlier_pages() {
    let (mut ui, _) = picker(false);
    threads(&mut ui);
    open(&mut ui, 1);
    finish(&mut ui);
    assert!(ui.input("linked-earlier", Input::Activate));
    finish(&mut ui);
    let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
        panic!()
    };
    let before = text.clone();
    for _ in 0..2 {
        let pending = ui
            .take_requests()
            .into_iter()
            .find(|r| r.key() == Some("linked-follow"))
            .expect("follow shared history");
        assert!(ui.complete(pending.run().unwrap()));
    }
    let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
        panic!()
    };
    assert_eq!(text.text(), before.text());
    assert_eq!(
        text.appended_since(&before),
        Some(before.byte_len()),
        "Unchanged task history must keep its native document"
    );
}

#[test]
fn linked_scheduled_tasks_open_from_settings_without_accessing_unrelated_project_threads() {
    struct EmptySchedule;
    impl crate::AutomationHost for EmptySchedule {
        fn snapshot(&self) -> Result<bruhs_models::reactive::ReactiveSnapshot, String> {
            Ok(Default::default())
        }
        fn runs(&self, _: &str) -> Result<Vec<bruhs_models::reactive::ReactiveRun>, String> {
            unreachable!()
        }
        fn trusted(&self, _: &str) -> bool {
            false
        }
        fn models(
            &self,
            _: &str,
        ) -> Result<bruhs_models::delivery::writer_catalog::WriterCatalog, String> {
            unreachable!()
        }
        fn change(
            &self,
            _: bruhs_models::reactive::ReactiveCommand,
        ) -> Result<bruhs_models::reactive::ReactiveSnapshot, String> {
            unreachable!()
        }
    }

    let fake = Arc::new(Fake::default());
    let mut model = crate::chat::build(
        "Local".into(),
        Some("/fixture".into()),
        "synthetic".into(),
        Box::new(|_| unreachable!()),
    );
    model.dock.devices = Some(fake.clone());
    model.dock.automations.host = Some(Arc::new(EmptySchedule));
    let mut ui = Session::new(model, 1250., 810.);
    ui.take_requests();
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-scheduled", Input::Activate));
    let job = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("automation-read"))
        .unwrap();
    assert!(ui.complete(job.run().unwrap()));
    assert!(
        ui.input("automation-linked", Input::Activate),
        "Scheduled tasks must offer shared task conversations on configured hosts"
    );
    assert_eq!(fake.reads.load(Ordering::Relaxed), 0);
    assert!(ui.input("linked-refresh", Input::Activate));
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected scheduled task list")
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].label.as_ref(), "Nightly");
    assert!(rows.items()[0].detail.as_ref().unwrap().contains("Updates"));
    assert!(ui.node("linked-new-thread").is_none());
    open(&mut ui, 0);
    finish(&mut ui);
    assert!(history(&ui).contains("Builds passed"));
    assert_eq!(ui.node("linked-title").unwrap().control.name(), "Updates");
    assert_eq!(
        ui.node("linked-read-only").unwrap().control.name(),
        "Read-only conversation"
    );
    assert_eq!(
        ui.node("linked-back").unwrap().control.name(),
        "Back to Scheduled tasks"
    );
    assert!(!history(&ui).contains("Updates"));
    assert!(ui.node("linked-send").is_none());
    assert!(ui.node("linked-reply").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(LIST));
    open(&mut ui, 0);
    let late = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(READ))
        .unwrap()
        .run()
        .unwrap();
    assert!(ui.dismiss_dialog());
    assert!(!ui.complete(late));
    assert!(ui.node("linked-history").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("automation-linked"));
    assert!(ui.node("automation-heading").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_reader_starts_at_the_latest_output() {
    let (mut ui, _) = picker(false);
    threads(&mut ui);
    open(&mut ui, 0);
    finish(&mut ui);
    let Control::Document { text, .. } = &ui.node("linked-history").unwrap().control else {
        panic!()
    };
    assert!(text.text().ends_with("Reading the build logs"));
    assert!(
        !text.starts_at_top(),
        "A shared project must open at the latest output"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn linked_project_history_distinguishes_literal_requests_from_formatted_replies() {
    use crate::chat::devices::Host;
    use bruhs_models::coordination::TaskMessage;
    let (mut ui, host) = picker(false);
    threads(&mut ui);
    open(&mut ui, 0);
    let page = ui.model().picker.as_ref().unwrap().links.as_ref().unwrap();
    let token = Arc::downgrade(page.pending.as_ref().unwrap());
    let Content::Project(mut thread) = host
        .read_link(page.sources[page.source].id, page.request(None))
        .unwrap()
    else {
        panic!("expected a project")
    };
    let request = "**literal** [user label](https://user.invalid)";
    let answer = "**Reply** with [report](https://example.invalid/build) and [private](file:///invalid).\n\n```rust\nlet city = \"東京\";\n```";
    for (role, text) in [("user", request), ("assistant", answer)] {
        thread.messages.push(TaskMessage {
            role: role.into(),
            text: text.into(),
            at: EpochMs::UNIX_EPOCH,
        });
    }
    thread.live_output = "Checking **progress** 🍊".into();
    ui.dispatch(act(Change::Loaded(
        token,
        Ok(Arc::new(Content::Project(thread))),
    )));
    let Control::Document { text, actions, .. } = &ui.node("linked-history").unwrap().control
    else {
        panic!("shared project reader")
    };
    let value = text.text();
    assert!(value.contains(request));
    assert!(
        text.runs()
            .iter()
            .any(|run| run.paragraph.is_some_and(|p| p.right_aligned)
                && value[run.bytes.clone()].contains(request)),
        "Linked project requests need the shared user bubble"
    );
    assert!(value.contains("Reply with report and private."));
    assert!(value.contains("Checking progress 🍊"));
    assert!(text.has_snippets());
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].name, "Open https://example.invalid/build");
    assert!(!value.contains("file:///"));
}
