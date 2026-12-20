use super::*;
use crate::{
    chat::{PullRequest, WorkspaceTrustHost},
    panel::{Backend, Page, Read, Snapshot},
};
use bruhs_models::workspace_trust::WorkspaceTrustStatus;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

#[derive(Default)]
struct Host {
    deny: AtomicBool,
    reads: Mutex<Vec<String>>,
}

impl WorkspaceTrustHost for Host {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        WorkspaceTrustStatus {
            trusted: !self.deny.load(Ordering::Relaxed),
            path: path.display().to_string(),
            ..Default::default()
        }
    }
    fn trust(&self, _: &Path) -> Result<WorkspaceTrustStatus, String> {
        unreachable!()
    }
    fn trusted(&self) -> Result<Vec<String>, String> {
        unreachable!()
    }
    fn revoke(&self, _: &str) -> Result<Vec<String>, String> {
        unreachable!()
    }
}

impl Backend for Host {
    fn branch_pull(&self, root: &str, branch: &str) -> Result<Option<PullRequest>, String> {
        assert!(Path::new(root).join(".git").is_dir());
        self.reads.lock().unwrap().push(branch.into());
        match branch {
            "absent" => Ok(None),
            "offline" => Err("offline".into()),
            _ => Ok(Some(PullRequest {
                number: 42,
                title: "Synthetic review".into(),
                state: "merged".into(),
                url: "https://github.com/example/repo/pull/42".into(),
            })),
        }
    }
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        unreachable!()
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

fn setup(path: &Path, topics: &[(&str, &str)]) {
    let root = path.parent().unwrap().canonicalize().unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    let threads: Vec<_> = topics.iter().map(|(id,branch)| json!({
        "id": id, "title": id, "project_name":"demo","project_path":root,
        "branch":branch, "active_rank":7, "model_id":"codex/fixture","messages":[],"updated_at_ms":10
    })).collect();
    let mut known = serde_json::Map::new();
    for (id, branch) in topics {
        known.insert(
            (*id).to_owned(),
            json!({"branch":branch,"project":root,"state":"draft","number":42,"handled":false}),
        );
    }
    let saved = json!({"active_thread_id":topics[0].0,"threads":threads, "idle_settle_days":0,
        "known_thread_pulls":known,"project_defaults":{(root.to_str().unwrap()):{"settle_merged":true,"other":17}}});
    fs::write(path, serde_json::to_vec(&saved).unwrap()).unwrap();
}

fn open_reviews(path: &Path, host: &Arc<Host>) -> Session<Sidebar> {
    launch_with(path.parent().unwrap(), path, None, &Sent::default(), |s| {
        s.panel.service = Some(host.clone());
        s.trust.host = Some(host.clone());
    })
    .unwrap()
}

fn drain(ui: &mut Session<Sidebar>) -> Option<peel::Request<crate::Action>> {
    let mut timer = None;
    for _ in 0..10 {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            return timer;
        }
        for job in jobs {
            if job.key() == Some("pull-lifecycle") && job.delay().is_some() {
                assert_eq!(job.delay(), Some(Duration::from_secs(60)));
                assert!(timer.replace(job).is_none());
            } else if let Some(result) = job.run() {
                assert!(ui.complete(result));
            }
        }
    }
    panic!("background checks must sleep between batches")
}

fn tick(
    ui: &mut Session<Sidebar>,
    timer: peel::Request<crate::Action>,
) -> peel::Request<crate::Action> {
    assert!(ui.complete(timer.run().unwrap()));
    drain(ui).unwrap()
}

#[test]
fn pull_lifecycle_groups_checks_and_persists_manual_restore_without_stealing_focus() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("state.json");
    setup(
        &path,
        &[
            ("current", "topic"),
            ("waiting", "topic"),
            ("gone", "absent"),
            ("signed-out", "offline"),
        ],
    );
    let host = Arc::new(Host::default());
    let mut ui = open_reviews(&path, &host);
    let timer = drain(&mut ui).unwrap();
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    drain(&mut ui);
    let timer = tick(&mut ui, timer);
    assert_eq!(*host.reads.lock().unwrap(), ["absent", "offline", "topic"]);
    assert_eq!(ui.take_focus(), None);
    assert_eq!(draft(&ui), "unsent");
    assert!(!ui.model().threads["current"].shelf.settled);
    let waiting = &ui.model().threads["waiting"];
    assert!(waiting.shelf.settled);
    assert_eq!(waiting.shelf.active_rank, None);
    let key = waiting.key;
    let saved = read(&path);
    assert_eq!(saved["known_thread_pulls"]["waiting"]["handled"], true);
    assert_eq!(saved["known_thread_pulls"]["current"]["handled"], false);
    assert_eq!(saved["known_thread_pulls"]["signed-out"]["state"], "draft");
    assert!(saved["known_thread_pulls"].get("gone").is_none());
    assert_eq!(saved["threads"][1]["settled"], true);
    assert!(saved["threads"][1]["active_rank"].is_null());
    ui.dispatch(crate::Action::Shelf(key, crate::shelf::Change::Settle));
    drain(&mut ui);
    tick(&mut ui, timer);
    assert!(!ui.model().threads["waiting"].shelf.settled);
    drop(ui);
    let mut ui = open_reviews(&path, &host);
    let timer = drain(&mut ui).unwrap();
    tick(&mut ui, timer);
    assert!(!ui.model().threads["waiting"].shelf.settled);
    assert_eq!(draft(&ui), "unsent");
}

#[test]
fn pull_lifecycle_rotates_through_four_trusted_branches_at_a_time() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("state.json");
    setup(
        &path,
        &[
            ("a", "a"),
            ("b", "b"),
            ("c", "c"),
            ("d", "d"),
            ("e", "e"),
            ("f", "f"),
        ],
    );
    let host = Arc::new(Host::default());
    let mut ui = open_reviews(&path, &host);
    let timer = drain(&mut ui).unwrap();
    let mut other = open_reviews(&path, &host);
    assert!(drain(&mut other).is_none());
    let timer = tick(&mut ui, timer);
    assert_eq!(*host.reads.lock().unwrap(), ["a", "b", "c", "d"]);
    let timer = tick(&mut ui, timer);
    assert_eq!(&host.reads.lock().unwrap()[4..], ["e", "f", "a", "b"]);
    host.deny.store(true, Ordering::Relaxed);
    tick(&mut ui, timer);
    assert_eq!(host.reads.lock().unwrap().len(), 8);
}
