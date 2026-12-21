use super::{
    creation::{capture, replace, row_name},
    mac::{control, enter, find_control, press, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_models::{
    environment_parity::{SimlockHostSpec, SimlockPoolSnapshot, SimlockProbeResult},
    ids::ThreadId,
    local_tools::*,
    reactive::{LinkedThreadMessage, LinkedThreadPage, ScheduledThreadLink},
    Uuid,
};
use bruhs_peel::chat::{
    desktop_with_files,
    devices::{
        links::{Content, Inventory, Project, Reply, Request, Source, Thread},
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

#[derive(Default)]
struct Fake(Mutex<Option<ToolGrant>>, Mutex<LinkedFixture>);
#[derive(Default)]
struct LinkedFixture {
    thread: Option<ThreadId>,
    reconnected: bool,
    sent: Option<String>,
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
    fn reply_link(
        &self,
        id: Uuid,
        reply: Reply,
        pending: std::sync::Weak<()>,
    ) -> Result<Uuid, String> {
        assert!(self.can_reconnect(id) && pending.upgrade().is_some());
        let mut state = self.1.lock().expect("linked fixture");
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
            Request::Inventory => Ok(Content::Inventory(Inventory {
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
            })),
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
                if let Some(text) = self.1.lock().expect("linked fixture").sent.clone() {
                    messages.push(LinkedThreadMessage {
                        key: "3".into(),
                        assistant: false,
                        text,
                    })
                }
                Ok(Content::WithReply(Box::new(Content::Scheduled(
                    LinkedThreadPage {
                        thread,
                        messages,
                        before: (!earlier).then(|| "history".into()),
                    },
                ))))
            }
            _ => unreachable!(),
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
}
fn advance(step: Step, directory: &Path) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Settings => "settings-devices",
        Step::Access => "settings-agent-device-access",
        Step::Granted => "device-status",
        Step::Inventory => "device-list",
        Step::Projects => "linked-list",
        Step::History | Step::Earlier | Step::Reconnected | Step::Sent => "linked-history",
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
            assert!(editor().string().is_empty());
            let history = control(window, "linked-history")
                .downcast::<NSTextView>()
                .expect("history")
                .string()
                .to_string();
            assert!(history.contains(message) && history.contains("Check the simulator build."));
            capture(window, directory, "linked-sent");
            for _ in 0..4 {
                esc();
            }
            assert!(find_control(window, "linked-projects").is_some());
            esc();
            assert!(find_control(window, "settings-devices").is_none());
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
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_devices(Fake::default());
    let model = desktop_with_files(
        None,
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
            Instant::now() + Duration::from_secs(12),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
