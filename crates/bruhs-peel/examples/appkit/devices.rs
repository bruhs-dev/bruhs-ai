use super::{
    creation::{capture, replace, row_name},
    mac::{control, enter, find_control, press, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_models::{
    agent::AgentProvider,
    coordination::{
        linked_thread::{CheckoutContext, LinkedThread},
        PendingApproval, TaskMessage, TaskState,
    },
    delivery::writer_catalog::{WriterCatalog, WriterCliModel},
    environment_parity::{SimlockHostSpec, SimlockPoolSnapshot, SimlockProbeResult},
    ids::ThreadId,
    local_tools::*,
    reactive::{LinkedThreadMessage, LinkedThreadPage, ScheduledThreadLink},
    EpochMs, Uuid,
};
use bruhs_peel::chat::{
    desktop_with_files,
    devices::{
        links::{
            Content, Decision, Inventory, Operation, Project, Reply, Request, Source, Thread,
            Update,
        },
        Host, Remote,
    },
    DesktopServices, FileStore,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextView};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[path = "devices/stream.rs"]
mod stream;

#[derive(Default)]
struct Fake(Mutex<Option<ToolGrant>>, Mutex<LinkedFixture>);
#[derive(Default)]
struct LinkedFixture {
    thread: Option<ThreadId>,
    reconnected: bool,
    sent: Option<String>,
    sent_reads: u32,
    live_reads: u32,
    project: Option<ThreadId>,
    state: Option<TaskState>,
}
impl Host for Fake {
    fn linked_sources(&self) -> Arc<[Source]> {
        Arc::from([Source {
            id: Uuid::from_u128(1),
            title: "Orchard Lab".into(),
            address: "SSH · orchard.invalid:22".into(),
        }])
    }
    fn can_reconnect(&self, id: Uuid) -> bool {
        id == Uuid::from_u128(1)
    }
    fn reconnect_link(&self, id: Uuid, pending: std::sync::Weak<()>) -> Result<(), String> {
        assert!(self.can_reconnect(id) && pending.upgrade().is_some());
        let mut state = self.1.lock().expect("linked fixture");
        assert!(!state.reconnected);
        state.reconnected = true;
        drop(state);
        Ok(())
    }
    fn project_link(
        &self,
        id: Uuid,
        operation: Operation,
        pending: std::sync::Weak<()>,
    ) -> Result<Update, String> {
        assert!(self.can_reconnect(id) && pending.upgrade().is_some());
        match operation {
            Operation::Checkout(path) => {
                assert_eq!(path, "/lab/Orchard");
                Ok(Update::Checkout(CheckoutContext {
                    path,
                    branch: Some("release".into()),
                    model: "gpt-5.5".into(),
                }))
            }
            Operation::Models(target) => {
                assert!(target.fresh);
                Ok(Update::Models(WriterCatalog {
                    models: ["gpt-5.4", "gpt-5.5"]
                        .map(|id| WriterCliModel {
                            id: id.into(),
                            label: format!("Codex · {}", id.to_uppercase()),
                            options: vec![],
                            provider: AgentProvider::Codex,
                            is_legacy: false,
                        })
                        .into(),
                }))
            }
            Operation::Act(target, decision) => {
                let mut state = self.1.lock().expect("fixture");
                assert_eq!(state.project.as_ref(), Some(&target.thread.id));
                match decision {
                    Decision::Approval {
                        expected,
                        allow: false,
                    } => {
                        assert_eq!(expected.id, "build");
                        state.state = Some(TaskState::Running);
                    }
                    Decision::Stop { .. } => {
                        assert_eq!(state.state, Some(TaskState::Running));
                        state.state = Some(TaskState::Cancelled);
                    }
                    _ => panic!("Unexpected project action"),
                }
                drop(state);
                Ok(Update::Acted(target.thread.id))
            }
            Operation::Upload { .. } => panic!("Synthetic checks cannot upload files"),
        }
    }
    fn reply_link(
        &self,
        id: Uuid,
        reply: Reply,
        pending: std::sync::Weak<()>,
    ) -> Result<Uuid, String> {
        assert!(self.can_reconnect(id) && pending.upgrade().is_some());
        let mut state = self.1.lock().expect("linked fixture");
        if let Thread::Project(thread) = &reply.thread {
            assert_eq!(reply.path, "/lab/Orchard");
            assert_eq!(thread.checkout.model, "gpt-5.4");
            assert_eq!(thread.checkout.branch.as_deref(), Some("release"));
            assert_eq!(reply.payload.message, "Check the release candidate.");
            assert!(reply.start.is_some());
            state.project = Some(thread.id.clone());
            state.state = Some(TaskState::WaitingApproval);
            drop(state);
            return Ok(reply.payload.request_id);
        }
        assert!(state.reconnected && state.sent.is_none());
        assert!(
            matches!(reply.thread,Thread::Scheduled{task,thread,..}if task=="schedule"&&Some(&thread.id)==state.thread.as_ref())
        );
        assert_eq!(reply.path, "/lab/Orchard");
        assert_eq!(reply.payload.message, "Can you verify the release build?");
        state.sent = Some(reply.payload.message);
        drop(state);
        Ok(reply.payload.request_id)
    }
    fn read_link(&self, id: Uuid, request: Request) -> Result<Content, String> {
        assert_eq!(id, Uuid::from_u128(1));
        match request {
            Request::Inventory | Request::ScheduledInventory => Ok(Content::WithReply(Box::new(
                Content::Inventory(Inventory {
                    projects: vec![Project {
                        path: "/lab/Orchard".into(),
                        title: "Orchard".into(),
                        threads: vec![Thread::Scheduled {
                            task: "schedule".into(),
                            title: "Nightly build".into(),
                            thread: ScheduledThreadLink {
                                id: self
                                    .1
                                    .lock()
                                    .expect("linked fixture")
                                    .thread
                                    .get_or_insert_with(ThreadId::new_v4)
                                    .clone(),
                                title: "Build report".into(),
                            },
                        }],
                    }],
                }),
            ))),
            Request::Open {
                path,
                thread: Thread::Project(thread),
                before,
            } => {
                assert_eq!(path, "/lab/Orchard");
                assert!(before.is_none());
                let mut fixture = self.1.lock().expect("fixture");
                assert_eq!(fixture.project.as_ref(), Some(&thread.id));
                let state = fixture.state.expect("started");
                if state == TaskState::Running {
                    fixture.live_reads += 1;
                }
                let reads = fixture.live_reads;
                drop(fixture);
                let approval = PendingApproval {
                    id: "build".into(),
                    tool: "Run simulator build".into(),
                    input: serde_json::json!({"scheme":"Orchard","destination":"Fixture iPhone"}),
                };
                Ok(Content::WithReply(Box::new(Content::Project(Box::new(
                    LinkedThread {
                        id: thread.id,
                        checkout: thread.checkout,
                        state,
                        title: if state == TaskState::Running && reads >= 2 {
                            stream::TITLE.into()
                        } else {
                            "Check release candidate".into()
                        },
                        live_output: if state == TaskState::Running && reads >= 2 {
                            stream::output(reads)
                        } else if state == TaskState::Running {
                            "Checking the **build log**… [Report](https://example.invalid/build)\n\n```rust\nlet city = \"東京\";\n```".into()
                        } else {
                            String::new()
                        },
                        error: None,
                        options: Default::default(),
                        messages: vec![TaskMessage {
                            role: "user".into(),
                            text: format!(
                                "{}Check the release candidate.",
                                "Build information from the simulator.\n".repeat(110)
                            ),
                            at: EpochMs::UNIX_EPOCH,
                        }],
                        approvals: if state == TaskState::WaitingApproval {
                            vec![approval]
                        } else {
                            vec![]
                        },
                    },
                )))))
            }
            Request::Open {
                path,
                thread: Thread::Scheduled { thread, .. },
                before,
            } => {
                assert_eq!(path, "/lab/Orchard");
                assert!(before.is_none() || before.as_deref() == Some("history"));
                let earlier = before.is_some();
                let mut messages = vec![LinkedThreadMessage {
                    key: if earlier { "1" } else { "2" }.into(),
                    assistant: !earlier,
                    text: if earlier {
                        "Check the simulator build."
                    } else {
                        "Build passed on Orchard iPhone."
                    }
                    .into(),
                }];
                let mut shared = self.1.lock().expect("linked fixture");
                if let Some(text) = shared.sent.clone().filter(|_| !earlier) {
                    messages.push(LinkedThreadMessage {
                        key: "3".into(),
                        assistant: false,
                        text,
                    });
                    if shared.sent_reads > 0 {
                        messages.push(LinkedThreadMessage {
                            key: "4".into(),
                            assistant: true,
                            text: "Release build verified.".into(),
                        })
                    }
                    if shared.sent_reads >= 2 {
                        messages.push(LinkedThreadMessage {
                            key: "5".into(),
                            assistant: true,
                            text: "Verification passed on the simulator.\n".repeat(90)
                                + "Last build verified.",
                        });
                    }
                    shared.sent_reads += 1;
                }
                drop(shared);
                Ok(Content::WithReply(Box::new(Content::Scheduled(
                    LinkedThreadPage {
                        thread,
                        messages,
                        before: (!earlier).then(|| "history".into()),
                    },
                ))))
            }
        }
    }
    fn tools(&self) -> Result<LocalToolsSnapshot, String> {
        Ok(LocalToolsSnapshot {
            grants: self
                .0
                .lock()
                .expect("device fixture")
                .clone()
                .into_iter()
                .collect(),
            ..Default::default()
        })
    }
    fn set_grant(&self, request: GrantRequest, revoke: Option<&str>) -> Result<(), String> {
        assert_eq!(request.scope, ToolScope::Devices);
        assert!(revoke.is_none());
        *self.0.lock().expect("device fixture") = Some(ToolGrant {
            id: "orchard".into(),
            principal: request.principal,
            scope: request.scope,
        });
        Ok(())
    }
    fn inventory(&self, grant: &str) -> Result<DeviceInventory, String> {
        assert_eq!(grant, "orchard");
        Ok(DeviceInventory {
            devices: vec![
                Device {
                    id: "SIM-001".into(),
                    name: "Orchard iPhone".into(),
                    platform: DevicePlatform::Ios,
                    state: "Shutdown".into(),
                },
                Device {
                    id: "emulator-5554".into(),
                    name: "Field tablet".into(),
                    platform: DevicePlatform::Android,
                    state: "device".into(),
                },
            ],
            diagnostics: vec![],
        })
    }
    fn power(&self, _: DeviceCommand) -> Result<(), String> {
        panic!("unexpected power action")
    }
    fn pool(&self) -> Result<SimlockPoolSnapshot, String> {
        Ok(SimlockPoolSnapshot {
            hosts: vec![SimlockHostSpec {
                label: "Orchard Lab".into(),
                origin: "https://orchard.invalid".into(),
                ..Default::default()
            }],
            ..Default::default()
        })
    }
    fn remote(&self, _: Remote) -> Result<Option<SimlockProbeResult>, String> {
        panic!("unexpected remote action")
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Chat,
    Settings,
    Access,
    Granted,
    Inventory,
    Projects,
    History,
    Earlier,
    Reconnected,
    Sent,
    Updated,
    Compact,
    Restored,
    Latest,
    Prepended,
    New,
    Models,
    Started,
    CompactApproval,
    RestoreApproval,
    Running,
    Selected(f64, Instant),
    Tail(Instant),
    Stopped,
    Reopened,
    ProjectCompact,
    ProjectWide,
    Switched,
    Scheduled,
    SharedTasks,
    SharedReply,
}
#[path = "devices/scheduled.rs"]
mod scheduled;

fn advance(step: Step, directory: &Path) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Scheduled => "automation-linked",
        Step::SharedTasks => "linked-list",
        Step::SharedReply => "linked-history",
        Step::Settings => "settings-devices",
        Step::Access => "settings-agent-device-access",
        Step::Granted => "device-status",
        Step::Inventory => "device-list",
        Step::Projects => "linked-list",
        Step::Compact
        | Step::Restored
        | Step::Latest
        | Step::Prepended
        | Step::New
        | Step::Reopened
        | Step::ProjectCompact
        | Step::ProjectWide
        | Step::Switched
        | Step::Stopped => "linked-history",
        Step::Models => "linked-options",
        Step::Started => "linked-review",
        Step::CompactApproval | Step::RestoreApproval => "linked-approval-allow",
        Step::Running | Step::Selected(..) | Step::Tail(_) => "linked-stop",
        Step::History | Step::Earlier | Step::Reconnected | Step::Sent | Step::Updated => {
            "linked-history"
        }
    };
    if find_control(window, ready).is_none() {
        return Some(step);
    }
    let esc = || send_key(window, "\u{1b}", 53, Mod::empty());
    let open = |key, name: &str| {
        let view = control(window, key)
            .downcast::<NSTableView>()
            .expect("Device list");
        assert!(row_name(&view, 0).contains(name));
        assert!(window.makeFirstResponder(Some(&view)));
        enter(window);
    };
    let editor = || {
        let view = control(window, "linked-reply")
            .downcast::<NSTextView>()
            .expect("reply editor");
        assert!(window.firstResponder().as_deref() == Some(&*view));
        assert_eq!(
            NSAccessibility::accessibilityLabel(&*view)
                .expect("reply label")
                .to_string(),
            "Reply to shared conversation"
        );
        view
    };
    let message = "Can you verify the release build?";
    match step {
        Step::Chat => {
            assert!(shortcut(window, ",", 43, false));
            Some(Step::Settings)
        }
        Step::Settings => {
            press(window, "settings-devices");
            Some(Step::Access)
        }
        Step::Access => {
            assert!(find_control(window, "device-list").is_none());
            capture(window, directory, "access");
            press(window, "settings-agent-device-access");
            capture(window, directory, "review");
            esc();
            assert!(find_control(window, "device-status").is_none());
            press(window, "settings-agent-device-access");
            press(window, "device-confirm");
            Some(Step::Granted)
        }
        Step::Granted => {
            assert!(find_control(window, "device-list").is_none());
            press(window, "device-settings-scan");
            Some(Step::Inventory)
        }
        Step::Inventory => {
            open("device-list", "Orchard iPhone");
            capture(window, directory, "devices");
            press(window, "device-power");
            capture(window, directory, "power");
            esc();
            press(window, "device-manage");
            open("device-simlock-list", "Orchard Lab");
            capture(window, directory, "hosts");
            press(window, "device-probe");
            capture(window, directory, "probe");
            esc();
            press(window, "settings-device-policy");
            capture(window, directory, "policy");
            esc();
            esc();
            press(window, "linked-projects");
            capture(window, directory, "sources");
            open("linked-list", "Orchard Lab");
            press(window, "linked-refresh");
            Some(Step::Projects)
        }
        Step::Projects => {
            capture(window, directory, "linked-projects");
            open("linked-list", "Orchard");
            capture(window, directory, "linked-threads");
            open("linked-list", "Nightly build");
            Some(Step::History)
        }
        Step::History => {
            scheduled::check(window, "linked-history");
            capture(window, directory, "linked-history");
            press(window, "linked-earlier");
            Some(Step::Earlier)
        }
        Step::Earlier => {
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("history")
                .string()
                .to_string();
            assert!(
                history.contains("Check the simulator build.")
                    && history.contains("Build passed on Orchard iPhone.")
            );
            assert!(find_control(window, "linked-earlier").is_none());
            capture(window, directory, "linked-earlier");
            replace(&editor(), message);
            scheduled::check(window, "linked-reply");
            capture(window, directory, "linked-reply");
            press(window, "settings-appearance");
            capture(window, directory, "linked-discard");
            press(window, "linked-keep");
            assert_eq!(editor().string().to_string(), message);
            press(window, "linked-reconnect");
            Some(Step::Reconnected)
        }
        Step::Reconnected => {
            assert_eq!(editor().string().to_string(), message);
            assert!(find_control(window, "linked-earlier").is_none());
            enter(window);
            Some(Step::Sent)
        }
        Step::Sent => {
            if !editor().string().is_empty() {
                return Some(step);
            }
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("history")
                .string()
                .to_string();
            assert!(history.contains(message) && history.contains("Check the simulator build."));
            assert!(!history.contains("Release build verified."));
            capture(window, directory, "linked-sent");
            replace(&editor(), "Which build number?");
            Some(Step::Updated)
        }
        Step::Updated => {
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("history")
                .string()
                .to_string();
            if !history.contains("Release build verified.") {
                return Some(step);
            }
            assert_eq!(history.matches(message).count(), 1);
            assert!(history.contains("Check the simulator build."));
            assert_eq!(editor().string().to_string(), "Which build number?");
            let view = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("shared messages");
            assert!(
                view.enclosingScrollView()
                    .expect("transcript viewport")
                    .contentSize()
                    .height
                    >= 420.
            );
            scheduled::check(window, "linked-updated");
            capture(window, directory, "linked-updated");
            window.setContentSize(objc2_foundation::NSSize::new(660., 480.));
            Some(Step::Compact)
        }
        Step::Compact => {
            let view = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("shared messages");
            let height = view
                .enclosingScrollView()
                .expect("transcript viewport")
                .contentSize()
                .height;
            assert!(
                (120. ..420.).contains(&height),
                "compact transcript height {height}"
            );
            let field = editor();
            assert_eq!(field.string().to_string(), "Which build number?");
            assert!(
                field
                    .enclosingScrollView()
                    .expect("editor viewport")
                    .visibleRect()
                    .size
                    .height
                    >= 38.
            );
            scheduled::check(window, "linked-compact");
            capture(window, directory, "linked-compact");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::Restored)
        }
        Step::Restored => {
            assert_eq!(editor().string().to_string(), "Which build number?");
            replace(&editor(), "");
            esc();
            open("linked-list", "Nightly build");
            Some(Step::Latest)
        }
        Step::Latest | Step::Prepended => {
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("long task history");
            assert!(history
                .string()
                .to_string()
                .ends_with("Last build verified."));
            let visible = history.visibleRect();
            assert!(history.bounds().size.height > visible.size.height * 2.);
            if matches!(step, Step::Latest) {
                assert!(
                    (history.bounds().size.height - visible.origin.y - visible.size.height).abs()
                        < 2.,
                    "latest reply is below the viewport"
                );
                capture(window, directory, "linked-latest");
                press(window, "linked-earlier");
                return Some(Step::Prepended);
            }
            assert!(history
                .string()
                .to_string()
                .contains("Check the simulator build."));
            assert!(
                visible.origin.y.abs() < 2.,
                "earlier replies are above the viewport"
            );
            capture(window, directory, "linked-prepended");
            esc();
            press(window, "linked-new-thread");
            Some(Step::New)
        }
        Step::New => {
            replace(&editor(), "Check the release candidate.");
            capture(window, directory, "linked-new");
            press(window, "linked-model-picker");
            Some(Step::Models)
        }
        Step::Models => {
            capture(window, directory, "linked-models");
            open("linked-options", "Codex");
            press(window, "linked-model-options");
            capture(window, directory, "linked-options");
            open("linked-options", "Reasoning");
            press(window, "linked-files");
            capture(window, directory, "linked-files");
            esc();
            assert_eq!(
                editor().string().to_string(),
                "Check the release candidate."
            );
            enter(window);
            assert_eq!(
                editor().string().to_string(),
                "Check the release candidate.\n",
                "Plain Return submitted an unfinished shared project reply"
            );
            capture(window, directory, "linked-newline");
            replace(&editor(), "Check the release candidate.");
            assert!(shortcut(window, "\r", 36, false));
            Some(Step::Started)
        }
        Step::Started => {
            assert!(editor().string().is_empty());
            assert!(find_control(window, "linked-send").is_none());
            let interrupt = control(window, "linked-stop");
            assert_eq!(
                interrupt
                    .accessibilityLabel()
                    .expect("running action")
                    .to_string(),
                "Interrupt"
            );
            assert!(interrupt.bounds().size.width >= 110.);
            let deny = control(window, "linked-decision-deny");
            assert!(deny
                .accessibilityLabel()
                .expect("deny label")
                .to_string()
                .contains("Run simulator build"));
            let input = control(window, "linked-decision-input")
                .downcast::<NSTextView>()
                .expect("request input");
            assert!(input.string().to_string().contains("Fixture iPhone"));
            capture(window, directory, "linked-started");
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("project reader");
            let visible = history.visibleRect();
            let gap = history.bounds().size.height - visible.origin.y - visible.size.height;
            println!("Shared project initial gap {gap} points");
            assert!(history.bounds().size.height > visible.size.height * 2.);
            assert!(
                gap.abs() < 2.,
                "Opening a shared project hid its latest message by {gap} points"
            );
            press(window, "linked-review");
            assert!(find_control(window, "linked-history").is_some());
            assert!(find_control(window, "settings-appearance").is_none());
            capture(window, directory, "linked-approval");
            window.setContentSize(objc2_foundation::NSSize::new(395., 460.));
            Some(Step::CompactApproval)
        }
        Step::CompactApproval => {
            assert!(
                control(window, "linked-approval-allow")
                    .bounds()
                    .size
                    .height
                    >= 28.
            );
            capture(window, directory, "linked-approval-compact");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::RestoreApproval)
        }
        Step::RestoreApproval => {
            esc();
            if std::env::var_os("PEEL_PROBE_INLINE_DECISION").is_some() {
                press(window, "linked-decision-deny");
            } else {
                press(window, "linked-review");
                press(window, "linked-approval-deny");
            }
            Some(Step::Running)
        }
        Step::Running => {
            assert!(find_control(window, "linked-review").is_none());
            let reader = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("live output");
            let live = reader.string().to_string();
            capture(window, directory, "linked-output");
            assert!(
                live.contains("Checking the build log… Report")
                    && live.contains("東京")
                    && !live.contains("**build"),
                "The shared live reply still shows raw Markdown"
            );
            let position = stream::select(window);
            capture(window, directory, "linked-reading");
            Some(Step::Selected(position, Instant::now()))
        }
        Step::Selected(position, start) => {
            if !stream::verify_reading(window, position, start) {
                return Some(step);
            }
            capture(window, directory, "linked-renamed");
            stream::end(window);
            Some(Step::Tail(Instant::now()))
        }
        Step::Tail(start) => {
            if !stream::verify_tail(window, start) {
                return Some(step);
            }
            capture(window, directory, "linked-streamed");
            press(window, "linked-stop");
            capture(window, directory, "linked-stop");
            press(window, "linked-stop-confirm");
            Some(Step::Stopped)
        }
        Step::Stopped => {
            if find_control(window, "linked-action-busy").is_some() {
                return Some(step);
            }
            assert!(find_control(window, "linked-stop").is_none());
            assert!(control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("history")
                .string()
                .to_string()
                .contains("Cancelled"));
            assert!(find_control(window, "linked-send").is_some());
            capture(window, directory, "linked-stopped");
            esc();
            let list = control(window, "linked-list")
                .downcast::<NSTableView>()
                .expect("linked threads");
            assert!(row_name(&list, 1).contains("Check release candidate"));
            assert!(window.makeFirstResponder(Some(&list)));
            list.selectRowIndexes_byExtendingSelection(
                &objc2_foundation::NSIndexSet::indexSetWithIndex(1),
                false,
            );
            enter(window);
            Some(Step::Reopened)
        }
        Step::Reopened => {
            capture(window, directory, "linked-reopened");
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("reopened project reader");
            assert!(history.string().to_string().contains("Cancelled"));
            let visible = history.visibleRect();
            let gap = history.bounds().size.height - visible.origin.y - visible.size.height;
            println!("Shared project reopen gap {gap} points");
            assert!(history.bounds().size.height > visible.size.height * 2.);
            assert!(
                gap.abs() < 2.,
                "Reopening a shared project hid its latest message by {gap} points"
            );
            assert!(
                visible.size.width >= 700. && visible.size.height >= 550.,
                "{visible:?}"
            );
            replace(&editor(), "Keep this draft");
            window.setContentSize(objc2_foundation::NSSize::new(395., 460.));
            Some(Step::ProjectCompact)
        }
        Step::ProjectCompact => {
            assert!(find_control(window, "linked-workspace-threads").is_none());
            assert_eq!(editor().string().to_string(), "Keep this draft");
            let access = control(window, "linked-address");
            assert!(
                access.bounds().size.height >= 38.,
                "Shared host access was clipped"
            );
            capture(window, directory, "linked-project-compact");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            Some(Step::ProjectWide)
        }
        Step::ProjectWide => {
            let choose = || {
                let list = control(window, "linked-workspace-threads")
                    .downcast::<NSTableView>()
                    .expect("shared thread sidebar");
                assert_eq!(list.numberOfRows(), 2);
                assert!(row_name(&list, 0).contains("Nightly build"));
                assert!(window.makeFirstResponder(Some(&list)));
                list.selectRowIndexes_byExtendingSelection(
                    &objc2_foundation::NSIndexSet::indexSetWithIndex(0),
                    false,
                );
                enter(window);
            };
            choose();
            assert!(find_control(window, "linked-history").is_some());
            assert!(find_control(window, "linked-workspace-threads").is_none());
            assert!(find_control(window, "settings-appearance").is_none());
            capture(window, directory, "linked-switch-prompt");
            press(window, "linked-keep");
            assert_eq!(editor().string().to_string(), "Keep this draft");
            choose();
            press(window, "linked-discard");
            Some(Step::Switched)
        }
        Step::Switched => {
            assert!(find_control(window, "linked-workspace-threads").is_none());
            assert!(editor().string().is_empty());
            assert!(control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("shared scheduled conversation")
                .string()
                .to_string()
                .contains("Build passed on Orchard iPhone."));
            capture(window, directory, "linked-switch-done");
            for _ in 0..4 {
                esc();
            }
            assert!(find_control(window, "linked-projects").is_some());
            esc();
            assert!(find_control(window, "settings-devices").is_none());
            assert!(shortcut(window, ",", 43, false));
            press(window, "settings-scheduled");
            Some(Step::Scheduled)
        }
        Step::Scheduled => {
            capture(window, directory, "scheduled-entry");
            press(window, "automation-linked");
            assert!(find_control(window, "linked-history").is_none());
            press(window, "linked-refresh");
            Some(Step::SharedTasks)
        }
        Step::SharedTasks => {
            assert!(find_control(window, "linked-new-thread").is_none());
            capture(window, directory, "scheduled-list");
            open("linked-list", "Nightly build");
            Some(Step::SharedReply)
        }
        Step::SharedReply => {
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("scheduled conversation");
            assert!(history
                .string()
                .to_string()
                .ends_with("Last build verified."));
            replace(&editor(), "Which build number?");
            scheduled::check(window, "scheduled-reply");
            capture(window, directory, "scheduled-reply");
            esc();
            press(window, "linked-keep");
            assert_eq!(editor().string().to_string(), "Which build number?");
            replace(&editor(), "");
            esc();
            assert!(find_control(window, "linked-list").is_some());
            esc();
            esc();
            assert!(find_control(window, "linked-list").is_none());
            assert!(find_control(window, "automation-linked").is_some());
            capture(window, directory, "scheduled-return");
            None
        }
    }
}
fn drive(root: bruhs_os::temp::TempDir, directory: PathBuf, step: Step, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(
            Instant::now() < deadline,
            "Devices check stalled at {step:?}"
        );
        advance(step, &directory)
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(80)).expect("driver delay");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, next, deadline))
            .expect("schedule check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit Devices passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    fs::write(
        root.path().join("desktop.json"),
        r#"{"threads":[],"send_shortcut":"mod-enter"}"#,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_live_store(root.path().join("desktop.json"))
        .with_automations(super::automations::scheduled_host(project.canonicalize()?))
        .with_devices(Fake::default());
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        drive(
            root,
            directory,
            Step::Chat,
            Instant::now() + Duration::from_secs(45),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
