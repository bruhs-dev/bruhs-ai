use super::super::reply::tests::{serve, Exchange};
use super::*;
use bruhs_models::{coordination::PendingApproval, EpochMs};
use serde_json::{json, Value};

fn target(fresh: bool) -> Target {
    Target {
        thread: LinkedThreadSummary {
            id: ThreadId::new_v4(),
            title: "Release".into(),
            updated_at: EpochMs::UNIX_EPOCH,
            checkout: CheckoutContext {
                path: "/fixture".into(),
                model: "gpt-5.4".into(),
                branch: Some("release".into()),
            },
        },
        fresh,
    }
}
fn approval() -> PendingApproval {
    PendingApproval {
        id: "build".into(),
        tool: "Simulator".into(),
        input: json!({"scheme":"Fixture"}),
    }
}

fn get(path: &str, body: Value) -> Exchange {
    Exchange {
        request: format!("GET /api/projects{path}"),
        body,
        access: "",
        post: None,
    }
}
fn catalog(t: &Target) -> Vec<Exchange> {
    let mut list = get("", json!([{"name":"Orchard","path":"/fixture"}]));
    list.access = "x-bruhs-start-project-threads: true\r\n";
    let summaries = if t.fresh {
        json!([])
    } else {
        json!([t.thread])
    };
    vec![list, get("/threads", summaries)]
}
fn checkout(t: &Target) -> Vec<Exchange> {
    let mut responses = catalog(t);
    responses.push(get(
        "/thread-checkout?path=%2Ffixture",
        json!(t.thread.checkout),
    ));
    responses
}
fn read(t: &Target, state: TaskState) -> Vec<Exchange> {
    let mut responses = catalog(t);
    let page = LinkedThread {
        id: t.thread.id.clone(),
        title: t.thread.title.clone(),
        checkout: t.thread.checkout.clone(),
        state,
        messages: vec![],
        live_output: String::new(),
        error: None,
        approvals: vec![approval()],
        options: Default::default(),
    };
    responses.push(get(&format!("/threads/{}", t.thread.id), json!(page)));
    responses
}
fn fixture(
    exchanges: Vec<Exchange>,
) -> (
    Session<'static>,
    tokio::task::JoinHandle<()>,
    bruhs_os::temp::TempDir,
) {
    let root = bruhs_os::temp::tempdir().expect("fixture");
    let path = root.path().join("host");
    let listener = tokio::net::UnixListener::bind(&path).expect("fixture socket");
    let connection = Session {
        base: endpoint("", true).expect("base"),
        client: client(Some(("Orchard", Some(path)))).expect("socket client"),
        token: "synthetic-grant",
    };
    (connection, tokio::spawn(serve(listener, exchanges)), root)
}
async fn finish(job: tokio::task::JoinHandle<()>) {
    tokio::time::timeout(Duration::from_secs(3), job)
        .await
        .expect("fixture completed")
        .expect("requests")
}

#[tokio::test]
async fn linked_start_checks_grant_branch_and_receipt_and_replays_only_the_same_thread() {
    let t = target(true);
    let id = &t.thread.id;
    let initial = || StartThread {
        checkout: t.thread.checkout.clone(),
        message: "Review".into(),
        options: Default::default(),
        attachments: vec![],
    };
    let put = |receipt: &ThreadId| Exchange {
        request: format!("PUT /api/projects/threads/{id}"),
        access: "",
        post: Some(json!(initial())),
        body: json!(receipt),
    };
    let mut exchanges = checkout(&t);
    exchanges.push(put(&ThreadId::new_v4()));
    let mut existing = t.clone();
    existing.fresh = false;
    exchanges.extend(catalog(&existing));
    exchanges.extend(catalog(&existing));
    exchanges.push(put(id));
    exchanges.extend(checkout(&t));
    exchanges.push(get("", json!([{"name":"Orchard","path":"/fixture"}])));
    let (session, job, _root) = fixture(exchanges);
    assert!(session
        .start_thread(id.clone(), initial(), false, || Ok(()))
        .await
        .is_err());
    assert_eq!(
        session
            .start_thread(id.clone(), initial(), false, || panic!("existing thread"))
            .await,
        Err(STALE.into())
    );
    assert_eq!(
        session
            .start_thread(id.clone(), initial(), true, || Ok(()))
            .await,
        Ok(())
    );
    let mut changed = initial();
    changed.checkout.branch = None;
    assert_eq!(
        session
            .start_thread(id.clone(), changed, false, || panic!("changed branch"))
            .await,
        Err(STALE.into())
    );
    assert_eq!(
        session
            .start_thread(id.clone(), initial(), false, || panic!("revoked"))
            .await,
        Err(DENIED.into())
    );
    finish(job).await;
}

