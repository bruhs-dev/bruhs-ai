mod folders;

use super::{Event, WorkspaceTrustHost};
use crate::{projects::Project, Action, Sidebar};
use bruhs_models::workspace_trust::{
    banner_summary, WorkspaceRiskItem, WorkspaceRiskKind, WorkspaceTrustStatus,
};
use peel::{Control, Input, Role, Session};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Calls {
    inspected: Vec<String>,
    trusted: Vec<String>,
    trusted_paths: Vec<String>,
    fail: Option<String>,
}

#[derive(Clone, Default)]
struct Host(Arc<Mutex<Calls>>);

fn hooks() -> Vec<WorkspaceRiskItem> {
    vec![WorkspaceRiskItem {
        kind: WorkspaceRiskKind::GitHooks,
        label: "pre-commit".into(),
        detail: ".git/hooks/pre-commit".into(),
    }]
}

impl WorkspaceTrustHost for Host {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        let mut calls = self.0.lock().unwrap();
        let path = path.to_string_lossy().into_owned();
        calls.inspected.push(path.clone());
        WorkspaceTrustStatus {
            trusted: calls.trusted_paths.contains(&path),
            risks: if path == "/clean" {
                Vec::new()
            } else {
                hooks()
            },
            path,
        }
    }

    fn trust(&self, path: &Path) -> Result<WorkspaceTrustStatus, String> {
        let mut calls = self.0.lock().unwrap();
        let path = path.to_string_lossy().into_owned();
        calls.trusted.push(path.clone());
        if let Some(error) = calls.fail.clone() {
            return Err(error);
        }
        calls.trusted_paths.push(path.clone());
        drop(calls);
        Ok(WorkspaceTrustStatus {
            path,
            trusted: true,
            risks: hooks(),
        })
    }
    fn trusted(&self) -> Result<Vec<String>, String> {
        let calls = self.0.lock().unwrap();
        match calls.fail.clone() {
            Some(error) => Err(error),
            None => Ok(calls.trusted_paths.clone()),
        }
    }

    fn revoke(&self, path: &str) -> Result<Vec<String>, String> {
        let mut calls = self.0.lock().unwrap();
        if let Some(error) = calls.fail.clone() {
            return Err(error);
        }
        calls.trusted_paths.retain(|trusted| trusted != path);
        Ok(calls.trusted_paths.clone())
    }
}

fn model(project: &str, root: &str, host: &Host) -> Sidebar {
    let mut model = crate::chat::build(
        project.into(),
        Some(root.into()),
        "codex/test".into(),
        Box::new(|_| panic!("no turn in a trust check")),
    );
    model.trust.host = Some(Arc::new(host.clone()));
    model
}

fn settle(ui: &mut Session<Sidebar>) -> usize {
    let mut ran = 0;
    for request in ui.take_requests() {
        if matches!(request.key(), Some(super::INSPECT | super::SAVE)) && request.delay().is_none()
        {
            ran += 1;
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    ran
}

fn summary(ui: &Session<Sidebar>) -> Option<String> {
    Some(ui.node("trust-summary")?.control.name().to_owned())
}

fn action(ui: &Session<Sidebar>) -> (String, bool) {
    let node = ui.node("trust-folder").expect("trust button");
    let Control::Button { title, enabled, .. } = &node.control else {
        panic!("trust action is a button");
    };
    (title.to_string(), *enabled)
}

#[test]
fn an_untrusted_project_warns_above_the_composer_with_the_desktop_summary() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    assert!(
        ui.node("trust-summary").is_none(),
        "no banner before the read"
    );
    assert_eq!(settle(&mut ui), 1);
    assert_eq!(host.0.lock().unwrap().inspected, ["/repo"]);
    assert_eq!(summary(&ui), Some(banner_summary(&hooks())));
    assert!(summary(&ui)
        .unwrap()
        .starts_with("Untrusted folder — isolated repo configs detected (Git hooks)."));
    assert_eq!(action(&ui), ("Trust folder".into(), true));
    assert!(ui.find(Role::Button, "Trust folder").is_some());
    let banner = ui.node("trust-folder").unwrap().bounds;
    let draft = ui.node("draft").unwrap().bounds;
    assert!(
        banner.y + banner.height < draft.y,
        "{banner:?} above {draft:?}"
    );
}

#[test]
fn trusting_saves_once_and_hides_the_banner() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    assert!(ui.input("trust-folder", Input::Activate));
    assert_eq!(action(&ui), ("Trusting…".into(), false));
    ui.dispatch(Action::Trust(Event::Trust));
    assert_eq!(settle(&mut ui), 1);
    assert_eq!(host.0.lock().unwrap().trusted, ["/repo"]);
    assert!(ui.node("trust-summary").is_none());
    assert!(ui.node("trust-folder").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn a_failed_trust_shows_the_reason_and_keeps_the_button() {
    let host = Host::default();
    host.0.lock().unwrap().fail = Some("Permission denied (os error 13)".into());
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    ui.take_announcements();
    assert!(ui.input("trust-folder", Input::Activate));
    settle(&mut ui);
    let failed = "Could not trust folder: Permission denied (os error 13)";
    assert_eq!(ui.node("trust-detail").unwrap().control.name(), failed);
    assert_eq!(ui.take_announcements(), [failed]);
    assert!(summary(&ui).is_some());
    assert_eq!(action(&ui), ("Trust folder".into(), true));
    host.0.lock().unwrap().fail = None;
    assert!(ui.input("trust-folder", Input::Activate));
    assert!(
        ui.node("trust-detail").is_none(),
        "a retry clears the reason"
    );
    settle(&mut ui);
    assert!(ui.node("trust-summary").is_none());
}

#[test]
fn general_chats_trusted_and_clean_folders_never_warn() {
    let host = Host::default();
    let mut ui = Session::new(model("", "/Users/me", &host), 1280., 740.);
    assert_eq!(settle(&mut ui), 0);
    assert!(host.0.lock().unwrap().inspected.is_empty());
    assert!(ui.node("trust-summary").is_none());
    let mut ui = Session::new(model("Clean", "/clean", &host), 1280., 740.);
    settle(&mut ui);
    assert!(ui.node("trust-summary").is_none());
    host.0.lock().unwrap().trusted_paths.push("/repo".into());
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    assert!(ui.node("trust-summary").is_none());
    let mut plain = crate::chat::build(
        "Repo".into(),
        Some("/repo".into()),
        "codex/test".into(),
        Box::new(|_| panic!("no turn")),
    );
    plain.trust.host = None;
    let mut plain = Session::new(plain, 1280., 740.);
    assert_eq!(settle(&mut plain), 0);
    assert!(plain.node("trust-summary").is_none());
}

#[test]
fn switching_projects_inspects_the_new_folder_and_ignores_the_old_read() {
    let host = Host::default();
    let mut model = model("Repo", "/repo", &host);
    model.projects.push(Project {
        name: "Clean".into(),
        path: "/clean".into(),
    });
    let mut ui = Session::new(model, 1280., 740.);
    let stale: Vec<_> = ui.take_requests();
    ui.dispatch(Action::SetProject(Some(1)));
    for request in stale {
        if request.key() == Some(super::INSPECT) {
            assert!(request.run().is_none(), "the old read was replaced");
        }
    }
    settle(&mut ui);
    assert!(ui.node("trust-summary").is_none());
    assert_eq!(host.0.lock().unwrap().inspected, ["/clean"]);
    ui.dispatch(Action::SetProject(Some(0)));
    settle(&mut ui);
    assert!(summary(&ui).is_some());
    assert_eq!(host.0.lock().unwrap().inspected, ["/clean", "/repo"]);
}

#[test]
fn a_new_thread_in_the_same_project_reads_trust_again() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    host.0.lock().unwrap().trusted_paths.push("/repo".into());
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert!(
        summary(&ui).is_some(),
        "the last reading stays until the new one"
    );
    settle(&mut ui);
    assert!(ui.node("trust-summary").is_none());
    assert_eq!(host.0.lock().unwrap().inspected, ["/repo", "/repo"]);
}

#[test]
fn a_long_summary_wraps_inside_a_taller_banner() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    let wide = ui.node("trust-summary").unwrap().bounds.height;
    let mut narrow = Session::new(model("Repo", "/repo", &host), 720., 740.);
    settle(&mut narrow);
    let tall = narrow.node("trust-summary").unwrap().bounds.height;
    assert!(tall > wide, "{tall} > {wide}");
    assert_eq!(wide % 21., 0.);
    assert_eq!(tall % 21., 0.);
}

#[test]
fn a_read_started_before_a_trust_finishes_is_dropped() {
    let host = Host::default();
    let mut ui = Session::new(model("Repo", "/repo", &host), 1280., 740.);
    settle(&mut ui);
    assert!(ui.input("trust-folder", Input::Activate));
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    let mut requests = ui.take_requests();
    let save = requests
        .iter()
        .position(|r| r.key() == Some(super::SAVE))
        .map(|i| requests.remove(i))
        .expect("trust save");
    let inspect = requests
        .into_iter()
        .find(|r| r.key() == Some(super::INSPECT))
        .expect("held read");
    assert!(ui.complete(save.run().expect("saved")));
    assert!(inspect.run().is_none(), "the save cancels the older read");
    assert!(ui.node("trust-summary").is_none());
}