#[tokio::test]
async fn approval_rechecks_the_complete_request_and_rejects_changed_input_or_revocation() {
    let t = target(false);
    let page = || read(&t, TaskState::WaitingApproval);
    let mut exchanges = page();
    exchanges.extend(page());
    exchanges.extend(page());
    exchanges.push(Exchange {
        request: format!("POST /api/projects/threads/{}/actions", t.thread.id),
        access: "",
        post: Some(json!({"action":"approval","request_id":"build","allow":false})),
        body: json!(t.thread.id),
    });
    exchanges.extend(read(&t, TaskState::Completed));
    let (session, job, _root) = fixture(exchanges);
    let act = |expected, allow| Operation::Act(t.clone(), Decision::Approval { expected, allow });
    let mut changed = approval();
    changed.input = json!({"scheme":"Other"});
    assert_eq!(
        session
            .project(act(changed, true), || panic!("stale approval"))
            .await
            .err()
            .as_deref(),
        Some(STALE)
    );
    assert_eq!(
        session
            .project(act(approval(), true), || Err(DENIED.into()))
            .await
            .err()
            .as_deref(),
        Some(DENIED)
    );
    assert!(
        matches!(session.project(act(approval(),false),||Ok(())).await,Ok(Update::Acted(id))if id==t.thread.id)
    );
    assert_eq!(
        session
            .project(Operation::Act(t, Decision::Stop { last: None }), || panic!(
                "idle stop"
            ))
            .await
            .err()
            .as_deref(),
        Some(STALE)
    );
    finish(job).await;
}

#[tokio::test]
async fn submitted_model_options_and_stop_are_bound_to_the_selected_thread() {
    let t = target(false);
    let action = |post| Exchange {
        request: format!("POST /api/projects/threads/{}/actions", t.thread.id),
        access: "",
        post: Some(post),
        body: json!(t.thread.id),
    };
    let mut exchanges = read(&t, TaskState::Running);
    exchanges.push(action(json!({"action":"stop"})));
    exchanges.extend(read(&t, TaskState::Completed));
    exchanges.push(action(
        json!({"action":"set_model_option","kind":"effort","value":"medium","model":"gpt-5.4"}),
    ));
    exchanges.extend(read(&t, TaskState::Completed));
    exchanges.push(get(
        "/thread-checkout?path=%2Ffixture",
        json!(t.thread.checkout),
    ));
    exchanges.push(get("/thread-models?path=%2Ffixture",json!({"models":[{"id":"gpt-5.5","label":"Fixture","provider":bruhs_models::agent::AgentProvider::Codex,"options":[]}]})));
    exchanges.push(action(json!({"action":"set_model","model":"gpt-5.5"})));
    let (session, job, _root) = fixture(exchanges);
    for decision in [
        Decision::Stop { last: None },
        Decision::Option(
            bruhs_models::delivery::generation::OptionKind::Effort,
            "medium".into(),
        ),
        Decision::Model("gpt-5.5".into()),
    ] {
        assert!(
            matches!(session.project(Operation::Act(t.clone(),decision),||Ok(())).await,Ok(Update::Acted(id))if id==t.thread.id)
        );
    }
    finish(job).await
}

#[tokio::test]
async fn file_upload_is_scoped_to_a_checkout_and_exposes_only_the_basename() {
    let t = target(true);
    let mut exchanges = checkout(&t);
    exchanges.push(Exchange {
        request: format!(
            "POST /api/projects/threads/{}/attachments?name=report+one.txt",
            t.thread.id
        ),
        access: "",
        post: Some(json!("synthetic")),
        body: json!({"id":"file-fixture","name":"report one.txt","bytes":9}),
    });
    let (session, job, root) = fixture(exchanges);
    let path = root.path().join("report one.txt");
    std::fs::write(&path, b"synthetic").expect("fixture");
    let alias = root.path().join("alias.txt");
    std::os::unix::fs::symlink(&path, &alias).expect("link");
    assert!(read_file(&alias, &[]).is_err());
    let heic = root.path().join("photo.heic");
    std::fs::write(&heic, b"fixture").expect("fixture");
    assert!(read_file(&heic, &[]).is_err());
    let result = session
        .project(
            Operation::Upload {
                target: t,
                path,
                prior: vec![],
            },
            || Ok(()),
        )
        .await;
    assert!(matches!(result,Ok(Update::Uploaded(f)) if f.name=="report one.txt"&&f.bytes==9));
    finish(job).await
}
